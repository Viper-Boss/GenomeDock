// SPDX-License-Identifier: AGPL-3.0-only
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { i18n } from '../i18n'
import type { Job } from '../api/types'
import ExtractedReceipt from './ExtractedReceipt.vue'
import { extractedReceiptText, parseExtractedReceipt } from './extractedReceipt'

const mock = vi.hoisted(() => ({ get: vi.fn(), create: vi.fn(), click: vi.fn() }))
vi.mock('../api/client', () => ({ api: mock }))
const lang = i18n.global.locale.value
const base = { format: 'GenomeDock-extracted-v1', archive_sha256: 'a'.repeat(64), archive_bytes: 128 }
const r1 = { entry: 'R1.fastq.gz', bytes: 24, sha256: 'b'.repeat(64) }
const r2 = { entry: 'R2.fastq', bytes: 12, sha256: 'c'.repeat(64) }
const reads = { ...base, kind: 'reads_zip', input_bytes: 36, files: [r1, r2] }
const instrument = {
  ...base,
  kind: 'instrument_zip',
  input_bytes: 0,
  inventory_sha256: 'd'.repeat(64),
  file_count: 2,
  formats: { 'bcl.gz': 1, pod5: 1 },
  skipped: 6,
}
function make(data: typeof reads | typeof instrument = reads) {
  const { format, kind, archive_sha256, archive_bytes, ...details } = data
  return {
    kind,
    state: 'completed',
    id: 'private-archive',
    output_path: '/private/test.zip',
    result: {
      ...details,
      bytes: archive_bytes,
      sha256: archive_sha256,
      reference: { name: 'private' },
      ...('files' in data
        ? {
            paired: data.files.length === 2,
            files: data.files.map((f) => ({ ...f, reads: 3, bases: 24, path: '/private/test' })),
          }
        : { formats: { pod5: 1, 'bcl.gz': 1 } }),
    },
  } as Job
}
const encode = (object: unknown) => JSON.stringify(object) + '\n'
it('accepts canonical records including empty instrument files and all supported suffixes', () => {
  for (const record of [
    reads,
    { ...reads, files: [r1], input_bytes: 24 },
    instrument,
    {
      ...instrument,
      input_bytes: 8 * 1024 ** 4,
      file_count: 40000,
      formats: { bcl: 39994, 'bcl.gz': 1, blow5: 1, cbcl: 1, fast5: 1, pod5: 1, slow5: 1 },
      skipped: 60000,
    },
  ])
    expect(parseExtractedReceipt(encode(record))).toStrictEqual(record)
})
it('rejects duplicate fields even when JSON.parse returns the expected values', () => {
  const first = JSON.stringify(r1)
  const second = JSON.stringify(r2)
  const pair = JSON.stringify([r1, r2])
  const text = encode(reads)
  // Deliberately form one duplicate at each depth. A normal JSON parser
  // silently keeps the last value, but the exported format is canonical.
  const duplicateKind = '{"kind":"instrument_zip",' + text.slice(1)
  const duplicateFirst = '{"entry":"private",' + first.slice(1)
  const duplicateSecond = '{"entry":"private",' + second.slice(1)
  for (const candidate of [
    duplicateKind,
    text.replace(pair, '[' + duplicateFirst + ',' + second + ']'),
    text.replace(pair, '[' + first + ',' + duplicateSecond + ']'),
  ]) {
    expect(JSON.parse(candidate)).toStrictEqual(reads)
    expect(parseExtractedReceipt(candidate)).toBeNull()
  }
  const duplicateFormat = encode(instrument).replace('"pod5":', '"pod5":2,"pod5":')
  expect(JSON.parse(duplicateFormat)).toStrictEqual(instrument)
  expect(parseExtractedReceipt(duplicateFormat)).toBeNull()
})

it('rejects noncanonical encoding, rounded numbers, extra fields and unsafe entries', () => {
  const text = encode(reads)
  for (const bad of [
    '',
    '[]\n',
    'null\n',
    '{',
    text.trim(),
    text.trim() + '\r\n',
    text.padEnd(4097),
    '\uFEFF' + text,
    text.replace('128', '128.00000000000000001'),
    text.replace('128', '1.28e2'),
  ])
    expect(parseExtractedReceipt(bad)).toBeNull()
  for (const change of [
    { kind: 'reads_cram' },
    { format: 'GenomeDock-extracted-v2' },
    { archive_sha256: base.archive_sha256.toUpperCase() },
    { archive_bytes: 0 },
    { archive_bytes: 2 ** 53 },
    { archive_bytes: '128' },
    { id: 'private' },
    { input_bytes: 37 },
    { files: [] },
    { files: [r2, r1] },
    { files: [null, r2] },
    { files: [r1, r2, r1] },
    { files: [{ ...r1, entry: '../R1.fastq.gz' }, r2] },
    { files: [{ ...r1, name: 'private' }, r2] },
    { files: [{ ...r1, sha256: 'x'.repeat(64) }, r2] },
    { files: [{ ...r1, bytes: 0 }, r2], input_bytes: 12 },
  ])
    expect(parseExtractedReceipt(encode({ ...reads, ...change }))).toBeNull()
  for (const change of [
    { file_count: 0 },
    { file_count: 3 },
    { file_count: 40001, formats: { bcl: 40001 } },
    { inventory_sha256: 'f'.repeat(63) },
    { skipped: 99999 },
    { skipped: -1 },
    { skipped: null },
    { input_bytes: -1 },
    { input_bytes: 8 * 1024 ** 4 + 1 },
    { formats: { '.bcl': 2 } },
    { formats: { bcl: '2' } },
    { formats: { bcl: 0, pod5: 2 } },
    { formats: { bcl: 1, pod5: 1, extra: 1 } },
    { formats: { pod5: 1, 'bcl.gz': 1 } },
    { formats: [2] },
    { formats: {} },
    { files: [r1] },
  ])
    expect(parseExtractedReceipt(encode({ ...instrument, ...change }))).toBeNull()
})

const ask = '#extracted-export',
  cancel = ask + '-cancel',
  confirm = ask + '-confirm'
const show = (job = make()) =>
  mount(ExtractedReceipt, { attachTo: document.body, props: { job }, global: { plugins: [i18n] } })
enableAutoUnmount(afterEach)
beforeEach(() => {
  vi.resetAllMocks()
  i18n.global.locale.value = 'zh-CN'
  vi.stubGlobal('URL', {
    createObjectURL: mock.create.mockReturnValue('blob:record'),
    revokeObjectURL: vi.fn(),
  })
  vi.spyOn(HTMLAnchorElement.prototype, 'click').mockImplementation(function (this: HTMLAnchorElement) {
    mock.click(this.download)
  })
})
afterEach(() => {
  i18n.global.locale.value = lang
  vi.restoreAllMocks()
  vi.unstubAllGlobals()
})
it('excludes incomplete tasks, pre-inventory exports and CRAM', async () => {
  const w = show()
  const job = make()
  for (const bad of [
    { ...job, id: '../private' },
    { ...job, state: 'failed' },
    { ...job, kind: 'reads_cram' },
    { ...job, result: { ...job.result, paired: false } },
    { ...job, result: { ...job.result, index_sha256: r1.sha256 } },
    { ...make(instrument), result: { ...make(instrument).result, inventory_sha256: null } },
  ] as Job[]) {
    await w.setProps({ job: bad })
    expect(w.find(ask).exists()).toBe(false)
    expect(extractedReceiptText(bad)).toBeNull()
  }
})
it.each([reads, instrument])(
  'confirms and rechecks the $kind task before saving only approved fields',
  async (data) => {
    const job = make(data)
    const w = show(job)
    mock.get.mockResolvedValue(job)
    await w.get(ask).trigger('click')
    await flushPromises()
    expect(document.activeElement).toBe(w.get(cancel).element)
    expect(w.text()).toContain('私下保管')
    await w.get(cancel).trigger('keydown', { key: 'Escape' })
    await flushPromises()
    expect(document.activeElement).toBe(w.get(ask).element)
    expect(mock.get).not.toHaveBeenCalled()
    await w.get(ask).trigger('click')
    await w.get(confirm).trigger('click')
    await flushPromises()
    expect(mock.get).toHaveBeenCalledExactlyOnceWith('/api/v1/jobs/private-archive', expect.any(AbortSignal))
    expect(mock.click).toHaveBeenCalledExactlyOnceWith('GenomeDock-extracted.json')
    const status = w.get('#extracted-export-requested')
    expect(status.text()).toContain('已请求保存 GenomeDock-extracted.json')
    expect(status.text()).not.toContain('private-archive')
    expect(status.text()).not.toContain(base.archive_sha256)
    const text = await new Promise<string>((resolve, reject) => {
      const reader = new FileReader()
      reader.onload = () => resolve(String(reader.result))
      reader.onerror = reject
      reader.readAsText(mock.create.mock.calls[0][0])
    })
    expect(text).toBe(encode(data))
    expect(parseExtractedReceipt(text)).toStrictEqual(data)
    expect(text).not.toContain('private')
    await w.get(ask).trigger('click')
    expect(w.find('#extracted-export-requested').exists()).toBe(false)
  },
)
it('suppresses the pending download on collapse even before a toggle event or unmount', async () => {
  let finish!: (job: Job) => void
  mock.get.mockReturnValueOnce(
    new Promise((resolve) => {
      finish = resolve
    }),
  )
  const details = document.createElement('details')
  details.open = true
  document.body.appendChild(details)
  const w = mount(ExtractedReceipt, {
    attachTo: details,
    props: { job: make() },
    global: { plugins: [i18n] },
  })
  try {
    await w.get(ask).trigger('click')
    await w.get(confirm).trigger('click')
    details.open = false
    finish(make())
    await flushPromises()
    expect(mock.create).not.toHaveBeenCalled()
    expect(mock.click).not.toHaveBeenCalled()
    expect(w.find('#extracted-export-requested').exists()).toBe(false)
    details.open = true
    expect(w.get(ask).attributes('disabled')).toBeUndefined()
  } finally {
    details.remove()
  }
})
it('ignores changed tasks, failures and responses arriving after a job switch', async () => {
  i18n.global.locale.value = 'en'
  const w = show()
  let complete!: (job: Job) => void
  mock.get
    .mockResolvedValueOnce(make(instrument))
    .mockRejectedValueOnce(new Error('/private/test'))
    .mockReturnValueOnce(
      new Promise((resolve) => {
        complete = resolve
      }),
    )
  for (let i = 0; i < 3; i++) {
    await w.get(ask).trigger('click')
    await w.get(confirm).trigger('click')
    await flushPromises()
    if (i < 2) expect(w.get('[role=alert]').text()).toContain('No record exported')
    expect(w.find('#extracted-export-requested').exists()).toBe(false)
    expect(w.html()).not.toContain('/private')
  }
  await w.setProps({ job: { ...make(), id: 'other' } })
  expect(mock.get.mock.calls[2][1].aborted).toBe(true)
  complete(make())
  await flushPromises()
  expect(mock.create).not.toHaveBeenCalled()
})
