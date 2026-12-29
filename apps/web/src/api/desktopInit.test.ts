// SPDX-License-Identifier: AGPL-3.0-only
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { backendInfo, isTauri } from '../utils/desktop'

vi.mock('../utils/desktop', () => ({ backendInfo: vi.fn(), isTauri: vi.fn() }))
const ipc = vi.mocked(backendInfo)
const server = vi.fn()
const info = { base_url: 'http://127.0.0.1:51312', token: 'a'.repeat(64) }
const jobs = '/api/v1/jobs'
const failed = { status: 0, body: { code: 'DESKTOP_INIT', retryable: true } }

function delayedInfo() {
  let resolve!: (value: typeof info) => void
  const promise = new Promise<typeof info>((ok) => {
    resolve = ok
  })
  ipc.mockReturnValueOnce(promise).mockResolvedValueOnce(info)
  return () => resolve({ base_url: 'http://127.0.0.1:65432', token: 'b'.repeat(64) })
}

beforeEach(() => {
  vi.resetModules()
  vi.useFakeTimers()
  vi.mocked(isTauri).mockReturnValue(true)
  ipc.mockReset()
  vi.stubGlobal('fetch', server.mockReset())
})
afterEach(() => {
  vi.useRealTimers()
  vi.unstubAllGlobals()
})

it('shares startup across callers and retries only backend_info, even on a failed job submission', async () => {
  const { init, api } = await import('./client')
  ipc.mockRejectedValueOnce(new Error('starting')).mockResolvedValueOnce(info)
  server.mockRejectedValueOnce(new Error('lost response'))
  const ready = init()
  expect(init()).toBe(ready)
  const submission = expect(api.post(jobs, { kind: 'reads_zip' })).rejects.toMatchObject({ body: { code: 'OFFLINE' } })
  expect(server).not.toHaveBeenCalled()
  await vi.advanceTimersByTimeAsync(5000)
  await Promise.all([ready, submission])
  expect(init()).toBe(ready)
  expect(ipc).toHaveBeenCalledTimes(2)
  expect(server).toHaveBeenCalledTimes(1)
  expect(server).toHaveBeenCalledWith(
    info.base_url + jobs,
    expect.objectContaining({
      method: 'POST',
      headers: expect.objectContaining({ Authorization: 'Bearer ' + info.token }),
    }),
  )
  expect(vi.getTimerCount()).toBe(0)
})

it('bounds errors, stops event startup and lets a new action try again without replaying old requests', async () => {
  const { init, api, errorText, subscribeEvents } = await import('./client')
  const secret = '/private/sample.fq'
  ipc.mockRejectedValue(new Error(secret + info.token))
  const state = vi.fn()
  subscribeEvents(vi.fn(), state)
  const first = init()
  const outcome = api.post(jobs, { kind: 'reads_zip' }).catch((e) => e)
  await vi.advanceTimersByTimeAsync(10000)
  const error = await outcome
  expect(error).toMatchObject(failed)
  expect(state.mock.calls).toEqual([[false]])
  for (const text of [errorText(error, 'en'), errorText(error, 'zh-CN'), JSON.stringify(error)]) {
    expect(text).not.toContain(secret)
    expect(text).not.toContain(info.token)
  }
  expect(ipc).toHaveBeenCalledTimes(6)
  expect(server).not.toHaveBeenCalled()
  ipc.mockResolvedValueOnce(info)
  server.mockResolvedValueOnce(Response.json({ ok: true }))
  expect(init()).not.toBe(first)
  await api.get('/api/v1/about')
  expect(ipc).toHaveBeenCalledTimes(7)
  expect(server).toHaveBeenCalledTimes(1)
  expect(server.mock.calls[0][1].method).toBe('GET')
})

it('expires a stalled IPC call and discards late results after a successful retry', async () => {
  const { init, api } = await import('./client')
  const release = delayedInfo()
  const expired = expect(init()).rejects.toMatchObject(failed)
  await vi.advanceTimersByTimeAsync(4000)
  await expired
  await init()
  release()
  server.mockResolvedValueOnce(Response.json([]))
  await api.get(jobs)
  expect(server.mock.calls[0][0]).toBe(info.base_url + jobs)
  expect(server.mock.calls[0][1].headers.Authorization).toBe('Bearer ' + info.token)
})

it('keeps a fresh desktop connection when an old handshake resolves after manual reconnection', async () => {
  const { init, api, invalidateSession, resetDesktopConnection } = await import('./client')
  const release = delayedInfo()
  const stale = expect(api.post(jobs, { kind: 'reads_zip' })).rejects.toMatchObject(failed)
  invalidateSession()
  resetDesktopConnection()
  const fresh = init()
  await fresh
  release()
  await stale
  expect(init()).toBe(fresh)
  server.mockResolvedValueOnce(Response.json([]))
  await api.get(jobs)
  expect(ipc).toHaveBeenCalledTimes(2)
  expect(server).toHaveBeenCalledTimes(1)
  expect(server.mock.calls[0][0]).toBe(info.base_url + jobs)
  expect(server.mock.calls[0][1].headers.Authorization).toBe('Bearer ' + info.token)
})

it('stops a queued retry after manual reconnection and forgets the previous successful connection', async () => {
  const { init, resetDesktopConnection } = await import('./client')
  ipc.mockRejectedValueOnce(new Error('starting')).mockResolvedValue(info)
  const stale = expect(init()).rejects.toMatchObject(failed)
  await vi.advanceTimersByTimeAsync(50)
  resetDesktopConnection()
  const fresh = init()
  await fresh
  await vi.advanceTimersByTimeAsync(5000)
  await stale
  expect(init()).toBe(fresh)
  expect(ipc).toHaveBeenCalledTimes(2)
  resetDesktopConnection()
  await init()
  expect(ipc).toHaveBeenCalledTimes(3)
})

it.each([
  { ...info, base_url: 'http://localhost:51312' },
  { ...info, base_url: 'http://127.0.0.1:0' },
  { ...info, base_url: 'http://127.0.0.1:65536' },
  { ...info, base_url: info.base_url + '/other' },
  { ...info, token: '' },
])('rejects a malformed desktop response before any HTTP requests', async (reply) => {
  const { api } = await import('./client')
  ipc.mockResolvedValue(reply)
  await expect(api.get(jobs)).rejects.toMatchObject(failed)
  expect(ipc).toHaveBeenCalledTimes(1)
  expect(server).not.toHaveBeenCalled()
})

it('keeps browser requests same-origin without IPC and without a bearer token', async () => {
  vi.mocked(isTauri).mockReturnValue(false)
  const { api, init, resetDesktopConnection, requiresSignIn } = await import('./client')
  const original = init()
  server.mockResolvedValueOnce(Response.json([]))
  await api.get(jobs)
  expect(ipc).not.toHaveBeenCalled()
  expect(server.mock.calls[0][0]).toBe(jobs)
  expect(server.mock.calls[0][1].headers).not.toHaveProperty('Authorization')
  expect(server.mock.calls[0][1].credentials).toBe('same-origin')
  server.mockResolvedValueOnce(Response.json({ ok: true }))
  await api.post('/api/v1/auth/logout')
  resetDesktopConnection()
  expect(init()).toBe(original)
  expect(requiresSignIn()).toBe(true)
  await expect(api.post(jobs)).rejects.toMatchObject({ status: 401, body: { code: 'SESSION_ENDED' } })
  expect(server).toHaveBeenCalledTimes(2)
})
