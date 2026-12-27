// SPDX-License-Identifier: AGPL-3.0-only
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { i18n } from '../i18n'
import type { Job } from '../api/types'
import PortableExtracted from './PortableExtracted.vue'
import PathPicker from './PathPicker.vue'

const mock = vi.hoisted(() => ({ post: vi.fn(), push: vi.fn(), id: vi.fn() }))
vi.mock('../api/client', () => ({ api: mock, requestId: mock.id }))
vi.mock('vue-router', () => ({ useRouter: () => ({ push: mock.push }) }))
const locale = i18n.global.locale.value
const job = {
  id: 'source',
  kind: 'pack_verify',
  state: 'completed',
  params: { portable: true },
  result: { verified: true, portable: true, bytes: 1000, index_bytes: 0 },
} as Job
const result = { id: 'new-job', kind: 'pack_verify' }
const base = { format: 'GenomeDock-extracted-v1', archive_sha256: 'a'.repeat(64), archive_bytes: 1000 }
const reads = {
  ...base,
  kind: 'reads_zip',
  input_bytes: 45,
  files: [{ entry: 'R1.fastq.gz', bytes: 45, sha256: 'b'.repeat(64) }],
}
const instrument = {
  ...base,
  kind: 'instrument_zip',
  input_bytes: 100,
  inventory_sha256: 'c'.repeat(64),
  file_count: 3,
  formats: { pod5: 3 },
  skipped: 1,
}
const dir = 'D:\\private\\已解包\\data'
const prefix = '#portable-extracted-',
  toggle = prefix + 'toggle',
  pick = prefix + 'pick',
  confirm = prefix + 'confirm',
  start = prefix + 'start',
  error = prefix + 'error'
enableAutoUnmount(afterEach)
beforeEach(() => {
  vi.resetAllMocks()
  i18n.global.locale.value = 'zh-CN'
  mock.post.mockResolvedValue(result)
  mock.id.mockReturnValueOnce('key-1').mockReturnValue('key-2')
})
afterEach(() => {
  i18n.global.locale.value = locale
})
function show() {
  return mount(PortableExtracted, {
    attachTo: document.body,
    props: { job },
    global: { plugins: [i18n], stubs: { PathPicker: true } },
  })
}
type Panel = ReturnType<typeof show>
function file(value: unknown = reads) {
  const content = new TextEncoder().encode(typeof value === 'string' ? value : JSON.stringify(value) + '\n')
  return {
    name: 'private.json',
    size: content.byteLength,
    arrayBuffer: vi.fn().mockResolvedValue(content.buffer),
  }
}
async function load(w: Panel, data = file()) {
  const input = w.get(prefix + 'file')
  Object.defineProperty(input.element, 'files', { configurable: true, value: [data] })
  await input.trigger('change')
  await flushPromises()
}
async function choose(w: Panel, paths = [dir]) {
  await w.get(pick).trigger('click')
  const picker = w.getComponent(PathPicker)
  expect(picker.props('multiple')).toBe(false)
  expect(picker.props('mode')).toBe('dir')
  picker.vm.$emit('pick', paths)
  picker.vm.$emit('close')
  await flushPromises()
}
async function ready() {
  const w = show()
  await w.get(toggle).trigger('click')
  await load(w)
  await choose(w)
  await w.get(confirm).setValue(true)
  return w
}
it('only offers the action for a successful transferred ZIP verification', async () => {
  const w = show()
  expect(w.find(toggle).exists()).toBe(true)
  for (const item of [
    { ...job, id: '../bad' },
    { ...job, kind: 'reads_zip' },
    { ...job, state: 'failed' },
    { ...job, result: null },
    { ...job, params: {} },
    { ...job, params: { portable: true, source_job_id: 'other' } },
    { ...job, params: { portable: true, recovered: true } },
    ...[{ portable: false }, { index_bytes: 5 }, { verified: false }, { bytes: -1 }, { recovered: true }].map(
      (change) => ({ ...job, result: { ...job.result, ...change } }),
    ),
  ] as Job[]) {
    await w.setProps({ job: item })
    expect(w.find(toggle).exists()).toBe(false)
  }
  expect(mock.post).not.toHaveBeenCalled()
})
it.each([reads, instrument])(
  'checks local $kind metadata and sends only a confirmed selection',
  async (receipt) => {
    const w = show()
    await w.get(toggle).trigger('click')
    await load(w, file(receipt))
    expect(w.text()).toContain('不会再次核对 ZIP')
    expect(w.text()).toContain('不能证明文件来源')
    expect(w.get(prefix + 'ready').text()).toContain('尚未核对')
    expect(w.get(prefix + 'ready').text()).toContain('预计解包内容')
    expect(w.get(prefix + 'ready').text()).toContain('请额外留出空闲空间')
    if (receipt.kind === 'instrument_zip') {
      expect(w.text()).toContain('data/')
      expect(w.text()).toContain('原归档跳过 1')
      expect(w.text()).toContain('无法据此确认')
    } else {
      expect(w.text()).toContain('R1.fastq.gz')
      expect(w.text()).toContain('保留内层')
    }
    expect(w.get<HTMLInputElement>(confirm).element.disabled).toBe(true)
    await choose(w)
    expect(document.activeElement).toBe(w.get(pick).element)
    expect(w.get<HTMLButtonElement>(start).element.disabled).toBe(true)
    expect(w.html()).not.toContain('private')
    expect(w.html()).not.toContain(base.archive_sha256)
    await w.get(confirm).setValue(true)
    expect(mock.post).not.toHaveBeenCalled()
    await w.get(start).trigger('click')
    await flushPromises()
    expect(mock.post).toHaveBeenCalledExactlyOnceWith(
      '/api/v1/jobs',
      {
        kind: 'pack_verify',
        client_request_id: 'key-1',
        recovered: { source_job_id: 'source', directory: dir, receipt },
      },
      expect.any(AbortSignal),
    )
    expect(mock.push).toHaveBeenCalledExactlyOnceWith('/jobs?id=new-job')
    expect(w.get(toggle).attributes('aria-expanded')).toBe('false')
  },
)
it('rejects oversized, malformed, mismatched, manifest and stale records before server access', async () => {
  i18n.global.locale.value = 'en'
  const w = await ready()
  const huge = file('x'.repeat(4097))
  for (const item of [
    huge,
    file({ layout: 'single', schema: 1, files: reads.files }),
    file({ ...reads, path: '/private' }),
    file('\uFEFF' + JSON.stringify(reads) + '\n'),
    { ...file(), size: 1 },
    { ...file(), size: 1, arrayBuffer: vi.fn().mockResolvedValue(new Uint8Array([255]).buffer) },
  ]) {
    await load(w, item)
    expect(w.get(error).text()).toContain('4 KiB')
    expect(w.find(start).exists()).toBe(false)
    expect(w.html()).not.toContain('private')
  }
  expect(huge.arrayBuffer).not.toHaveBeenCalled()
  await load(w, file({ ...reads, archive_bytes: 42 }))
  expect(w.get(error).text()).toContain('does not match')
  expect(w.find(pick).exists()).toBe(false)
  let finish!: (bytes: ArrayBuffer) => void
  const slow = file()
  slow.arrayBuffer.mockReturnValue(
    new Promise((resolve) => {
      finish = resolve
    }),
  )
  await load(w, slow)
  await load(w, file(instrument))
  finish(await file().arrayBuffer())
  await flushPromises()
  expect(w.get(prefix + 'ready').text()).toContain('data/')
  expect(mock.post).not.toHaveBeenCalled()
})
it('clears consent on replacement and clears the selected folder on Escape or invalid selection', async () => {
  const w = await ready()
  for (const paths of [
    [],
    ['../private'],
    ['/'],
    ['/private/../bad'],
    ['\\\\server\\share\\data'],
    [dir, dir],
  ]) {
    await choose(w, paths)
    expect(w.get<HTMLInputElement>(confirm).element.checked).toBe(false)
    expect(w.find(prefix + 'selected').exists()).toBe(false)
    expect(w.get<HTMLButtonElement>(start).element.disabled).toBe(true)
  }
  await choose(w, ['/private/local'])
  await w.get(confirm).setValue(true)
  await load(w, file(instrument))
  expect(w.get<HTMLInputElement>(confirm).element.checked).toBe(false)
  expect(w.find(prefix + 'selected').exists()).toBe(false)
  await choose(w)
  await w.get(pick).trigger('keydown', { key: 'Escape' })
  await flushPromises()
  expect(document.activeElement).toBe(w.get(toggle).element)
  await w.get(toggle).trigger('click')
  expect(w.find(prefix + 'ready').exists()).toBe(false)
  expect(mock.post).not.toHaveBeenCalled()
})
it('clears a conflicting receipt, redacts the server error and requires fresh consent', async () => {
  const w = await ready()
  mock.post.mockRejectedValueOnce({ status: 409, body: { code: 'CONFLICT', detail: '/private/secret' } })
  await w.get(start).trigger('click')
  await flushPromises()
  expect(w.get(error).text()).toContain('ZIP 不一致')
  expect(w.html()).not.toContain('private')
  expect(w.find(pick).exists()).toBe(false)
  await load(w)
  await choose(w)
  expect(w.get<HTMLInputElement>(confirm).element.checked).toBe(false)
  expect(mock.push).not.toHaveBeenCalled()
})
it('reuses a key only for the same uncertain request and never navigates from an old job', async () => {
  const w = await ready()
  let finish!: (v: typeof result) => void
  mock.post.mockRejectedValueOnce(new Error('/private')).mockReturnValueOnce(
    new Promise((resolve) => {
      finish = resolve
    }),
  )
  await w.get(start).trigger('click')
  await flushPromises()
  expect(w.get(error).text()).toContain('请先到任务中心查看')
  expect(w.get<HTMLInputElement>(confirm).element.checked).toBe(false)
  await w.get(confirm).setValue(true)
  await w.get(start).trigger('click')
  await w.get(start).trigger('click')
  expect(mock.post.mock.calls.map(([, body]) => body.client_request_id)).toEqual(['key-1', 'key-1'])
  await w.setProps({ job: { ...job, id: 'second' } })
  expect(mock.post.mock.calls[1][2].aborted).toBe(true)
  finish(result)
  await flushPromises()
  expect(mock.push).not.toHaveBeenCalled()
  expect(w.get(toggle).attributes('aria-expanded')).toBe('false')
  await w.get(toggle).trigger('click')
  await load(w)
  await choose(w)
  await w.get(confirm).setValue(true)
  await w.get(start).trigger('click')
  expect(mock.post.mock.calls[2][1].client_request_id).toBe('key-2')
})
