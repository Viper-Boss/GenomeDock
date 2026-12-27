// SPDX-License-Identifier: AGPL-3.0-only
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { defineComponent, ref } from 'vue'
import { i18n } from '../i18n'
import ArchiveSpace from './ArchiveSpace.vue'
import { readSpace, type ArchiveSpaceItem } from './archiveSpace'

const post = vi.hoisted(() => vi.fn())
vi.mock('../api/client', () => ({ api: { post } }))
const original = i18n.global.locale.value
enableAutoUnmount(afterEach)
beforeEach(() => {
  post.mockReset()
  i18n.global.locale.value = 'zh-CN'
})
afterEach(() => {
  i18n.global.locale.value = original
  vi.useRealTimers()
})

const zip: ArchiveSpaceItem = { kind: 'reads_zip', file_id: 'f1' }
const check = '#archive-space-check'
const result = '#archive-space-result'
const group = { rows: [0], grouped: true, available_bytes: 140, needed_bytes: 120, shortfall_bytes: 0 }
const response = { low_water_bytes: 20, groups: [group] }
const global = { plugins: [i18n] }
const render = (items: ArchiveSpaceItem[] = [zip], labels?: number[]) =>
  mount(ArchiveSpace, { props: { items, labels }, global })

it('stays hidden when empty and never sends automatic requests, even when enabled', async () => {
  const w = render([])
  expect(w.find(check).exists()).toBe(false)
  await w.setProps({ items: [zip], disabled: true })
  expect(w.get(check).attributes('disabled')).toBeDefined()
  await w.setProps({ disabled: false })
  expect(w.find(result).exists()).toBe(false)
  expect(post).not.toHaveBeenCalled()
})

it('whitelists read metadata, remaps group numbers and keeps estimates separate for each volume', async () => {
  post.mockResolvedValueOnce({
    ...response,
    groups: [
      { ...group, rows: [0, 2] },
      { ...group, rows: [1], available_bytes: 1, shortfall_bytes: 139 },
    ],
  })
  const extra = {
    ...zip,
    estimated_output_bytes: 111,
    name: 'secret',
    path: '/private',
    output_name: 'secret',
  }
  const pair: ArchiveSpaceItem = {
    kind: 'reads_zip',
    file_id: 'f2',
    second_file_id: 'f3',
    reference_id: 'ref1',
    output_dir: '/output',
  }
  const w = render([extra, pair, { ...zip, file_id: 'f4' }], [1, 7, 3])
  await w.get(check).trigger('click')
  await flushPromises()
  const single = { ...zip, second_file_id: null, reference_id: null, output_dir: null }
  expect(post).toHaveBeenCalledExactlyOnceWith(
    '/api/v1/archive/space',
    { items: [single, pair, { ...single, file_id: 'f4' }] },
    expect.any(AbortSignal),
  )
  const groups = w.findAll('.volume')
  expect(groups).toHaveLength(2)
  expect(groups[0].text()).toContain('第 1、3 组')
  expect(groups[0].text()).toContain('预计无缺口')
  expect(groups[1].text()).toContain('第 7 组')
  expect(groups[1].text()).toContain('仍缺 139 B')
  expect(groups[1].text()).toContain('需保留20 B')
  expect(w.text()).toContain('未预留')
  expect(w.html()).not.toMatch(/private|secret|output|ref1/)
  await w.setProps({ labels: [1, 7, 5] })
  expect(w.find(result).exists()).toBe(false)
})

it('accepts a single CRAM and distinguishes a standalone destination from a remaining draft', async () => {
  const cram: ArchiveSpaceItem = {
    kind: 'reads_cram',
    file_id: 'f2',
    second_file_id: 'f3',
    reference_id: 'ref1',
    output_dir: '/out',
  }
  post.mockResolvedValue(response)
  const w = render([cram])
  await w.get(check).trigger('click')
  await flushPromises()
  expect(post).toHaveBeenCalledExactlyOnceWith(
    '/api/v1/archive/space',
    { items: [cram] },
    expect.any(AbortSignal),
  )
  expect(w.get('.head strong').text()).toBe('输出目录')
  await w.setProps({ items: [zip] })
  i18n.global.locale.value = 'en'
  await w.get(check).trigger('click')
  await flushPromises()
  expect(w.get('.head strong').text()).toBe('Output folder')
  await w.setProps({ labels: [1] })
  expect(w.find(result).exists()).toBe(false)
  await w.get(check).trigger('click')
  await flushPromises()
  expect(w.get('.head strong').text()).toBe('Group 1')
  await w.setProps({ labels: [7] })
  await w.get(check).trigger('click')
  await flushPromises()
  expect(w.get('.head strong').text()).toBe('Group 7')
})

it('only submits reads_zip batches within the service limits', async () => {
  const cram: ArchiveSpaceItem = { kind: 'reads_cram', file_id: 'f2', reference_id: 'ref1' }
  const instrument: ArchiveSpaceItem = {
    kind: 'instrument_zip',
    output_dir: '/out',
    estimated_output_bytes: 120,
  }
  const w = render()
  const batch = Array.from({ length: 12 }, (_, i) => ({ ...zip, file_id: 'zip' + i }))
  for (const items of [
    [zip, cram],
    [instrument, zip],
    [instrument, instrument],
    [cram, cram],
    [...batch, zip],
    [{ ...zip, output_dir: '/\0' }],
    [{ ...zip, output_dir: '/' + '汉'.repeat(1366) }],
  ]) {
    await w.setProps({ items })
    await w.get(check).trigger('click')
    expect(w.get(result).text()).toContain('请核对')
  }
  expect(post).not.toHaveBeenCalled()
  post.mockResolvedValueOnce({ ...response, groups: [{ ...group, rows: batch.map((_, i) => i) }] })
  await w.setProps({ items: batch })
  await w.get(check).trigger('click')
  await flushPromises()
  expect(post).toHaveBeenCalledTimes(1)
  expect(w.get('.head strong').text()).toBe('第 1、2、3、4、5、6、7、8、9、10、11、12 组')
})

it('only sends the instrument output directory and estimate, invalidating the result on a new preview', async () => {
  const instrument = {
    ...zip,
    kind: 'instrument_zip' as const,
    source: '/private',
    output_dir: '/out',
    estimated_output_bytes: 120,
  }
  const w = render([instrument])
  await w.setProps({ previewKey: 'private-fingerprint' })
  post.mockResolvedValue(response)
  await w.get(check).trigger('click')
  await flushPromises()
  expect(post).toHaveBeenCalledExactlyOnceWith(
    '/api/v1/archive/space',
    { items: [{ kind: 'instrument_zip', output_dir: '/out', estimated_output_bytes: 120 }] },
    expect.any(AbortSignal),
  )
  expect(w.get(result).text()).toContain('预计无缺口')
  expect(w.get('.head strong').text()).toBe('输出目录')
  expect(w.html()).not.toMatch(/private|\/out/)
  await w.setProps({ items: [{ ...instrument }] })
  expect(w.find(result).exists()).toBe(true)
  await w.setProps({ previewKey: 'updated' })
  expect(w.find(result).exists()).toBe(false)
  expect(post).toHaveBeenCalledTimes(1)
})

it('treats unknown capacity as unknown and never claims sufficient space if volume grouping is uncertain', async () => {
  i18n.global.locale.value = 'en'
  post.mockResolvedValueOnce({
    ...response,
    groups: [
      group,
      { ...group, rows: [1], grouped: false },
      { ...group, rows: [2], available_bytes: null, shortfall_bytes: null },
    ],
  })
  const w = render([zip, { ...zip, file_id: 'f2' }, { ...zip, file_id: 'f3' }])
  await w.get(check).trigger('click')
  await flushPromises()
  expect(w.text()).toContain('Volume unknown')
  expect(w.text()).toContain('Available nowUnknown')
  expect(w.text()).toContain('Unconfirmed')
  expect(w.text()).not.toContain('No estimated shortfall')
  expect(w.text()).toContain('Space is not reserved')
})

it('rejects incomplete, contradictory, out of range and duplicated volume rows', () => {
  for (const invalid of [
    { available_bytes: null },
    { shortfall_bytes: null },
    { available_bytes: -1 },
    { needed_bytes: 0 },
    { needed_bytes: 1.5 },
    { needed_bytes: Number.MAX_SAFE_INTEGER },
    { shortfall_bytes: 1 },
    { rows: [1] },
    { rows: [] },
    { rows: [0, 0] },
    { rows: [-1] },
    { rows: ['0'] },
    { grouped: 'true' },
    { available_bytes: undefined },
    { shortfall_bytes: undefined },
  ]) {
    expect(readSpace({ ...response, groups: [{ ...group, ...invalid } as typeof group] }, [1])).toBeNull()
  }
  expect(readSpace(response, [1, 2])).toBeNull()
  expect(readSpace({ ...response, groups: [group, group] }, [1, 2])).toBeNull()
  expect(readSpace({ ...response, groups: [{ ...group, grouped: false, rows: [0, 1] }] }, [1, 2])).toBeNull()
  expect(readSpace({ ...response, low_water_bytes: -1 }, [1])).toBeNull()
})

it('does not transmit invalid items or render untrusted error messages', async () => {
  const w = render([{ ...zip, file_id: '/private/input.fq' }])
  await w.get(check).trigger('click')
  await w.setProps({
    items: [{ kind: 'instrument_zip', output_dir: '/private', estimated_output_bytes: -1 }],
  })
  await w.get(check).trigger('click')
  await w.setProps({ items: [{ ...zip, kind: 'reads_cram' }] })
  await w.get(check).trigger('click')
  await w.setProps({ items: [zip], labels: [0] })
  await w.get(check).trigger('click')
  expect(post).not.toHaveBeenCalled()
  await w.setProps({ labels: [1] })
  post
    .mockRejectedValueOnce(new Error('/private/denied'))
    .mockResolvedValueOnce({ groups: [{ rows: ['/private'] }] })
  for (let i = 0; i < 2; i++) {
    await w.get(check).trigger('click')
    await flushPromises()
    expect(w.get(result).text()).toContain('暂时无法确认')
    expect(w.html()).not.toContain('private')
  }
})

it('ignores late requests across edits, cancellation, disabled state, timeout and unmount', async () => {
  vi.useFakeTimers()
  let finish!: (value: typeof response) => void
  post.mockImplementation(
    () =>
      new Promise((resolve) => {
        finish = resolve
      }),
  )
  const w = render()
  async function run() {
    await w.get(check).trigger('click')
    return post.mock.lastCall?.[2] as AbortSignal
  }
  const stale = await run()
  const release = finish
  await w.setProps({ items: [{ ...zip, output_dir: '/new' }] })
  expect(stale.aborted).toBe(true)
  const cancelled = await run()
  release(response)
  await flushPromises()
  expect(w.get(check).text()).toContain('取消检查')
  await w.get(check).trigger('click')
  expect(cancelled.aborted).toBe(true)
  expect(w.find(result).exists()).toBe(false)
  const disabled = await run()
  await w.setProps({ disabled: true })
  expect(disabled.aborted).toBe(true)
  await w.setProps({ disabled: false })
  const timeout = await run()
  await vi.advanceTimersByTimeAsync(15000)
  expect(timeout.aborted).toBe(true)
  finish(response)
  await flushPromises()
  expect(w.get(result).text()).toContain('超时')
  const removed = await run()
  w.unmount()
  expect(removed.aborted).toBe(true)
})

it('cancels any check when navigating away from a cached page', async () => {
  post.mockImplementation(() => new Promise(() => {}))
  const show = ref(true)
  const Host = defineComponent({
    components: { ArchiveSpace },
    setup: () => ({ show, zip }),
    template: '<KeepAlive><ArchiveSpace v-if="show" :items="[zip]" /></KeepAlive>',
  })
  const w = mount(Host, { global })
  await w.get(check).trigger('click')
  show.value = false
  await flushPromises()
  expect(post.mock.calls[0][2].aborted).toBe(true)
  show.value = true
  await flushPromises()
  expect(w.find(result).exists()).toBe(false)
  expect(post).toHaveBeenCalledTimes(1)
})
