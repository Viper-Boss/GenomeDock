// SPDX-License-Identifier: AGPL-3.0-only
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import type { Job } from '../api/types'
import { i18n } from '../i18n'
import ReadPackResult from './ReadPackResult.vue'
import { receipt, sumsText } from './packChecksums'

const mock = vi.hoisted(() => ({
  get: vi.fn(),
  post: vi.fn(),
  create: vi.fn(),
  revoke: vi.fn(),
  click: vi.fn(),
}))
vi.mock('vue-router', () => ({ useRouter: () => ({}) }))
vi.mock('../api/client', () => ({ api: mock }))
vi.mock('../utils/desktop', () => ({ isTauri: () => false }))
const original = i18n.global.locale.value
const hash = 'a'.repeat(64),
  index = 'b'.repeat(64)
const make = (kind: Job['kind'] = 'reads_zip') =>
  ({
    id: 'demo',
    state: 'completed',
    kind,
    result: {
      bytes: 1234,
      input_bytes: 1024,
      sha256: hash,
      reads: 1,
      bases: 30,
      mapped_reads: 1,
      index_sha256: kind === 'reads_cram' ? index : undefined,
      file_count: 1,
      skipped: 0,
      formats: { bcl: 1 },
      files: [{ sha256: 'd'.repeat(64) }],
      reference: { sha256: 'e'.repeat(64), bases: 8, sequence_count: 1 },
    },
  }) as Job
const ask = '#pack-export',
  confirm = '#pack-export-confirm',
  cancel = '#pack-export-cancel'
async function show(job = make()) {
  const w = mount(ReadPackResult, { props: { job }, attachTo: document.body, global: { plugins: [i18n] } })
  const details = w.get<HTMLDetailsElement>('details')
  details.element.open = true
  await details.trigger('toggle')
  await w.get(ask).trigger('click')
  await flushPromises()
  return w
}
enableAutoUnmount(afterEach)
beforeEach(() => {
  vi.resetAllMocks()
  i18n.global.locale.value = 'en'
  mock.get.mockResolvedValue(make())
  mock.post.mockResolvedValue({ path: '/private/one.zip' })
  mock.create.mockReturnValue('blob:local')
  vi.stubGlobal('URL', { createObjectURL: mock.create, revokeObjectURL: mock.revoke })
  vi.spyOn(HTMLAnchorElement.prototype, 'click').mockImplementation(function (this: HTMLAnchorElement) {
    mock.click(this.download, this.href)
  })
})
afterEach(() => {
  i18n.global.locale.value = original
  vi.restoreAllMocks()
  vi.unstubAllGlobals()
  vi.useRealTimers()
})
it('requires separate confirmation, defaults to cancel and never requests the path on dismissal', async () => {
  const w = await show()
  expect(w.text()).toContain('output file names and SHA-256')
  expect(document.activeElement).toBe(w.get(cancel).element)
  await w.get(cancel).trigger('click')
  await flushPromises()
  expect(document.activeElement).toBe(w.get(ask).element)
  expect(w.find(confirm).exists()).toBe(false)
  expect(mock.post).not.toHaveBeenCalled()
  expect(mock.get).not.toHaveBeenCalled()
  expect(mock.click).not.toHaveBeenCalled()
  expect(w.find('#pack-export-requested').exists()).toBe(false)
})
it.each(['reads_zip', 'instrument_zip', 'reads_cram'] as const)(
  'exports %s only from fresh valid metadata',
  async (kind) => {
    const job = make(kind),
      cram = kind === 'reads_cram'
    const name = cram ? '演示 A.CRAM' : 'Archive 1.ZIP'
    const expected = hash + '  ' + name + '\n' + (cram ? index + '  ' + name + '.crai\n' : '')
    mock.get.mockResolvedValue(job)
    mock.post.mockResolvedValue({ path: 'D:\\secret\\' + name })
    i18n.global.locale.value = 'zh-CN'
    const w = await show(job)
    expect(w.text()).toContain('含输出文件名和 SHA-256')
    expect(mock.get).not.toHaveBeenCalled()
    await w.get(confirm).trigger('click')
    await flushPromises()
    expect(mock.get).toHaveBeenCalledExactlyOnceWith('/api/v1/jobs/demo', expect.any(AbortSignal))
    expect(mock.post).toHaveBeenCalledExactlyOnceWith(
      '/api/v1/jobs/demo/archive-path',
      {},
      expect.any(AbortSignal),
    )
    expect(mock.click).toHaveBeenCalledExactlyOnceWith('SHA256SUMS.txt', 'blob:local')
    const status = w.get('#pack-export-requested')
    expect(status.attributes('role')).toBe('status')
    expect(status.text()).toContain('已请求保存 SHA256SUMS.txt')
    expect(status.text()).toContain('确认实际文件名和保存结果')
    expect(status.text()).toContain('同名记录请分目录保管')
    expect(status.text()).not.toContain('保存成功')
    expect(w.html()).not.toContain(name)
    const text = await new Promise<string>((resolve, reject) => {
      const reader = new FileReader()
      reader.onerror = reject
      reader.onload = () => resolve(String(reader.result))
      reader.readAsText(mock.create.mock.calls[0][0])
    })
    expect(text).toBe(expected)
    await w.get(ask).trigger('click')
    expect(w.find('#pack-export-requested').exists()).toBe(false)
  },
)
it('rejects invalid task records and non-portable or ambiguous names', () => {
  const job = make()
  const record = receipt(job)!
  expect(sumsText(record, '/local/a.zip')).toBe(hash + '  a.zip\n')
  for (const name of [
    'bad\\name.zip',
    'bad\nname.zip',
    'bad\rname.zip',
    '-lead.zip',
    ' -x.zip',
    'a.zip ',
    'bad.txt',
    'AUX.zip',
    'COM1.foo.zip',
    '\u202ezz.zip',
    'z\u200c.zip',
    'x?y.zip',
    'x:y.zip',
    '.zip',
    '..zip',
    '*copy.zip',
    'a'.repeat(256) + '.zip',
    'test/../x.zip',
    'other.zip\u0000.zip',
    'a.zip\n',
  ]) {
    expect(sumsText(record, '/parent/' + name)).toBeNull()
  }
  for (const path of [
    'copy.zip',
    '\\\\host\\share\\name.zip',
    '//host/name.zip',
    '/root/./name.zip',
    '../copy.zip',
  ])
    expect(sumsText(record, path)).toBeNull()
  for (const bad of [
    make('sha256'),
    { ...job, state: 'failed' as const },
    { ...job, result: { sha256: hash + '\n' } },
    { ...make('reads_cram'), result: { sha256: hash } },
  ]) {
    expect(receipt(bad)).toBeNull()
  }
})
it('refuses changed or revoked metadata and requires another explicit confirmation', async () => {
  const w = await show()
  mock.get.mockResolvedValueOnce({ ...make(), result: { sha256: index } })
  await w.get(confirm).trigger('click')
  await flushPromises()
  expect(mock.post).not.toHaveBeenCalled()
  expect(w.find(confirm).exists()).toBe(false)
  mock.post.mockRejectedValueOnce({ status: 403, message: '/private/denied.zip' })
  await w.get(ask).trigger('click')
  await w.get(confirm).trigger('click')
  await flushPromises()
  expect(w.get('[role=alert]').text()).toContain('No list exported')
  expect(w.html()).not.toContain('/private/')
  expect(mock.create).not.toHaveBeenCalled()
  expect(w.find('#pack-export-requested').exists()).toBe(false)
})
it('does not request a sensitive output path after details close but before toggle fires', async () => {
  let reply!: (job: Job) => void
  mock.get.mockReturnValueOnce(
    new Promise((resolve) => {
      reply = resolve
    }),
  )
  const w = await show()
  await w.get(confirm).trigger('click')
  w.get<HTMLDetailsElement>('details').element.open = false
  reply(make())
  await flushPromises()
  expect(mock.post).not.toHaveBeenCalled()
  expect(mock.click).not.toHaveBeenCalled()
  expect(w.find('#pack-export-requested').exists()).toBe(false)
})
it.each(['cancel', 'switch', 'hide', 'unmount'])(
  'ignores late paths after %s even if abort is ignored',
  async (action) => {
    let resolve!: (data: { path: string }) => void
    mock.post.mockReturnValue(
      new Promise((done) => {
        resolve = done
      }),
    )
    const w = await show()
    await w.get(confirm).trigger('click')
    await flushPromises()
    expect(w.get<HTMLButtonElement>(confirm).element.disabled).toBe(true)
    if (action === 'switch') await w.setProps({ job: { ...make(), id: 'other' } })
    if (action === 'cancel') await w.get(cancel).trigger('click')
    if (action === 'hide') {
      const details = w.get<HTMLDetailsElement>('details')
      details.element.open = false
      await details.trigger('toggle')
    }
    if (action === 'unmount') w.unmount()
    expect(mock.post.mock.calls[0][2].aborted).toBe(true)
    resolve({ path: '/private/previous.zip' })
    await flushPromises()
    expect(mock.create).not.toHaveBeenCalled()
    expect(mock.click).not.toHaveBeenCalled()
  },
)
