// SPDX-License-Identifier: AGPL-3.0-only
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { flushPromises, mount } from '@vue/test-utils'
import { createPinia } from 'pinia'
import { i18n } from '../../i18n'
import { useApp } from '../../stores/app'
import { useLive } from '../../stores/live'
import type { FileRecord } from '../../api/types'
import { registrationMatches } from '../personal/deliveryRecheck'
import LibraryCheck from './LibraryCheck.vue'
import { validate, type LibraryItem } from './libraryCheck'

const { post, request } = vi.hoisted(() => ({ post: vi.fn(), request: vi.fn() }))
vi.mock('../../api/client', () => ({ api: { post }, request, errorText: String }))
const item = (n: number, changes: Partial<LibraryItem> = {}): LibraryItem => ({
  id: 'file' + n, name: 'sample.fa', format: 'fasta', bytes: 10,
  has_digest: false, extension_mismatch: false, quickcheck_failed: false,
  checksum_conflict: false, same_group: null, size_group: null, access: 'available', ...changes,
})
const snapshot = (items: LibraryItem[]) => ({ items, checked_at: '2026-12-28T12:00:00Z' })
const pair = [1, 2].map(n => item(n, { has_digest: true, same_group: 1, size_group: 1 }))
const sample = snapshot([...pair, item(3, { size_group: 1 }), item(4, { access: 'changed' }),
  ...Array.from({ length: 6 }, (_, i) => item(i + 5, { bytes: i, checksum_conflict: i === 0 }))])
const sel = (s: string) => '[data-test="library-' + s + '"]'
const language = i18n.global.locale.value
beforeEach(() => {
  vi.resetAllMocks()
  vi.useFakeTimers()
  i18n.global.locale.value = 'en'
  post.mockResolvedValue(sample)
})
afterEach(() => { vi.useRealTimers(); i18n.global.locale.value = language })
function render() {
  const pinia = createPinia()
  const app = useApp(pinia)
  app.auth = { mode: 'server', setup_required: false, authenticated: true }
  const live = useLive(pinia)
  const w = mount(LibraryCheck, { props: { picked: [] }, global: { plugins: [pinia, i18n] } })
  const click = async (s: string) => { await w.get(sel(s)).trigger('click'); await flushPromises() }
  return { app, live, w, click }
}

it('checks only on request and keeps filtering, duplicate names and paging local', async () => {
  const { w, click } = render()
  expect(post).not.toHaveBeenCalled()
  await click('start')
  expect(post).toHaveBeenCalledWith('/api/v1/library/check', {}, expect.any(AbortSignal))
  expect(w.get(sel('entry')).text()).toContain('Size or time changed')
  expect(w.find(sel('pick')).exists()).toBe(false)
  for (const [category, count] of Object.entries({ same: 2, possible: 3, unhashed: 7, warning: 1, all: 8 })) {
    await click('filter-' + category)
    expect(w.findAll(sel('entry'))).toHaveLength(count)
  }
  expect(w.get(sel('entry')).text()).toContain('Same name 1/10')
  await w.get('.pagination button:last-child').trigger('click')
  expect(w.findAll(sel('entry'))).toHaveLength(2)
  await click('filter-same')
  await click('inspect')
  expect(w.emitted('inspect')?.[0][0]).toBe('file1')
  expect(post).toHaveBeenCalledTimes(1)
  expect(request).not.toHaveBeenCalled()
  w.unmount()
})

it.each(['disconnect', 'tick', 'expire', 'logout'])('removes stale results on %s', async cause => {
  const { w, click, app, live } = render()
  await click('start')
  expect(w.text()).toContain('sample.fa')
  if (cause === 'disconnect') live.connected = false
  if (cause === 'tick') live.filesTick++
  if (cause === 'expire') await vi.advanceTimersByTimeAsync(300000)
  if (cause === 'logout') app.auth = null
  await flushPromises()
  expect(w.text()).not.toContain('sample.fa')
  expect(w.find(sel(cause === 'logout' ? 'start' : 'stale')).exists()).toBe(true)
  w.unmount()
})

it.each(['cancel', 'timeout', 'change'])('discards late responses after %s', async cause => {
  let finish!: (r: unknown) => void
  post.mockReturnValueOnce(new Promise(resolve => { finish = resolve }))
  const { w, click, live } = render()
  await click('start')
  if (cause === 'cancel') await click('cancel')
  if (cause === 'timeout') await vi.advanceTimersByTimeAsync(90000)
  if (cause === 'change') live.filesTick++
  expect(post.mock.calls[0][2].aborted).toBe(true)
  finish(sample)
  await flushPromises()
  expect(w.text()).not.toContain('sample.fa')
  await click(cause === 'cancel' ? 'start' : 'recheck')
  expect(w.text()).toContain('sample.fa')
  w.unmount()
})

it.each([['RATE_LIMITED', 'in progress'], ['CONFLICT', 'expired'], ['INVALID_INPUT', '10,000'],
  ['INTERNAL', 'incomplete']])('reports %s without raw error content', async (code, text) => {
  post.mockRejectedValueOnce({ body: { code, detail: 'sensitive' } })
  const { w, click } = render()
  await click('start')
  expect(w.text()).toContain(text)
  expect(w.text()).not.toContain('sensitive')
  w.unmount()
})

it('rejects malformed records and impossible checksum groups', () => {
  for (const bad of [[item(1), item(1)], [item(1, { id: '../secret' })], [item(1, { bytes: -1 })],
    [item(1, { has_digest: true, checksum_conflict: true })], [item(1, { access: 'missing', has_digest: true })],
    [pair[0]], pair, [item(1, { size_group: 1 })], [pair[0], { ...pair[1], bytes: 9 }, item(3, { size_group: 1 })]]) {
    expect(validate(snapshot(bad))).toBe(false)
  }
  expect(validate(sample)).toBe(true)
})

it('invalidates delivery evidence even when a disputed digest still matches the stored record', async () => {
  const file = { id: 'file1', exists: true, byte_size: 10, sha256: 'a'.repeat(64) } as FileRecord
  for (const conflict of [true, false]) {
    request.mockResolvedValueOnce({ file, checksum_conflict: conflict })
    expect(await registrationMatches(file, { sha256: file.sha256! }, new AbortController().signal)).toBe(!conflict)
  }
})
