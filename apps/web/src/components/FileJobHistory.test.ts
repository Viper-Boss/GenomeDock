// SPDX-License-Identifier: AGPL-3.0-only
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { createPinia } from 'pinia'
import { enableAutoUnmount, flushPromises, mount, RouterLinkStub } from '@vue/test-utils'
import { i18n } from '../i18n'
import { useLive } from '../stores/live'
import { useApp } from '../stores/app'
import type { Job } from '../api/types'
import FileDrawer from './FileDrawer.vue'
import FileJobHistory from './FileJobHistory.vue'

const api = vi.hoisted(() => ({ get: vi.fn(), post: vi.fn(), put: vi.fn() }))
vi.mock('../api/client', () => ({ api, errorText: String, requestId: () => 'request' }))
vi.mock('vue-router', () => ({ useRouter: () => ({ push: vi.fn() }) }))

const original = i18n.global.locale.value
const privateText = '/never-show/private-file.vcf'
const digest = 'a'.repeat(64)
const test = (name: string) => '[data-test="' + name + '"]'
const historyTab = test('file-history-tab')
const historyLink = test('file-history-job')
const error = test('file-history-error')
function detail(id: string, exists = true, conflict = false) {
  return {
    file: {
      id, display_name: 'sample-' + id, path: privateText, path_redacted: '…', format: 'fastq', byte_size: 100,
      exists, sha256: digest, quickcheck_status: 'not_run', header: null, stats_json: null,
    },
    matches: [], candidates: [], checksum_conflict: conflict,
  }
}
function entry(id: string, role = 'input') {
  return {
    id, role, kind: 'sha256', state: 'completed', created_at: '2026-01-01T08:00:00.000Z',
    plugin: null, quickcheck_passed: null, title: privateText, message: privateText, result: { sha256: digest },
  }
}
function page(items: unknown[] = [], number = 1, total = items.length) {
  return { items, page: number, total, page_size: 6 }
}
function deferred() {
  let done!: (data: unknown) => void
  const promise = new Promise(resolve => { done = resolve })
  return { promise, done }
}
function options() {
  return {
    attachTo: document.body,
    global: { plugins: [createPinia(), i18n], stubs: { RouterLink: RouterLinkStub, VersionEvidencePanel: true } },
    props: { id: 'file-a' },
  }
}
function history() { return mount(FileJobHistory, options()) }
function drawer() { return mount(FileDrawer, options()) }
function detailsOnly(path: string) {
  if (path.endsWith('/references')) return Promise.resolve([])
  if (path.includes('/jobs?')) return Promise.resolve(page())
  return Promise.resolve(detail(path.split('/').pop()!))
}
enableAutoUnmount(afterEach)
beforeEach(() => {
  vi.resetAllMocks()
  i18n.global.locale.value = 'en'
  api.get.mockImplementation(detailsOnly)
})
afterEach(() => {
  vi.useRealTimers()
  document.body.replaceChildren()
  i18n.global.locale.value = original
})

it('starts only on demand, links by job ID and keeps results separate from completion status', async () => {
  const w = drawer()
  await flushPromises()
  expect(api.get).toHaveBeenCalledTimes(2)
  expect(document.activeElement).toBe(w.get('.dh').element)
  api.get.mockResolvedValueOnce(page([
    { ...entry('task-1'), kind: 'quickcheck', quickcheck_passed: false },
    { ...entry('task-2', 'second'), kind: 'tool_run', plugin: 'fastp' },
    { ...entry('task-3', 'rejected'), kind: 'vcf_liftover' },
    { ...entry('task-4', 'output'), kind: 'tool_run', plugin: privateText },
    { ...entry('task-5'), kind: 'quickcheck' },
  ]))
  await w.get(historyTab).trigger('click')
  await flushPromises()
  expect(api.get).toHaveBeenLastCalledWith('/api/v1/files/file-a/jobs?role=all&page=1', expect.any(AbortSignal))
  const links = w.findAllComponents(RouterLinkStub)
  expect(links).toHaveLength(5)
  expect(links[1].props('to')).toEqual({ path: '/jobs', query: { id: 'task-2' } })
  expect(links[0].text()).toContain('Structure check failed')
  expect(links[1].text()).toContain('Second input')
  expect(links[1].text()).toContain('fastp')
  expect(links[2].text()).toContain('Rejected records')
  expect(links[4].text()).toContain('Check result unknown')
  const html = w.get(test('file-history')).html()
  expect(html).not.toContain(privateText)
  expect(html).not.toContain(digest)
  i18n.global.locale.value = 'zh-CN'
  await flushPromises()
  expect(links[2].text()).toContain('拒绝记录文件')
  expect(links[0].text()).toContain('结构快检未通过')
  expect(api.get).toHaveBeenCalledTimes(3)
  expect(api.post).not.toHaveBeenCalled()
})

it('paginates, returns focus to the heading and resets when filtering', async () => {
  api.get.mockResolvedValueOnce(page(Array.from({length:6}, (_,i) => entry('j'+i)), 1, 7))
  const w = history()
  await flushPromises()
  expect(w.get(test('file-history-prev')).attributes('disabled')).toBeDefined()
  api.get.mockResolvedValueOnce(page([entry('older')],2,7))
  await w.get(test('file-history-next')).trigger('click')
  await flushPromises()
  expect(w.findAll(historyLink)).toHaveLength(1)
  expect(w.text()).toContain('#older')
  expect(document.activeElement).toBe(w.get('h3').element)
  await w.get(test('file-history-output')).trigger('click')
  await flushPromises()
  expect(api.get).toHaveBeenLastCalledWith('/api/v1/files/file-a/jobs?role=output&page=1',expect.any(AbortSignal))
  expect(w.get(test('file-history-empty')).text()).toContain('No linked')
  expect(w.find(historyLink).exists()).toBe(false)
})

it('ignores stale pages and aborts history in flight when the drawer changes or closes', async () => {
  const late = deferred()
  api.get.mockReturnValueOnce(late.promise)
  const w = history()
  const signal = api.get.mock.calls[0][1] as AbortSignal
  api.get.mockResolvedValueOnce(page([entry('other')]))
  await w.setProps({ id: 'file-b' })
  late.done(page([entry('stale')]))
  await flushPromises()
  expect(signal.aborted).toBe(true)
  expect(w.text()).toContain('#other')
  expect(w.text()).not.toContain('stale')
  const pending = deferred()
  api.get.mockReturnValueOnce(pending.promise)
  await w.get(test('file-history-input')).trigger('click')
  expect(w.find(historyLink).exists()).toBe(false)
  w.unmount()
  expect(api.get.mock.calls[2][1].aborted).toBe(true)
  pending.done(page([entry('gone')]))
  await flushPromises()
})

it('shows a refresh hint for changes to this registration, without fetching on every progress update', async () => {
  api.get.mockResolvedValueOnce(page([entry('j')]))
  const w = history()
  await flushPromises()
  const live = useLive()
  live.updateJob({ id: 'other', input_file_id: 'file-b', state: 'running' } as Job)
  await flushPromises()
  expect(w.text()).not.toContain('Jobs have changed')
  live.updateJob({ id: 'j', input_file_id: 'file-a', state: 'running' } as Job)
  await flushPromises()
  expect(w.text()).toContain('Jobs have changed')
  expect(api.get).toHaveBeenCalledTimes(1)
  await w.get(test('file-history-refresh')).trigger('click')
  await flushPromises()
  live.updateJob({ ...live.jobs.j, progress_value: 0.5 })
  await flushPromises()
  expect(w.text()).not.toContain('Jobs have changed')
  live.connected = false
  await flushPromises()
  expect(w.text()).toContain('Connection lost')
  live.connected = true
  live.reconnectTick++
  await flushPromises()
  expect(w.text()).toContain('Jobs have changed')
  expect(api.get).toHaveBeenCalledTimes(2)
})

it.each([
  page([entry('../bad')]), page([entry('j','bogus')]), page([entry('j'),entry('j')]),
  page([entry('constructor')]), page([{ ...entry('j'), created_at: '2026-05-01 (private)' }]),
  page([entry('j')],1,5), page([{...entry('j'), state: privateText}]), page([entry('j')],2,7),
])('rejects unsafe, incomplete or stale history data', async (bad) => {
  api.get.mockResolvedValueOnce(bad)
  const w = history()
  await flushPromises()
  expect(w.find(error).exists()).toBe(true)
  expect(w.find(historyLink).exists()).toBe(false)
  expect(w.html()).not.toContain(privateText)
})

it('times out cleanly, hides private API errors and retries', async () => {
  vi.useFakeTimers()
  const pending = deferred()
  api.get.mockReturnValueOnce(pending.promise)
  const w = history()
  await vi.advanceTimersByTimeAsync(15_001)
  expect(w.find(error).exists()).toBe(true)
  expect(api.get.mock.calls[0][1].aborted).toBe(true)
  pending.done(page([entry('late')]))
  api.get.mockRejectedValueOnce(new Error(privateText))
  await w.get(test('file-history-refresh')).trigger('click')
  await flushPromises()
  expect(w.find(error).exists()).toBe(true)
  expect(w.html()).not.toContain(privateText)
  await w.get(test('file-history-refresh')).trigger('click')
  await flushPromises()
  expect(w.find(test('file-history-empty')).exists()).toBe(true)
})

it('returns to the top only for explicit selections and clears old actions on a lost registration', async () => {
  const w = drawer()
  await flushPromises()
  const close = w.get<HTMLButtonElement>(test('file-drawer-close'))
  close.element.focus()
  w.element.scrollTop = 42
  useLive().filesTick++
  await flushPromises()
  expect(document.activeElement).toBe(close.element)
  expect(w.element.scrollTop).toBe(42)
  await w.get(historyTab).trigger('click')
  await w.setProps({ id:'file-b' })
  await flushPromises()
  expect(w.find(test('file-history')).exists()).toBe(false)
  expect(document.activeElement).toBe(w.get('.dh').element)
  expect(w.element.scrollTop).toBe(0)
  api.get.mockRejectedValueOnce(new Error(privateText))
  useLive().filesTick++
  await flushPromises()
  expect(w.find('.fname').exists()).toBe(false)
  expect(w.find('.danger').exists()).toBe(false)
  expect(w.find(test('file-drawer-error')).exists()).toBe(true)
  expect(w.html()).not.toContain(privateText)
  await w.get(test('file-drawer-retry')).trigger('click')
  await flushPromises()
  expect(w.get('.fname').text()).toContain('sample-file-b')
  await close.trigger('click')
  expect(w.emitted('close')).toHaveLength(1)
})

it('does not leave a broken registration in a permanent loading state', async () => {
  vi.useFakeTimers()
  const pending = deferred()
  api.get.mockReturnValueOnce(pending.promise)
  const w = drawer()
  await vi.advanceTimersByTimeAsync(20_001)
  expect(w.find(test('file-drawer-error')).exists()).toBe(true)
  expect(w.find(test('file-drawer-close')).exists()).toBe(true)
  expect(api.get.mock.calls[0][1].aborted).toBe(true)
  pending.done(detail('file-a'))
  await flushPromises()
  expect(w.find('.fname').exists()).toBe(false)
  api.get.mockResolvedValueOnce(detail('wrong-id'))
  await w.get(test('file-drawer-retry')).trigger('click')
  await flushPromises()
  expect(w.find('.fname').exists()).toBe(false)
  expect(w.find(test('file-drawer-error')).exists()).toBe(true)
})

it('ignores a late action after selecting another file and returning, without unlocking a new action', async () => {
  const first = deferred()
  const second = deferred()
  api.post.mockReturnValueOnce(first.promise).mockReturnValueOnce(second.promise)
  const w = drawer()
  await flushPromises()
  const sha = () => w.get(test('file-drawer-sha'))
  await w.get('.tabs button:nth-child(4)').trigger('click')
  await sha().trigger('click')
  await w.setProps({ id: 'file-b' })
  await flushPromises()
  await w.setProps({ id: 'file-a' })
  await flushPromises()
  await w.get('.tabs button:nth-child(4)').trigger('click')
  await sha().trigger('click')
  expect(api.post).toHaveBeenCalledTimes(2)
  first.done({ title: privateText })
  await flushPromises()
  expect(useApp().toasts).toHaveLength(0)
  expect(sha().attributes('disabled')).toBeDefined()
  second.done({ title: privateText })
  await flushPromises()
  expect(sha().attributes('disabled')).toBeUndefined()
  expect(useApp().toasts).toHaveLength(1)
  expect(useApp().toasts[0].text).not.toContain(privateText)
})

it.each([false, true])('keeps unavailable or conflicting registration evidence historical (exists=%s)', async (exists) => {
  const saved = detail('file-a', exists, exists)
  saved.file.quickcheck_status = 'passed'
  api.get.mockResolvedValueOnce(saved)
  const w = drawer()
  await flushPromises()
  expect(w.get('.primary').attributes('disabled')).toBeDefined()
  expect(w.get('.danger').attributes('disabled')).toBeUndefined()
  await w.get('.tabs button:nth-child(4)').trigger('click')
  expect(w.get(test('file-drawer-old-digest')).text()).toContain('Historical checksum')
  expect(w.text()).toContain('Current status unknown')
  expect(w.html()).not.toContain(digest)
  const sha = w.get(test('file-drawer-sha'))
  if (exists) {
    expect(sha.attributes('disabled')).toBeUndefined()
    api.post.mockResolvedValueOnce({title:'File checksum'})
    await sha.trigger('click')
    expect(api.post).toHaveBeenCalledExactlyOnceWith('/api/v1/jobs', {kind:'sha256', file_id:'file-a', client_request_id:'request'})
    useLive().filesTick++
    await flushPromises()
    expect(w.text()).toContain(digest)
  } else {
    expect(sha.attributes('disabled')).toBeDefined()
    await sha.trigger('click')
    expect(api.post).not.toHaveBeenCalled()
  }
  await w.get(historyTab).trigger('click')
  await flushPromises()
  expect(w.find(test('file-history-empty')).exists()).toBe(true)
})
