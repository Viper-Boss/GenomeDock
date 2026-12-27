// SPDX-License-Identifier: AGPL-3.0-only
import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { i18n } from '../i18n'
import type { Job } from '../api/types'
import CheckExtracted from './CheckExtracted.vue'
import PathPicker from './PathPicker.vue'

const mock = vi.hoisted(() => ({ post: vi.fn(), id: vi.fn(), push: vi.fn() }))
vi.mock('../api/client', () => ({ api: mock, requestId: mock.id }))
vi.mock('vue-router', () => ({ useRouter: () => ({ push: mock.push }) }))
const locale = i18n.global.locale.value
enableAutoUnmount(afterEach)
beforeEach(() => {
  vi.resetAllMocks()
  mock.post.mockResolvedValue({ id: 'verification', kind: 'pack_verify' })
  mock.id.mockReturnValueOnce('first').mockReturnValue('next')
  i18n.global.locale.value = 'zh-CN'
})
afterEach(() => {
  i18n.global.locale.value = locale
})
const hash = 'a'.repeat(64),
  inventory = 'b'.repeat(64)
const path = '/synthetic-private/data'
const r1 = { entry: 'R1.fastq.gz', bytes: 1024, sha256: hash }
const r2 = { entry: 'R2.fastq', bytes: 512, sha256: inventory }
const reads = {
  kind: 'reads_zip',
  id: 'archive-1',
  state: 'completed',
  title: 'private-summary',
  output_path: '/private/hidden',
  result: { paired: true, input_bytes: 1536, sha256: hash, files: [r1, r2] },
} as Job
const instrument = {
  ...reads,
  kind: 'instrument_zip',
  result: { inventory_sha256: inventory, input_bytes: 0, file_count: 2, sha256: hash },
} as Job
const toggle = '#extract-toggle',
  picker = '#extract-pick',
  start = '#extract-start'
const render = (job = reads) =>
  mount(CheckExtracted, {
    attachTo: document.body,
    props: { job },
    global: { plugins: [i18n], stubs: { PathPicker: true } },
  })
type Panel = ReturnType<typeof render>
async function choose(w: Panel, paths = [path]) {
  await w.get(picker).trigger('click')
  const p = w.getComponent(PathPicker)
  expect(p.props('mode')).toBe('dir')
  p.vm.$emit('pick', paths)
  p.vm.$emit('close')
  await flushPromises()
}
const startDisabled = (w: Panel) => w.get(start).attributes('disabled') !== undefined

it('never offers checks for other job kinds or stale, incomplete and untrusted records', () => {
  for (const job of [
    { ...reads, state: 'failed' },
    { ...reads, kind: 'reads_cram' },
    { ...reads, kind: 'pack_verify' },
    { ...reads, id: '../wrong' },
    { ...reads, result: null },
    { ...reads, result: { ...reads.result, paired: false } },
    { ...reads, result: { ...reads.result, files: [r1, { ...r2, entry: '../../private' }] } },
    { ...reads, result: { ...reads.result, input_bytes: 42 } },
    { ...instrument, result: { ...instrument.result, inventory_sha256: undefined } },
    { ...instrument, result: { ...instrument.result, inventory_sha256: '!'.repeat(64) } },
  ] as Job[])
    expect(render(job).find(toggle).exists()).toBe(false)
  expect(mock.post).not.toHaveBeenCalled()
})

it('shows only fixed FASTQ entries, waits for explicit submission and never sends the original path or hashes', async () => {
  const w = render()
  expect(w.find('details').exists()).toBe(false)
  expect(w.find(start).exists()).toBe(false)
  await w.get(toggle).trigger('click')
  expect(w.text()).toContain('R1.fastq.gz + R2.fastq')
  expect(w.text()).toContain('保留内层 .gz')
  expect(w.text()).toContain('1.5 KiB')
  expect(w.text()).toContain('ZIP64')
  expect(startDisabled(w)).toBe(true)
  await choose(w)
  expect(mock.post).not.toHaveBeenCalled()
  expect(w.html()).not.toContain('private')
  expect(w.html()).not.toContain(hash)
  expect(w.html()).not.toContain(inventory)
  expect(w.find('[data-test=extract-selected]').exists()).toBe(true)
  await w.get(start).trigger('click')
  await flushPromises()
  expect(mock.post).toHaveBeenCalledExactlyOnceWith('/api/v1/jobs', {
    kind: 'pack_verify',
    recovered: { source_job_id: 'archive-1', directory: path },
    client_request_id: 'first',
  })
  expect(mock.push).toHaveBeenCalledExactlyOnceWith('/jobs?id=verification')
  expect(w.get(toggle).attributes('aria-expanded')).toBe('false')
})

it('shows the single-end label for plain FASTQ, supports Windows paths and clears on Escape', async () => {
  i18n.global.locale.value = 'en'
  const w = render({
    ...reads,
    result: { ...reads.result, files: [{ ...r1, entry: 'R1.fastq' }], paired: false, input_bytes: 1024 },
  })
  await w.get(toggle).trigger('click')
  expect(w.text()).toContain('R1.fastq')
  expect(w.text()).not.toContain('R2')
  expect(w.text()).not.toContain('.gz')
  await choose(w, ['D:\\private\\test'])
  expect(document.activeElement).toBe(w.get(picker).element)
  expect(startDisabled(w)).toBe(false)
  await w.get(picker).trigger('keydown', { key: 'Escape' })
  expect(document.activeElement).toBe(w.get(toggle).element)
  await w.get(toggle).trigger('click')
  expect(startDisabled(w)).toBe(true)
})

it('guides instrument users to data/, supports empty files and resets on changed inventory only', async () => {
  const w = render(instrument)
  await w.get(toggle).trigger('click')
  expect(w.text()).toContain('data/')
  expect(w.text()).toContain('其他项不核对')
  expect(w.text()).not.toContain('R1.fastq')
  await choose(w)
  await w.setProps({ job: { ...instrument, result: { ...instrument.result } } })
  expect(startDisabled(w)).toBe(false)
  await w.setProps({ job: { ...instrument, result: { ...instrument.result, inventory_sha256: hash } } })
  expect(w.get(toggle).attributes('aria-expanded')).toBe('false')
  await w.get(toggle).trigger('click')
  expect(startDisabled(w)).toBe(true)
})

it('drops previous paths on picker cancellation and rejects non-absolute, traversal, control and root paths', async () => {
  const w = render()
  await w.get(toggle).trigger('click')
  for (const selection of [
    [],
    ['/one', '/two'],
    ['/'],
    ['C:\\'],
    ['relative'],
    ['../test'],
    ['//host/folder'],
    ['/test/../up'],
    ['/test/\n'],
  ]) {
    await choose(w)
    expect(startDisabled(w)).toBe(false)
    await choose(w, selection)
    expect(startDisabled(w)).toBe(true)
  }
  expect(mock.post).not.toHaveBeenCalled()
})

it.each([403, 404, 409, 422])('clears rejected folders and redacts server errors (%i)', async (status) => {
  const w = render(instrument)
  await w.get(toggle).trigger('click')
  await choose(w)
  mock.post.mockRejectedValueOnce({ status, body: { detail: path } })
  await w.get(start).trigger('click')
  await flushPromises()
  expect(w.get('#extract-error').text()).toBeTruthy()
  expect(w.html()).not.toContain('private')
  expect(startDisabled(w)).toBe(true)
  expect(mock.push).not.toHaveBeenCalled()
})

it.each([
  ['SAME_FILE', '新解包'],
  ['INVALID_INPUT', '复查备份'],
])('provides a safe recovery path for %s', async (code, message) => {
  const w = render()
  await w.get(toggle).trigger('click')
  await choose(w)
  mock.post.mockRejectedValueOnce({ status: 422, body: { code, detail: path } })
  await w.get(start).trigger('click')
  await flushPromises()
  expect(w.get('#extract-error').text()).toContain(message)
  expect(w.text()).not.toContain(path)
  expect(startDisabled(w)).toBe(true)
})

it('retries ambiguous failures with the same request ID only for the same selection', async () => {
  const w = render()
  await w.get(toggle).trigger('click')
  await choose(w)
  mock.post
    .mockRejectedValueOnce({ status: 0 })
    .mockResolvedValueOnce({ kind: 'pack_verify', id: 'bad?wrong' })
  for (let i = 0; i < 3; i++) {
    if (i === 2) await choose(w, ['/changed'])
    await w.get(start).trigger('click')
    await flushPromises()
  }
  expect(mock.post.mock.calls.map((call) => call[1].client_request_id)).toEqual(['first', 'first', 'next'])
  expect(mock.push).toHaveBeenCalledTimes(1)
})

it.each(['switch', 'unmount'])(
  'prevents repeated submissions and ignores late navigation after %s',
  async (action) => {
    const w = render()
    await w.get(toggle).trigger('click')
    await choose(w)
    let finish!: (value: unknown) => void
    mock.post.mockReturnValueOnce(
      new Promise((resolve) => {
        finish = resolve
      }),
    )
    await w.get(start).trigger('click')
    await w.get(start).trigger('click')
    expect(mock.post).toHaveBeenCalledTimes(1)
    if (action === 'switch') await w.setProps({ job: { ...reads, id: 'another' } })
    else w.unmount()
    finish({ id: 'old', kind: 'pack_verify' })
    await flushPromises()
    expect(mock.push).not.toHaveBeenCalled()
  },
)
