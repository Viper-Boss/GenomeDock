// SPDX-License-Identifier: AGPL-3.0-only
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { createPinia } from 'pinia'
import { createMemoryHistory, createRouter } from 'vue-router'
import { nextTick } from 'vue'
import type { Job } from '../api/types'
import { useApp } from '../stores/app'
import { useLive } from '../stores/live'
import { i18n } from '../i18n'
import { dateTime } from '../utils/format'
import JobsView from './JobsView.vue'
import { isArchive } from './jobHistory'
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
  return { view, router, live: useLive(pinia), app: useApp(pinia) }
}
const rows = (items: Job[], total = items.length) => ({ items, total })
it('labels both verification passes and shows verified counts only with evidence', async () => {
  const checked = { ...make('converted', 'cram_to_bam', 'completed'), result: { verified_records: 1201 } }
  const first = { ...make('first', 'bam_to_cram', 'verifying'), stage: 'verify_input_reads' }
  const second = { ...make('second', 'sam_to_bam', 'verifying'), stage: 'verify_output_reads' }
  api.get.mockImplementation(async (url: string) => {
    if (url.includes('?group=')) return rows([checked, first, second])
    if (url.endsWith('/converted')) return checked
    return response(url)
  })
  const { view } = await render('converted')
  expect(view.text()).toContain('Reading original records')
  expect(view.text()).toContain('Comparing converted records')
  expect(view.text()).toContain('Verified alignment records · 1,201')
  expect(view.text()).toContain('Optional tags were not compared')
})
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

const checksum = {
  ...make('5acd9f7411', 'sha256', 'completed'),
  input_file_id: 'file-a',
  params: { request: { kind: 'sha256', file_id: 'file-a', client_request_id: 'client' } },
}
const quick = { ...make('bee01a4471', 'quickcheck', 'completed'), input_file_id: 'file-b' }
const signedIn = { authenticated: true, mode: 'server', setup_required: false }
const file = {
  id: 'file-a',
  exists: true,
  display_name: '合成 样本.fq.gz',
  path: 'C:\\private-path\\合成 样本.fq.gz',
}
const toggle = '#check-input-toggle'
const revealed = '#check-input-name'
const lookups = () => api.get.mock.calls.filter(([url]) => url.startsWith('/api/v1/files/'))
async function checks(lookup: () => unknown, job: Job = checksum) {
  api.get.mockImplementation(async (url: string) => {
    if (url.startsWith('/api/v1/files/')) return lookup()
    if (url.includes('?group=')) return rows([job, quick])
    return [job, quick].find((j) => url.endsWith('/' + j.id)) ?? response(url)
  })
  return render(job.id)
}

it('distinguishes file checks by localized title, time and short ID without treating them as archives', async () => {
  const { view, router, app } = await checks(() => ({ file }))
  const titles = view.findAll('.task-title')
  for (const [i, job] of [checksum, quick].entries()) {
    expect(isArchive(job)).toBe(false)
    expect(titles[i].text()).toContain('#' + job.id.slice(0, 8))
    expect(titles[i].text()).toContain(dateTime(job.created_at, 'en'))
    expect(titles[i].text()).toContain(i ? 'Quick structural check' : 'File checksum')
  }
  expect(view.get('.detail').text()).toContain('#5acd9f74')
  expect(view.findComponent(JobAction).props('job').title).toBe('File checksum · SHA-256 #5acd9f74')
  expect(view.get('.detail').text()).toContain(dateTime(checksum.created_at, 'en'))
  expect(view.find(toggle).exists()).toBe(false)
  app.auth = signedIn
  await nextTick()
  expect(view.html()).not.toContain(checksum.title)
  expect(view.html()).not.toContain(file.display_name)
  expect(lookups()).toHaveLength(0)
  await view.get(toggle).trigger('click')
  await flushPromises()
  expect(lookups()).toHaveLength(1)
  expect(lookups()[0][0]).toBe('/api/v1/files/file-a')
  expect(view.get(revealed).text()).toBe(file.display_name)
  expect(view.html()).not.toContain('private-path')
  expect(view.get('.ct').text()).not.toContain(file.display_name)
  expect(router.currentRoute.value.query).toEqual({ id: checksum.id })
  await view.get(toggle).trigger('keydown', { key: 'Escape' })
  expect(view.html()).not.toContain(file.display_name)
  await view.get(toggle).trigger('click')
  await flushPromises()
  expect(lookups()).toHaveLength(2)
  i18n.global.locale.value = 'zh-CN'
  await titles[1].trigger('click')
  await flushPromises()
  expect(view.html()).not.toContain(file.display_name)
  expect(view.text()).toContain('文件校验 · SHA-256')
  expect(view.get('.detail').text()).toContain('文件结构快检')
  expect(view.get('.detail').text()).toContain('#bee01a44')
  expect(view.get(toggle).text()).toBe('查看输入文件名')
  expect(router.currentRoute.value.query).toEqual({ id: quick.id })
  expect(lookups()).toHaveLength(2)
})

it('aborts late input detail on navigation and session changes and hides on file updates', async () => {
  const first = deferred<unknown>()
  const second = deferred<unknown>()
  const bam = { id: 'file-b', exists: true, path: '/private-path/demo.bam', display_name: 'demo.bam' }
  const replies = [first.promise, { file: bam }, second.promise]
  const { view, router, app, live } = await checks(() => replies.shift())
  app.auth = signedIn
  await nextTick()
  await view.get(toggle).trigger('click')
  await router.push({ path: '/jobs', query: { id: quick.id } })
  await flushPromises()
  expect(lookups()[0][1].aborted).toBe(true)
  await view.get(toggle).trigger('click')
  await flushPromises()
  first.resolve({ file })
  await flushPromises()
  expect(view.get(revealed).text()).toBe('demo.bam')
  expect(view.html()).not.toContain(file.display_name)
  live.filesTick++
  await nextTick()
  expect(view.find(revealed).exists()).toBe(false)
  await view.get(toggle).trigger('click')
  app.clearSession()
  await nextTick()
  expect(lookups()[2][1].aborted).toBe(true)
  second.resolve({ file: bam })
  await flushPromises()
  expect(view.find(toggle).exists()).toBe(false)
  expect(view.html()).not.toContain('demo.bam')
})

it.each([
  [{ passed: false, exit_code: 4 }, 'Check failed', '快检未通过', 'err'],
  [{ passed: true, exit_code: 0 }, 'Check passed', '快检通过', 'ok'],
  [{ passed: true }, 'Check passed', '快检通过', 'ok'],
  [{ passed: 'false' }, 'Unknown', '结果未知', 'warn'],
  [{ passed: true, exit_code: 1 }, 'Unknown', '结果未知', 'warn'],
  [null, 'Unknown', '结果未知', 'warn'],
] as const)('separates a finished task from the quick check result %j', async (result, label, zh, tone) => {
  const item = { ...quick, id: 'check-result', result }
  const { view } = await checks(() => ({}), item)
  expect(view.get('tbody tr .check-result').text()).toBe(label)
  expect(view.get('.detail .check-result strong').text()).toBe(label)
  expect(view.get('.detail .check-result').classes()).toContain(tone)
  expect(view.get('.detail').text()).toContain('Task finished')
  expect(view.get('.detail').text()).not.toContain('exit_code')
  if (tone === 'ok') expect(view.get('.detail .check-result').text()).toContain('does not prove')
  i18n.global.locale.value = 'zh-CN'
  await nextTick()
  expect(view.get('tbody tr .check-result').text()).toBe(zh)
  expect(view.get('.detail .check-result strong').text()).toBe(zh)
})

it('shows a live negative result and clears it when another task is opened', async () => {
  const item = make('running-check', 'quickcheck', 'running')
  const { view, live, router } = await checks(() => ({}), item)
  expect(view.find('.detail .check-result').exists()).toBe(false)
  live.updateJob({ ...item, state: 'completed', result: { passed: false } })
  await flushPromises()
  expect(view.get('.detail .check-result.err').text()).toContain('Check failed')
  expect(view.get('tbody tr .check-result.err').text()).toContain('Check failed')
  await router.push({ path: '/jobs', query: { id: quick.id } })
  await flushPromises()
  expect(view.get('.detail .check-result.warn').text()).toContain('Unknown')
  expect(view.find('.detail .check-result.err').exists()).toBe(false)
})

it('treats a SHA-256 as a measurement and only reveals it on demand within the current session', async () => {
  const digest = 'F1'.repeat(32)
  const item = { ...checksum, result: { sha256: digest, note: '/private-path/hidden.fq' } }
  const { view, router, live, app } = await checks(() => ({}), item)
  const button = '#check-digest-toggle'
  expect(view.get('tbody tr .check-result').text()).toBe('Calculated')
  expect(view.get('.detail .check-result').text()).toContain('Compare it')
  expect(view.find(button).exists()).toBe(false)
  expect(view.html()).not.toContain(digest)
  app.auth = signedIn
  await nextTick()
  expect(view.html()).not.toContain(digest)
  await view.get(button).trigger('click')
  expect(view.get('.check-digest code').text()).toBe(digest)
  expect(view.html()).not.toContain('private-path')
  expect(view.get('.ct').text()).not.toContain(digest)
  expect(router.currentRoute.value.query).toEqual({ id: checksum.id })
  await view.get(button).trigger('keydown', { key: 'Escape' })
  expect(view.html()).not.toContain(digest)
  await view.get(button).trigger('click')
  live.connected = false
  await nextTick()
  expect(view.html()).not.toContain(digest)
  live.connected = true
  await nextTick()
  await view.get(button).trigger('click')
  app.auth = { ...signedIn, authenticated: false }
  await nextTick()
  expect(view.html()).not.toContain(digest)
  app.auth = signedIn
  i18n.global.locale.value = 'zh-CN'
  await nextTick()
  expect(view.get(button).attributes('aria-expanded')).toBe('false')
  expect(view.get('.detail .check-result').text()).toContain('交付验收')
  await view.get(button).trigger('click')
  await router.push({ path: '/jobs', query: { id: quick.id } })
  await flushPromises()
  expect(view.html()).not.toContain(digest)
  expect(lookups()).toHaveLength(0)
})

it.each([null, 'x'.repeat(64), 'a'.repeat(63), '/private-path/result', true])(
  'does not claim a completed file checksum contains a usable result for %j',
  async (sha256) => {
    const { view, app } = await checks(() => ({}), { ...checksum, result: { sha256 } })
    app.auth = signedIn
    await nextTick()
    expect(view.get('.detail .check-result.warn').text()).toContain('Unknown')
    expect(view.find('#check-digest-toggle').exists()).toBe(false)
    expect(view.html()).not.toContain('private-path')
  },
)

it('withholds names for missing, inaccessible, mismatched or unsafe file details', async () => {
  const bad = [
    { ...file, exists: false },
    { ...file, id: 'file-z' },
    { ...file, path: '/private-path/another.fq.gz' },
    { ...file, display_name: file.path },
    { ...file, display_name: 'hidden\u202epath', path: '/private-path/hidden\u202epath' },
    { ...file, path: '' },
  ]
  const { view, app } = await checks(() => {
    if (bad.length) return { file: bad.shift() }
    throw new Error(file.path)
  })
  app.auth = signedIn
  await nextTick()
  const attempts = bad.length + 1
  for (let i = 0; i < attempts; i++) {
    await view.get(toggle).trigger('click')
    await flushPromises()
    expect(view.find(revealed).exists()).toBe(false)
    expect(view.get('.detail').text()).toContain('File name unavailable')
    expect(view.html()).not.toContain('private-path')
    expect(view.html()).not.toContain(file.display_name)
  }
  expect(lookups()).toHaveLength(attempts)
})

it('discards a cancelled lookup and removes revealed text when hidden or disconnected', async () => {
  const late = deferred<unknown>()
  const replies = [late.promise, { file }, { file }]
  const { view, app, live } = await checks(() => replies.shift())
  app.auth = signedIn
  await nextTick()
  await view.get(toggle).trigger('click')
  expect(view.get(toggle).text()).toBe('Cancel lookup')
  await view.get(toggle).trigger('click')
  expect(lookups()[0][1].aborted).toBe(true)
  late.resolve({ file })
  await flushPromises()
  expect(view.html()).not.toContain(file.display_name)
  await view.get(toggle).trigger('click')
  await flushPromises()
  expect(view.get(toggle).attributes('aria-expanded')).toBe('true')
  await view.get(toggle).trigger('click')
  expect(view.html()).not.toContain(file.display_name)
  await view.get(toggle).trigger('click')
  await flushPromises()
  live.connected = false
  await nextTick()
  expect(view.html()).not.toContain(file.display_name)
  expect(view.get(toggle).attributes('aria-expanded')).toBe('false')
})

it.each([
  { ...checksum, input_file_id: null },
  { ...checksum, input_file_id: '../file-a' },
  { ...checksum, input_file_id: 'constructor', params: {} },
  { ...checksum, params: { request: { kind: 'sha256', file_id: 'file-b' } } },
  { ...checksum, params: { request: { kind: 'quickcheck', file_id: 'file-a' } } },
])('does not request an invalid or inconsistent input ID', async (job) => {
  const { view, app } = await checks(() => ({ file }), job)
  app.auth = signedIn
  await nextTick()
  expect(view.find(toggle).exists()).toBe(false)
  expect(lookups()).toHaveLength(0)
})
