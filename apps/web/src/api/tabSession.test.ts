// SPDX-License-Identifier: AGPL-3.0-only
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { flushPromises } from '@vue/test-utils'

class TestChannel {
  onmessage: ((event: { data: unknown }) => void) | null = null
  postMessage = vi.fn()
  close = vi.fn()
  constructor(readonly name: string) {
    channels.push(this)
  }
}
const channels: TestChannel[] = []
const server = vi.fn()
const status = '/api/v1/auth/status'
const login = '/api/v1/auth/login'
const logout = '/api/v1/auth/logout'
const files = '/api/v1/files'
const success = () => Response.json({ ok: true })
const active = () => Response.json({ mode: 'server', authenticated: true })

beforeEach(() => {
  vi.resetModules()
  channels.length = 0
  server.mockReset()
  vi.stubGlobal('BroadcastChannel', TestChannel)
  vi.stubGlobal('fetch', server)
})
afterEach(() => {
  vi.unstubAllGlobals()
})

it('only broadcasts an acknowledged logout, once, without private fields', async () => {
  const { api, requiresSignIn, invalidateSession } = await import('./client')
  server.mockResolvedValueOnce(active()).mockResolvedValueOnce(active())
  await api.get(status)
  await api.get(status)
  expect(channels).toHaveLength(1)
  server
    .mockResolvedValueOnce(new Response('', { status: 403 }))
    .mockResolvedValueOnce(Response.json({ ok: false }))
  await expect(api.post(logout)).rejects.toMatchObject({ status: 403 })
  await api.post(logout)
  expect(requiresSignIn()).toBe(false)
  expect(channels[0].postMessage).not.toHaveBeenCalled()
  server.mockResolvedValueOnce(success())
  await api.post(logout)
  invalidateSession()
  expect(requiresSignIn()).toBe(true)
  expect(channels[0].postMessage.mock.calls).toEqual([['signed-out']])
  expect(channels[0].close).toHaveBeenCalledTimes(1)
})

it('locks the old tab and stops in-flight JSON, reports and events even if the cookie is replaced immediately', async () => {
  const { api, requiresSignIn, onUnauthorized, subscribeEvents } = await import('./client')
  const expired = vi.fn(),
    event = vi.fn()
  onUnauthorized(expired)
  server.mockResolvedValueOnce(active())
  await api.get(status)
  const notify = channels[0].onmessage!
  notify({ data: { status: 'signed-out' } })
  expect(expired).not.toHaveBeenCalled()
  const pending: ((response: Response) => void)[] = []
  server.mockImplementation(() => new Promise<Response>((resolve) => pending.push(resolve)))
  const json = api.post(files, {}, new AbortController().signal).catch((e) => e)
  const report = api.getText('/api/v1/report').catch((e) => e)
  const stop = subscribeEvents(event)
  await flushPromises()
  expect(pending).toHaveLength(3)
  const signals = server.mock.calls.slice(1).map(([, init]) => init.signal as AbortSignal)
  expect(signals.every((s) => !s.aborted)).toBe(true)
  notify({ data: 'signed-out' })
  expect(expired).toHaveBeenCalledTimes(1)
  expect(channels[0].postMessage).not.toHaveBeenCalled()
  expect(signals.every((s) => s.aborted)).toBe(true)
  expect(requiresSignIn()).toBe(true)
  const ended = { body: { code: 'SESSION_ENDED' } }
  await expect(api.get(status)).rejects.toMatchObject(ended)
  await expect(api.post(files)).rejects.toMatchObject(ended)
  await expect(api.getText('/api/v1/report')).rejects.toMatchObject(ended)
  subscribeEvents(event)
  await flushPromises()
  expect(server).toHaveBeenCalledTimes(4)
  server.mockResolvedValueOnce(new Response('', { status: 401 })).mockResolvedValueOnce(success())
  await expect(api.post(login)).rejects.toMatchObject({ status: 401 })
  expect(requiresSignIn()).toBe(true)
  expect(expired).toHaveBeenCalledTimes(1)
  await api.post(login)
  expect(channels).toHaveLength(2)
  notify({ data: 'signed-out' })
  pending[0](new Response('', { status: 401 }))
  pending[1](new Response('stale report'))
  pending[2](new Response('', { status: 401 }))
  for (const error of await Promise.all([json, report])) expect(error).toMatchObject(ended)
  await flushPromises()
  expect(event).not.toHaveBeenCalled()
  expect(expired).toHaveBeenCalledTimes(1)
  expect(requiresSignIn()).toBe(false)
  server.mockResolvedValueOnce(active())
  await expect(api.get(status)).resolves.toMatchObject({ authenticated: true })
  stop()
})

it.each(['missing', 'denied'])('honours HTTP 401 even when BroadcastChannel is %s', async (mode) => {
  const { api, onUnauthorized, requiresSignIn, invalidateSession } = await import('./client')
  vi.stubGlobal(
    'BroadcastChannel',
    mode === 'missing'
      ? undefined
      : class {
          constructor() {
            throw new Error()
          }
        },
  )
  const expired = vi.fn(invalidateSession)
  onUnauthorized(expired)
  server.mockResolvedValueOnce(active()).mockResolvedValueOnce(new Response('', { status: 401 }))
  await api.get(status)
  await expect(api.get(files)).rejects.toMatchObject({ status: 401 })
  expect(expired).toHaveBeenCalledTimes(1)
  expect(requiresSignIn()).toBe(true)
  expect(channels).toHaveLength(0)
})

it('preserves caller cancellation and does not subscribe in desktop mode', async () => {
  const { api, requiresSignIn } = await import('./client')
  server.mockResolvedValueOnce(Response.json({ mode: 'desktop', authenticated: true }))
  await api.get(status)
  expect(channels).toHaveLength(0)
  const abort = new AbortController()
  server.mockImplementationOnce(
    (_path, { signal }) => new Promise((_resolve, reject) => signal.addEventListener('abort', reject)),
  )
  const req = api.get(files, abort.signal)
  await flushPromises()
  abort.abort()
  await expect(req).rejects.toMatchObject({ status: 0 })
  expect(requiresSignIn()).toBe(false)
})
