// SPDX-License-Identifier: AGPL-3.0-only
import { createPinia } from 'pinia'
import { h, nextTick, ref } from 'vue'
import { createMemoryHistory, createRouter } from 'vue-router'
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { i18n } from '../../i18n'
import { useApp } from '../../stores/app'
import { useLive } from '../../stores/live'
import CompareWorkspace from './CompareWorkspace.vue'

// Only mock transport. Exercise the real comparison, queue, polling and router.
const mock = vi.hoisted(() => ({ request: vi.fn(), post: vi.fn(), requestId: vi.fn() }))
vi.mock('../../api/client', () => ({ api: { post: mock.post }, request: mock.request, requestId: mock.requestId }))
const locale = i18n.global.locale.value
enableAutoUnmount(afterEach)
beforeEach(() => {
  i18n.global.locale.value = 'en'
  vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] })
  vi.resetAllMocks()
  let counter = 0
  mock.requestId.mockImplementation(() => 'request-' + ++counter)
})
afterEach(() => {
  vi.useRealTimers()
  i18n.global.locale.value = locale
})

const digest = 'ab'.repeat(32)
const other = 'bc'.repeat(32)
const hidden = '/private-demo/hidden'
const file = (id: string) => ({
  id, display_name: 'same.fastq', format: 'fastq', path: hidden + id,
  byte_size: 2048, exists: true, sha256: digest as string | null,
  mtime: '2026-01-01T00:00:00Z', created_at: '2026-02-01T00:00:00Z',
})
const job = (id: string, state = 'completed', sha256 = digest) => ({
  id: 'job-' + id, input_file_id: id, kind: 'sha256', state, progress_value: 0.37,
  title: hidden, input_redacted: hidden, error_message: hidden,
  result: state === 'completed' ? { sha256 } : null,
})
function deferred<T>() {
  let resolve!: (v: T) => void
  const promise = new Promise<T>((done) => { resolve = done })
  return { promise, resolve }
}

async function render() {
  const pinia = createPinia()
  const app = useApp(pinia)
  app.auth = { mode: 'server', setup_required: false, authenticated: true }
  const live = useLive(pinia)
  const router = createRouter({
    history: createMemoryHistory(),
    routes: [{ path: '/', component: {} }, { path: '/jobs', component: {} }],
  })
  await router.push('/')
  const files: Record<string, ReturnType<typeof file>> = { a: file('a'), b: file('b'), c: file('c') }
  const conflicts = new Set<string>()
  const record = (id: string) => ({
    file: { ...files[id] }, matches: [], index_candidates: [], checksum_conflict: conflicts.has(id),
  })
  const get = vi.fn((id: string): unknown => record(id))
  const poll = vi.fn((id: string): unknown => job(id))
  const events: string[] = []
  mock.request.mockImplementation((method, url) => {
    if (method !== 'GET') throw Error('Unexpected method')
    const registration = /^\/api\/v1\/files\/([abc])$/.exec(url)
    if (registration) {
      events.push('get-' + registration[1])
      return get(registration[1])
    }
    const task = /^\/api\/v1\/jobs\/job-([abc])$/.exec(url)
    if (!task) throw Error('Unexpected URL')
    events.push('poll-' + task[1])
    return poll(task[1])
  })
  const submit = vi.fn((id: string): unknown => job(id))
  mock.post.mockImplementation((_url, body) => {
    events.push('post-' + body.file_id)
    return submit(body.file_id)
  })
  const open = ref(true)
  const ids = ref<[string, string]>(['a', 'b'])
  const view = mount({
    setup() {
      return () => open.value ? h(CompareWorkspace, { ids: ids.value, onClose: () => { open.value = false } }) : null
    },
  }, { attachTo: document.body, global: { plugins: [pinia, i18n, router] } })
  const select = (name: string) => '[data-test="compare-' + name + '"]'
  const has = (name: string) => view.find(select(name)).exists()
  const el = (name: string) => view.get(select(name))
  const click = async (name: string) => {
    await el(name).trigger('click')
    await flushPromises()
  }
  const phase = () => view.find(select('check-state')).attributes('data-state')
  const outcome = () => el('outcome').attributes('data-status')
  const links = () => el('check-state').findAll('a').map((a) => a.attributes('href'))
  const start = async () => {
    await click('rehash')
    await click('confirm')
  }
  const noSecrets = () => {
    expect(view.html()).not.toContain(hidden)
    expect(view.html()).not.toContain(digest)
    expect(view.html()).not.toContain(other)
    expect(view.html()).not.toContain(digest.toUpperCase())
    for (const args of [...mock.request.mock.calls, ...mock.post.mock.calls]) {
      expect(JSON.stringify(args)).not.toMatch(/hidden|same\.fastq|[a-f0-9]{64}/i)
    }
  }
  await flushPromises()
  return { view, app, live, ids, files, conflicts, record, submit, poll, get, events, has, el, click, phase, outcome, links, start, noSecrets }
}

it('previews both sizes, permits cancellation with Esc and never submits without a fresh confirmation', async () => {
  const { events, el, click, has, noSecrets } = await render()
  expect(events).toEqual(['get-a', 'get-b'])
  await click('rehash')
  expect(el('plan').text()).toContain('4.0 KiB')
  expect(el('plan').text()).toContain('A · 2.0 KiB')
  expect(el('plan').text()).toContain('B · 2.0 KiB')
  expect(document.activeElement).toBe(el('plan').element)
  await el('plan').trigger('keydown', { key: 'Escape' })
  await nextTick()
  expect(document.activeElement).toBe(el('rehash').element)
  await click('rehash')
  await click('dismiss')
  expect(has('plan')).toBe(false)
  expect(mock.post).not.toHaveBeenCalled()
  noSecrets()
})

it.each(['timeout', 'file update', 'disconnect', 'selection', 'session'])('invalidates consent after %s', async (cause) => {
  const { ids, live, app, click, has, phase } = await render()
  await click('rehash')
  if (cause === 'timeout') await vi.advanceTimersByTimeAsync(60001)
  if (cause === 'file update') live.filesTick++
  if (cause === 'disconnect') live.connected = false
  if (cause === 'selection') ids.value = ['c', 'b']
  if (cause === 'session') app.auth = null
  await flushPromises()
  expect(has('plan')).toBe(false)
  expect(has('confirm')).toBe(false)
  if (!['selection', 'session'].includes(cause)) expect(phase()).toBe('expired')
  expect(mock.post).not.toHaveBeenCalled()
})

it('checks A and B sequentially, polls the accepted job, and rechecks both registrations before reporting', async () => {
  const { el, click, submit, poll, events, phase, links, live, noSecrets } = await render()
  submit.mockImplementation((id) => job(id, 'running'))
  poll.mockImplementation((id) => job(id, 'completed', digest.toUpperCase()))
  await click('rehash')
  const confirm = el('confirm')
  await Promise.all([confirm.trigger('click'), confirm.trigger('click')])
  await flushPromises()
  expect(phase()).toBe('running')
  expect(el('check-state').text()).toContain('37.0%')
  expect(links()).toEqual(['/jobs?id=job-a'])
  expect(mock.post).toHaveBeenCalledTimes(1)
  // A local FilesChanged event may arrive before the completed poll.
  live.filesTick++
  await vi.advanceTimersByTimeAsync(1800)
  expect(events.indexOf('post-b')).toBeGreaterThan(events.indexOf('poll-a'))
  expect(links()).toEqual(['/jobs?id=job-b'])
  expect(mock.post.mock.calls.map(([url, body]) => [url, body])).toEqual([
    ['/api/v1/jobs', { kind: 'sha256', file_id: 'a', client_request_id: 'request-1' }],
    ['/api/v1/jobs', { kind: 'sha256', file_id: 'b', client_request_id: 'request-2' }],
  ])
  expect(phase()).toBe('running')
  noSecrets()
  live.filesTick++
  await vi.advanceTimersByTimeAsync(1800)
  expect(phase()).toBe('match')
  expect(events.slice(events.indexOf('poll-b') + 1)).toContain('get-a')
  expect(events.slice(events.indexOf('poll-b') + 1)).toContain('get-b')
  expect(links()).toEqual(['/jobs?id=job-a', '/jobs?id=job-b'])
  noSecrets()
  live.filesTick++
  await nextTick()
  expect(phase()).toBe('expired')
  expect(links()).toEqual([])
  expect(mock.post).toHaveBeenCalledTimes(2)
})

it('uses new measurements when recorded hashes were missing and expires the result without resubmitting', async () => {
  const { files, submit, click, start, phase, outcome, noSecrets } = await render()
  files.a.sha256 = null
  files.b.sha256 = null
  await click('refresh')
  expect(outcome()).toBe('unknown')
  submit.mockImplementation((id) => {
    files[id].sha256 = id === 'a' ? digest : other
    return job(id, 'completed', files[id].sha256!)
  })
  await start()
  expect(phase()).toBe('different')
  expect(outcome()).toBe('different')
  await vi.advanceTimersByTimeAsync(300001)
  expect(phase()).toBe('expired')
  expect(mock.post).toHaveBeenCalledTimes(2)
  noSecrets()
})

it.each([
  ['failed', 'failed'], ['interrupted', 'failed'], ['cancelled', 'stopped'],
  ['conflict', 'conflict'], ['lost POST', 'uncertain'], ['wrong file', 'uncertain'], ['invalid hash', 'uncertain'],
] as const)('does not start B if A has %s', async (cause, end) => {
  const { submit, start, phase, outcome, has, noSecrets } = await render()
  submit.mockImplementation((id) => {
    if (cause === 'lost POST') throw Error(hidden)
    if (cause === 'wrong file') return job('b')
    if (cause === 'invalid hash') return job(id, 'completed', 'no')
    if (cause === 'conflict') return { ...job(id, 'failed'), error_code: 'CONFLICT' }
    return job(id, cause)
  })
  await start()
  expect(phase()).toBe(end)
  expect(outcome()).toBe('disputed')
  expect(mock.post).toHaveBeenCalledTimes(1)
  if (end === 'uncertain') expect(has('rehash')).toBe(false)
  noSecrets()
})

it('cancels before submitting A if it no longer matches the consented metadata', async () => {
  const { files, phase, start } = await render()
  files.a.mtime = '2026-02-05T00:00:00Z'
  await start()
  expect(phase()).toBe('conflict')
  expect(mock.post).not.toHaveBeenCalled()
})

it.each(['A registration', 'B registration', 'A checksum', 'A conflict'])(
  'never submits B when %s changed at the end of A',
  async (cause) => {
    const { files, conflicts, submit, phase, start, outcome } = await render()
    submit.mockImplementationOnce((id) => {
      if (cause === 'A registration') files.a.exists = false
      if (cause === 'B registration') files.b.byte_size++
      if (cause === 'A checksum') files.a.sha256 = other
      if (cause === 'A conflict') conflicts.add('a')
      return job(id)
    })
    await start()
    expect(mock.post).toHaveBeenCalledTimes(1)
    expect(phase()).toBe('conflict')
    expect(['disputed', 'unavailable']).toContain(outcome())
  },
)

it('lets the accepted job settle but honors stop before submitting B', async () => {
  const { submit, start, click, phase, outcome, poll, links, has } = await render()
  submit.mockImplementationOnce((id) => job(id, 'running'))
  await start()
  await click('stop')
  expect(phase()).toBe('running')
  expect(has('stop')).toBe(true)
  await vi.advanceTimersByTimeAsync(1800)
  expect(poll).toHaveBeenCalledTimes(1)
  expect(mock.post).toHaveBeenCalledTimes(1)
  expect(phase()).toBe('stopped')
  expect(outcome()).toBe('disputed')
  expect(links()).toEqual(['/jobs?id=job-a'])
})

it.each(['close', 'select another pair', 'disconnect', 'logout'])(
  'does not continue from an accepted but delayed POST after %s',
  async (cause) => {
    const { submit, app, ids, click, live, start, has, phase, noSecrets } = await render()
    const receipt = deferred<ReturnType<typeof job>>()
    submit.mockReturnValueOnce(receipt.promise)
    await start()
    expect(phase()).toBe('running')
    const signal = mock.post.mock.calls[0][2] as AbortSignal
    expect(signal.aborted).toBe(false)
    if (cause === 'close') await click('close')
    if (cause === 'disconnect') live.connected = false
    if (cause === 'select another pair') ids.value = ['c', 'b']
    if (cause === 'logout') app.auth = null
    await nextTick()
    expect(signal.aborted).toBe(true)
    receipt.resolve(job('a'))
    await flushPromises()
    if (cause === 'disconnect') {
      expect(phase()).toBe('uncertain')
      live.connected = true
      await vi.advanceTimersByTimeAsync(160)
      expect(has('rehash')).toBe(false)
    } else {
      expect(has('check-state')).toBe(false)
    }
    expect(mock.post).toHaveBeenCalledTimes(1)
    noSecrets()
  },
)

it.each(['disconnect', 'lost POST'])('keeps retry blocked across repeated connection drops after %s', async (cause) => {
  const { submit, live, has, el, click, start, phase, outcome, noSecrets } = await render()
  submit.mockImplementationOnce((id) => {
    if (cause === 'lost POST') throw Error(hidden)
    return job(id, 'running')
  })
  await start()
  if (cause === 'disconnect') live.connected = false
  await nextTick()
  expect(phase()).toBe('uncertain')
  for (let i = 0; i < 2; i++) {
    live.connected = true
    live.filesTick++
    await vi.advanceTimersByTimeAsync(160)
    expect(outcome()).toBe('disputed')
    expect(has('rehash')).toBe(false)
    live.connected = false
    await nextTick()
    expect(phase()).toBe('uncertain')
  }
  live.connected = true
  await vi.advanceTimersByTimeAsync(160)
  await click('refresh')
  expect(has('rehash')).toBe(false)
  const acknowledge = el('check-state').get('button')
  expect(acknowledge.text()).toBe('I checked Jobs')
  await acknowledge.trigger('click')
  expect(has('rehash')).toBe(true)
  expect(outcome()).toBe('disputed')
  await click('rehash')
  expect(has('confirm')).toBe(true)
  expect(mock.post).toHaveBeenCalledTimes(1)
  noSecrets()
})

it.each(['metadata', 'recorded hash', 'conflict flag'])('rejects late A changes after B finishes (%s)', async (change) => {
  const { files, conflicts, submit, start, phase, outcome, noSecrets } = await render()
  submit.mockImplementation((id) => {
    if (id === 'b') {
      if (change === 'metadata') files.a.created_at = '2026-09-09T00:00:00Z'
      if (change === 'recorded hash') files.a.sha256 = other
      if (change === 'conflict flag') conflicts.add('a')
    }
    return job(id)
  })
  await start()
  expect(mock.post).toHaveBeenCalledTimes(2)
  expect(phase()).toBe('conflict')
  expect(outcome()).toBe('disputed')
  noSecrets()
})

it.each(['files changed', 'disconnect', 'timeout'])('discards final in-flight results after %s', async (cause) => {
  const { live, record, submit, get, start, phase, noSecrets } = await render()
  const waiting = deferred<ReturnType<typeof record>>()
  let final = false
  submit.mockImplementation((id) => {
    if (id === 'b') final = true
    return job(id)
  })
  get.mockImplementation((id) => final && id === 'a' ? waiting.promise : record(id))
  await start()
  expect(phase()).toBe('running')
  if (cause === 'files changed') live.filesTick++
  if (cause === 'disconnect') live.connected = false
  if (cause === 'timeout') {
    await vi.advanceTimersByTimeAsync(21000)
    expect(phase()).not.toBe('running')
  }
  waiting.resolve(record('a'))
  await flushPromises()
  expect(['conflict', 'failed', 'uncertain']).toContain(phase())
  expect(mock.post).toHaveBeenCalledTimes(2)
  noSecrets()
})

it('does not display two task links for a duplicated job identifier', async () => {
  const { submit, start, phase, links, outcome } = await render()
  submit.mockImplementation((id) => ({ ...job(id), id: 'shared' }))
  await start()
  expect(phase()).not.toBe('match')
  expect(outcome()).toBe('disputed')
  expect(links()).toEqual(['/jobs?id=shared'])
})
