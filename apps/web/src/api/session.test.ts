// SPDX-License-Identifier: AGPL-3.0-only
import { beforeEach, afterEach, expect, it, vi } from 'vitest'
import { flushPromises } from '@vue/test-utils'
import { createPinia, setActivePinia } from 'pinia'
import { api, errorText, invalidateSession, onUnauthorized, subscribeEvents } from './client'
import type { Job } from './types'
import { latestJob, useLive } from '../stores/live'
import { useApp } from '../stores/app'

function deferred<T>() {
  let resolve!: (item: T) => void
  const promise = new Promise<T>((ok) => {
    resolve = ok
  })
  return { promise, resolve }
}

function feed() {
  let s!: ReadableStreamDefaultController<Uint8Array>
  const stream = new ReadableStream<Uint8Array>({
    start(c) {
      s = c
    },
  })
  return {
    response: new Response(stream, { headers: { 'Content-Type': 'text/event-stream' } }),
    send(type: string, data: unknown) {
      s.enqueue(new TextEncoder().encode('data: ' + JSON.stringify({ type, data }) + '\n\n'))
    },
    end() {
      s.close()
    },
  }
}

let dispose: (() => void) | undefined
let stop: (() => void) | undefined
beforeEach(() => {
  setActivePinia(createPinia())
  vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] })
})
afterEach(() => {
  dispose?.()
  stop?.()
  useLive().stopAll()
  vi.useRealTimers()
  vi.unstubAllGlobals()
})

it('drops broken proxy and transport details, including error pages with private paths', async () => {
  const secret = '/private/SAMPLE_007.vcf'
  const server = vi
    .fn()
    .mockResolvedValueOnce(new Response('Failed to remove download ' + secret, { status: 500 }))
    .mockResolvedValueOnce(new Response('<html>' + secret))
    .mockRejectedValue(new Error(secret))
  vi.stubGlobal('fetch', server)
  for (const load of [
    () => api.del('/api/v1/downloads/a'),
    () => api.get('/api/v1/reports'),
    () => api.get('/api/v1/files'),
    () => api.getText('/api/v1/reports/a/content'),
  ]) {
    const err = await load().catch((e) => e)
    expect(err).toBeInstanceOf(Error)
    expect(JSON.stringify(err)).not.toContain(secret)
    expect(errorText(err, 'en')).not.toContain(secret)
  }
})

it('stops the stream after a revoked session without a retry loop', async () => {
  const server = vi.fn().mockResolvedValue(new Response('', { status: 401 }))
  vi.stubGlobal('fetch', server)
  const expired = vi.fn(),
    state = vi.fn()
  dispose = onUnauthorized(expired)
  stop = subscribeEvents(vi.fn(), state)
  await flushPromises()
  await vi.advanceTimersByTimeAsync(60000)
  expect(expired).toHaveBeenCalledTimes(1)
  expect(state.mock.calls).toEqual([[false]])
  expect(server).toHaveBeenCalledTimes(1)
})

it('an old stream cannot invalidate a new session or refill the store after logout', async () => {
  const response = deferred<Response>(),
    receive = vi.fn(),
    state = vi.fn(),
    expired = vi.fn()
  vi.stubGlobal('fetch', vi.fn().mockReturnValue(response.promise))
  dispose = onUnauthorized(expired)
  stop = subscribeEvents(receive, state)
  await flushPromises()
  stop()
  response.resolve(new Response('', { status: 401 }))
  await flushPromises()
  expect(expired).not.toHaveBeenCalled()
  expect(state).not.toHaveBeenCalled()
  const input = feed()
  vi.stubGlobal('fetch', vi.fn().mockResolvedValue(input.response))
  stop = subscribeEvents(receive, state)
  await flushPromises()
  stop()
  input.send('files_changed', {})
  input.end()
  await flushPromises()
  expect(receive).not.toHaveBeenCalled()
  expect(state.mock.calls).toEqual([[true]])
})

it('clears locally cached jobs, downloads, notices, monitor samples and disk status', async () => {
  const input = feed()
  vi.stubGlobal('fetch', vi.fn().mockResolvedValue(input.response))
  const live = useLive(),
    app = useApp()
  app.auth = { authenticated: true, mode: 'server', setup_required: false }
  app.toast('Old toast')
  live.start()
  await flushPromises()
  input.send('job_updated', { id: 'abc', state: 'running' })
  input.send('downloads_updated', { active: 2 })
  input.send('monitor', { cpu: 50 })
  input.send('usage_stats', { enabled: true })
  input.send('monitor_idle', {})
  await flushPromises()
  expect(live.monitorActive).toBe(true)
  expect(live.samples.length).toBe(1)
  expect(live.downloads?.active).toBe(2)
  expect(live.jobs.abc).toBeTruthy()
  expect(app.usage?.enabled).toBe(true)
  live.stopAll()
  app.clearSession()
  input.send('job_updated', { id: 'late', state: 'completed' })
  input.end()
  app.toast('Late message')
  await flushPromises()
  expect(live.jobs).toEqual({})
  expect(live.downloads).toBeNull()
  expect(live.samples).toEqual([])
  expect(live.monitorActive).toBe(false)
  expect(app.toasts).toEqual([])
  expect(app.auth).toBeNull()
  expect(app.usage).toBeNull()
})

it('a late response cannot populate the new session with a report or revoke it', async () => {
  const response = deferred<Response>(),
    report = deferred<Response>(),
    expired = vi.fn()
  vi.stubGlobal('fetch', vi.fn().mockReturnValueOnce(response.promise).mockReturnValueOnce(report.promise))
  dispose = onUnauthorized(expired)
  const n = api.get('/api/v1/dashboard').catch((e) => e)
  const text = api.getText('/api/v1/reports/test/content').catch((e) => e)
  await flushPromises()
  invalidateSession()
  response.resolve(new Response('', { status: 401 }))
  report.resolve(new Response('previous session content'))
  for (const item of await Promise.all([n, text]))
    expect(item).toMatchObject({ body: { code: 'SESSION_ENDED' } })
  expect(expired).not.toHaveBeenCalled()
})

it('refreshes on reconnect and rejects late progress after completion or checkpoint cleanup', async () => {
  const input = feed(),
    retry = feed()
  vi.stubGlobal('fetch', vi.fn().mockResolvedValueOnce(input.response).mockResolvedValueOnce(retry.response))
  const live = useLive()
  live.start()
  await flushPromises()
  input.send('job_updated', { id: 'old', state: 'running' })
  input.send('job_updated', { id: 'final', state: 'completed' })
  input.send('job_updated', { id: 'final', state: 'running' })
  input.end()
  await flushPromises()
  expect(live.connected).toBe(false)
  await vi.advanceTimersByTimeAsync(1005)
  expect(live.connected).toBe(true)
  expect(live.jobs.old).toBeUndefined()
  expect(live.jobs.final.state).toBe('completed')
  expect(live.reconnectTick).toBe(1)
  const snapshot = { id: 'id', state: 'cancel_requested' } as Job
  const old = { id: 'id', state: 'running' } as Job
  expect(latestJob(snapshot, old)).toBe(snapshot)
  const publishing = { ...snapshot, state: 'verifying', stage: 'publishing' } as Job
  expect(latestJob(publishing, old)).toBe(publishing)
  const removed = {
    ...snapshot,
    state: 'failed',
    params: {},
    result: { checkpoint: { cleaned: true } },
  } as Job
  const stale = { ...removed, params: { checkpoint_id: 'old' }, result: null }
  expect(latestJob(removed, stale)).toBe(removed)
  expect(latestJob(stale, removed)).toBe(removed)
  live.stopAll()
  retry.end()
})
