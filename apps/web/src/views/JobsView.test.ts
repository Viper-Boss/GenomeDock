// SPDX-License-Identifier: AGPL-3.0-only
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { createPinia } from 'pinia'
import { createMemoryHistory, createRouter } from 'vue-router'
import { nextTick } from 'vue'
import type { Job } from '../api/types'
import { useLive } from '../stores/live'
import { i18n } from '../i18n'
import JobsView from './JobsView.vue'
import JobAction from '../components/JobAction.vue'

const api = vi.hoisted(() => ({ get: vi.fn(), post: vi.fn() }))
vi.mock('../api/client', () => ({ api }))
const original = i18n.global.locale.value
enableAutoUnmount(afterEach)
const old = make('9f7e6741bb', 'reads_zip', 'completed')
const other = make('adc319147f', 'instrument_zip', 'completed')
const active = make('fb6501ba77', 'reads_cram', 'running')
const check = make('93ab67bb50', 'pack_verify', 'completed')
const listCalls = () => api.get.mock.calls.filter(([url]) => url.includes('?group='))
const detailCalls = (id: string) => api.get.mock.calls.filter(([url]) => url.endsWith('/jobs/' + id))
const archive = '[data-group=archive]'
function make(id: string, kind: Job['kind'], state: Job['state']) {
  return {
    id,
    kind,
    state,
    title: 'private-sample.zip',
    created_at: '2026-12-15T11:22:12Z',
    stage: null,
    progress_kind: 'unsupported',
    params: kind === 'pack_verify' ? { source_job_id: '9f7e6741bb' } : {},
    result:
      state === 'completed'
        ? kind === 'pack_verify'
          ? { verified: true, bytes: 1, index_bytes: 0 }
          : {
              paired: false,
              sha256: 'a'.repeat(64),
              file_count: 1,
              skipped: 0,
              reads: 1,
              bases: 34,
              formats: {},
              bytes: 1,
              input_bytes: 8,
            }
        : null,
  } as Job
}
function deferred<T>() {
  let resolve!: (value: T) => void
  const promise = new Promise<T>((done) => {
    resolve = done
  })
  return { resolve, promise }
}
async function render(id = '', group?: string) {
  const router = createRouter({
    history: createMemoryHistory(),
    routes: [
      { path: '/jobs', component: JobsView },
      { path: '/convert', component: { render: () => null } },
    ],
  })
  await router.push({ path: '/jobs', query: { ...(id ? { id } : {}), ...(group ? { group } : {}) } })
  const pinia = createPinia()
  const view = mount(JobsView, { attachTo: document.body, global: { plugins: [router, pinia, i18n] } })
  await flushPromises()
  return { view, router, live: useLive(pinia) }
}
const rows = (items: Job[], total = items.length) => ({ items, total })
it('honours an archive shortcut both on entry and from within the task center', async () => {
  api.get.mockImplementation(async (url: string) =>
    url.includes('group=archive') ? rows([check]) : response(url),
  )
  const { view, router } = await render('', 'archive')
  expect(listCalls()).toHaveLength(1)
  expect(listCalls()[0][0]).toContain('group=archive&page=1')
  expect(view.get(archive).attributes('aria-pressed')).toBe('true')
  expect(router.currentRoute.value.query).toEqual({ group: 'archive', id: check.id })
  await view.get('[data-group=all]').trigger('click')
  await flushPromises()
  expect(router.currentRoute.value.query).toEqual({ id: active.id })
  await router.push('/jobs?group=archive')
  await flushPromises()
  expect(view.find('#pack-verified').exists()).toBe(true)
  expect(view.get(archive).attributes('aria-pressed')).toBe('true')
  expect(router.currentRoute.value.query).toEqual({ group: 'archive', id: check.id })
})
function response(url: string) {
  if (url.includes('?group=')) return rows([active, other], 115)
  if (url.endsWith('/events') || url.endsWith('/reports')) return []
  return [old, other, active, check].find((j) => url.endsWith('/' + j.id))
}
beforeEach(() => {
  vi.resetAllMocks()
  i18n.global.locale.value = 'en'
  api.get.mockImplementation(async (url: string) => response(url))
})
afterEach(() => {
  vi.useRealTimers()
  i18n.global.locale.value = original
})

it('opens a linked pack beyond page 1, then returns from a check without replacing either task with the first result', async () => {
  const { view, router } = await render(check.id)
  expect(view.get('.detail').text()).toContain('outside the current page')
  expect(view.get('#pack-verified').attributes('data-code')).toBe('match')
  await view.get('#pack-verified button').trigger('click')
  await flushPromises()
  expect(router.currentRoute.value.query.id).toBe(old.id)
  expect(view.find('#read-pack-result').exists()).toBe(true)
  expect(view.get('.detail').text()).toContain('#9f7e6741')
  expect(view.html()).not.toContain(old.title)
  expect(detailCalls(old.id)).toHaveLength(1)
  expect(listCalls()).toHaveLength(1)
  await view.get('.task-title').trigger('click')
  await flushPromises()
  expect(router.currentRoute.value.query).toEqual({ id: active.id })
  expect(view.findComponent(JobAction).props('job').id).toBe(active.id)
  expect(view.find('#read-pack-result').exists()).toBe(false)
})
it('filters archive history, pages through earlier jobs, and keeps that page selected after a direct link', async () => {
  api.get.mockImplementation(async (url: string) => {
    if (url.includes('group=archive')) return rows(url.includes('page=2&') ? [old] : [check], 21)
    return response(url)
  })
  const { view, router } = await render()
  await view.get(archive).trigger('click')
  await flushPromises()
  expect(view.get(archive).attributes('aria-pressed')).toBe('true')
  expect(view.get('.pager').text()).toContain('1 / 2')
  expect(view.get('#jobs-prev').attributes('disabled')).toBeDefined()
  await view.get('#jobs-next').trigger('click')
  await flushPromises()
  expect(listCalls().slice(-1)[0][0]).toContain('group=archive&page=2&page_size=20')
  expect(view.get('#jobs-next').attributes('disabled')).toBeDefined()
  expect(router.currentRoute.value.query).toEqual({ id: old.id })
  await router.push({ path: '/jobs', query: { id: check.id } })
  await flushPromises()
  expect(view.find('#pack-verified').exists()).toBe(true)
  expect(view.get('.pager').text()).toContain('2 / 2')
  await view.get('#jobs-prev').trigger('click')
  await flushPromises()
  expect(view.get('.pager').text()).toContain('1 / 2')
})
it('cancels stale category, detail and event reads including on unmount', async () => {
  const list = deferred<unknown>(),
    detail = deferred<Job>(),
    events = deferred<unknown[]>()
  api.get.mockImplementation(async (url: string) => {
    if (url.includes('group=all')) return list.promise
    if (url.endsWith('/' + old.id)) return detail.promise
    if (url.endsWith('/' + active.id + '/events')) return events.promise
    return response(url)
  })
  const { view, router } = await render(old.id)
  const listSignal = listCalls()[0][1],
    detailSignal = detailCalls(old.id)[0][1]
  await view.get(archive).trigger('click')
  await flushPromises()
  expect(listSignal.aborted && detailSignal.aborted).toBe(true)
  list.resolve(rows([old]))
  detail.resolve(old)
  await flushPromises()
  expect(view.get('.detail').text()).toContain('Reference compression')
  const eventSignal = api.get.mock.calls.find(([path]) => path.endsWith(active.id + '/events'))![1]
  await router.push({ path: '/jobs', query: { id: check.id } })
  await flushPromises()
  expect(eventSignal.aborted).toBe(true)
  events.resolve([{ id: 1, job_id: active.id, message_code: 'stale' }])
  await flushPromises()
  expect(view.text()).not.toContain('stale')
  await view.get('#jobs-refresh').trigger('click')
  const signal = listCalls().slice(-1)[0][1]
  view.unmount()
  expect(signal.aborted).toBe(true)
})
it('ignores progress storms and unrelated terminal updates, refreshes after new jobs or reconnects', async () => {
  vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] })
  const { view, live } = await render(old.id)
  for (let i = 0; i < 30; i++) {
    live.updateJob({ ...active, bytes_written: i })
    await nextTick()
  }
  await vi.advanceTimersByTimeAsync(1200)
  expect(listCalls()).toHaveLength(1)
  live.updateJob(check)
  live.updateJob({ ...active, id: 'another' })
  await nextTick()
  await vi.advanceTimersByTimeAsync(500)
  expect(listCalls()).toHaveLength(2)
  expect(api.get.mock.calls.filter(([url]) => url.endsWith(old.id + '/events'))).toHaveLength(1)
  live.connected = false
  await nextTick()
  expect(view.text()).toContain('disconnected')
  live.connected = true
  live.reconnectTick++
  await flushPromises()
  expect(detailCalls(old.id)).toHaveLength(2)
  expect(listCalls()).toHaveLength(3)
  expect(view.get('.detail').text()).toContain('#9f7e6741')
})
it('updates membership after cancellation without losing the selected job or reloading continuously', async () => {
  vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] })
  let cancelled = false
  api.get.mockImplementation(async (url: string) =>
    url.includes('group=running') ? rows(cancelled ? [] : [active]) : response(url),
  )
  const { view, live } = await render()
  await view.get('[data-group=running]').trigger('click')
  await flushPromises()
  cancelled = true
  live.updateJob({ ...active, state: 'cancelled' })
  await nextTick()
  await vi.advanceTimersByTimeAsync(1800)
  expect(view.findAll('tbody tr')).toHaveLength(0)
  expect(view.get('.detail').text()).toContain('outside the current page')
  expect(view.get('.detail').text()).toContain('Retry')
  expect(listCalls()).toHaveLength(3)
})
it('isolates a failed listing from a valid link, reports missing details, and never echoes server error text', async () => {
  api.get.mockImplementation(async (url: string) => {
    if (url.includes('group=all')) throw new Error('/private/failure')
    if (url.endsWith('/gone')) throw { status: 404, body: { detail: '/private/missing' } }
    return response(url)
  })
  const { view, router } = await render(old.id)
  expect(view.get('.history [role=alert]').text()).toContain('Could not update')
  expect(view.get('.detail').text()).toContain('#9f7e6741')
  await router.push({ path: '/jobs', query: { id: 'gone' } })
  await flushPromises()
  expect(view.get('.detail [role=alert]').text()).toContain('not be found')
  expect(view.find('#read-pack-result').exists()).toBe(false)
  expect(view.html()).not.toContain('/private/')
  const n = api.get.mock.calls.length
  await router.push({ path: '/jobs', query: { id: '../sensitive.zip' } })
  await flushPromises()
  expect(api.get.mock.calls).toHaveLength(n)
})

it('distinguishes a trusted checksum list from archive history and never promises decoding', async () => {
  const current = {
    ...check,
    params: { portable: true },
    result: { verified: true, bytes: 999, index_bytes: 87, portable: true, reference_verified: true },
  }
  api.get.mockImplementation(async (url: string) =>
    url.includes('group=archive') ? rows([current]) : url.endsWith(check.id) ? current : response(url),
  )
  const { view, router } = await render(current.id, 'archive')
  expect(view.get('.task-title').text()).toContain('Checksum list')
  const result = view.get('#pack-verified')
  expect(result.attributes('data-code')).toBe('match')
  expect(result.text()).toContain('SHA-256 matches your checksum list')
  expect(result.text()).toContain('FASTA bytes match')
  expect(result.text()).toContain('CRAM + CRAI')
  expect(result.text()).toContain('cannot establish origin')
  expect(result.text()).not.toContain('Original output')
  expect(view.text()).not.toContain('private-sample')
  expect(view.find('#archive-inspection').exists()).toBe(false)
  await result.get('button').trigger('click')
  await flushPromises()
  expect(router.currentRoute.value.fullPath).toBe('/convert?kind=pack_verify')
})

it.each([
  ['failed', 'REFERENCE_MISMATCH', null, 'reference', 'Reference file mismatch'],
  ['failed', 'CHECKSUM_FAILED', null, 'mismatch', 'SHA-256 mismatch'],
  ['completed', null, null, 'unverified', 'Verification incomplete'],
  ['completed', null, { verified: true, bytes: 2, index_bytes: 0 }, 'unverified', 'Verification incomplete'],
  [
    'completed',
    null,
    { portable: true, verified: true, bytes: 2, index_bytes: 0 },
    'match',
    'The reference was not checked.',
  ],
] as const)(
  'shows portable results only for a complete receipt %s / %s / %j',
  async (state, code, result, marker, label) => {
    const current = { ...check, state, error_code: code, result, params: { portable: true } }
    api.get.mockImplementation(async (url: string) => (url.endsWith(check.id) ? current : response(url)))
    const { view } = await render(check.id)
    expect(view.get('#pack-verified').attributes('data-code')).toBe(marker)
    expect(view.get('#pack-verified').text()).toContain(label)
    expect(view.find('[data-test=reference-verified]').exists()).toBe(false)
    expect(view.find('#archive-inspection').exists()).toBe(false)
  },
)

it('offers the receipt check only after a successful portable ZIP check', async () => {
  const current = {
    ...check,
    params: { portable: true },
    result: { verified: true, portable: true, bytes: 781, index_bytes: 0 },
  }
  api.get.mockImplementation(async (url: string) =>
    url.includes('group=archive') ? rows([current]) : url.endsWith(check.id) ? current : response(url),
  )
  const { view } = await render(current.id, 'archive')
  expect(view.get('[data-test=checked-scope]').text()).toContain('Extracted files have not been checked')
  expect(view.get('#portable-extracted-toggle').attributes('aria-expanded')).toBe('false')
  expect(view.find('#portable-extracted-selected').exists()).toBe(false)
  expect(api.post).not.toHaveBeenCalled()
})

it('keeps extracted-file checks separate from ZIP checks, with the correct read-only byte count', async () => {
  const params = { recovered: true, source_kind: other.kind, source_job_id: other.id }
  const current = {
    ...check,
    params,
    result: { ...params, verified: true, files: 3, bytes: 725, skipped: 1, source_skipped: 2 },
  }
  api.get.mockImplementation(async (url: string) =>
    url.includes('group=archive') ? rows([current]) : url.endsWith(check.id) ? current : response(url),
  )
  const { view, router } = await render(check.id, 'archive')
  expect(view.get('.task-title').text()).toContain('Extracted files')
  expect(view.get('#extract-result').attributes('data-code')).toBe('match')
  expect(view.get('.detail .kv').text()).toContain('725 B')
  expect(view.text()).not.toContain('private-sample')
  expect(view.find('#pack-verified').exists()).toBe(false)
  expect(view.find('#archive-inspection').exists()).toBe(false)
  await view.get('#extract-source').trigger('click')
  await flushPromises()
  expect(router.currentRoute.value.fullPath).toBe('/jobs?id=' + other.id)
})

it('exposes manual output inspection only for an unsuccessful archive, never automatically', async () => {
  const job = { ...old, state: 'interrupted', result: null }
  api.get.mockImplementation(async (url: string) => (url.endsWith(job.id) ? job : response(url)))
  const { view } = await render(job.id)
  expect(view.find('#archive-inspect').exists()).toBe(true)
  expect(view.find('#archive-observation').exists()).toBe(false)
  expect(api.post).not.toHaveBeenCalled()
})
