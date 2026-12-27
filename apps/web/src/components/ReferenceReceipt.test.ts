// SPDX-License-Identifier: AGPL-3.0-only
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { i18n } from '../i18n'
import type { Job } from '../api/types'
import ReferenceReceipt from './ReferenceReceipt.vue'
import {
  parseReferenceReceipt,
  REFERENCE_RECEIPT_MAX_BYTES,
  referenceReceiptText,
  type ReferenceReceipt as RecordData,
} from './referenceReceipt'

const mock = vi.hoisted(() => ({ get: vi.fn(), create: vi.fn(), click: vi.fn(), post: vi.fn() }))
vi.mock('../api/client', () => ({ api: mock }))
const lang = i18n.global.locale.value
const sha256 = 'a'.repeat(64)
const index = 'b'.repeat(64)
const reference = { sha256: 'c'.repeat(64), sequence_count: 2, bases: 4_000_000_001, assembly: null }
const record = { schema: 1, kind: 'reads_zip', sha256, index_sha256: null, reference }
const make = (kind: RecordData['kind'] = 'reads_zip') =>
  ({
    id: 'private-id',
    state: 'completed',
    kind,
    output_path: '/local/synthetic.zip',
    result: {
      sha256,
      index_sha256: kind === 'reads_cram' ? index : undefined,
      reference,
      sample: 'sensitive',
      files: [{ sha256: 'e'.repeat(64) }],
    },
  }) as Job

it('accepts only a bounded schema 1 document with exact safe integer counts', () => {
  const text = JSON.stringify(record)
  const { schema, ...expected } = record
  expect(parseReferenceReceipt(text.padEnd(REFERENCE_RECEIPT_MAX_BYTES))).toEqual(expected)
  expect(parseReferenceReceipt(text.replace(sha256, sha256.toUpperCase()))).toEqual(expected)
  for (const assembly of ['GRCh37', 'GRCh38']) {
    const result = parseReferenceReceipt(JSON.stringify({ ...record, reference: { ...reference, assembly } }))
    expect(result?.reference.assembly).toBe(assembly)
  }
  for (const bad of [
    text.padEnd(REFERENCE_RECEIPT_MAX_BYTES + 1),
    '[]',
    'null',
    '{',
    '{"schema":2,' + text.slice(1),
    text.replace('"bases":', '"bases":5,"bases":'),
    text.replace('4000000001', '4000000001.0000000001'),
    text.replace('4000000001', '1e999'),
    text.replace('"schema":1', '"schema":1.0'),
  ])
    expect(parseReferenceReceipt(bad)).toBeNull()
  for (const change of [
    { schema: schema + 1 },
    { schema: '1' },
    { id: 'private' },
    { sha256: sha256.slice(1) },
    { sha256: sha256 + '\n' },
    { kind: 'pack_verify' },
    { kind: 'reads_cram' },
    { kind: 'reads_cram', index_sha256: 2 },
    { index_sha256: index },
    { index_sha256: undefined },
    { reference: null },
    { reference: [reference] },
  ])
    expect(parseReferenceReceipt(JSON.stringify({ ...record, ...change }))).toBeNull()
  for (const change of [
    { path: '/local/a' },
    { sha256: 'g'.repeat(64) },
    { assembly: undefined },
    { assembly: 'custom' },
    { bases: 0 },
    { bases: 1 },
    { bases: 2 ** 53 },
    { sequence_count: '2' },
    { sequence_count: -1 },
    { sequence_count: 0 },
    { sequence_count: 1.5 },
    { sequence_count: true },
  ])
    expect(
      parseReferenceReceipt(JSON.stringify({ ...record, reference: { ...reference, ...change } })),
    ).toBeNull()
})

const ask = '#reference-export'
const confirm = '#reference-export-confirm'
const cancel = '#reference-export-cancel'
const show = (job = make()) =>
  mount(ReferenceReceipt, { props: { job }, attachTo: document.body, global: { plugins: [i18n] } })
enableAutoUnmount(afterEach)
beforeEach(() => {
  vi.resetAllMocks()
  i18n.global.locale.value = 'en'
  mock.create.mockReturnValue('blob:record')
  vi.stubGlobal('URL', { createObjectURL: mock.create, revokeObjectURL: vi.fn() })
  vi.spyOn(HTMLAnchorElement.prototype, 'click').mockImplementation(function (this: HTMLAnchorElement) {
    mock.click(this.download)
  })
})
afterEach(() => {
  i18n.global.locale.value = lang
  vi.restoreAllMocks()
  vi.unstubAllGlobals()
})
it('hides the action for unverified, unsupported and incomplete receipts', async () => {
  const job = make()
  const w = show()
  for (const bad of [
    { ...job, state: 'failed' as const },
    { ...job, kind: 'pack_verify' as const },
    { ...job, kind: 'reads_cram' as const },
    { ...job, result: { sha256, reference: null } },
    { ...job, result: { sha256, reference: { ...reference, path: '/private' } } },
  ]) {
    await w.setProps({ job: bad })
    expect(w.find(ask).exists()).toBe(false)
    expect(referenceReceiptText(bad)).toBeNull()
  }
})
it.each(['reads_cram', 'reads_zip', 'instrument_zip'] as const)(
  'round-trips only the permitted %s fields after confirmation and fresh task check',
  async (kind) => {
    i18n.global.locale.value = 'zh-CN'
    const job = make(kind)
    mock.get.mockResolvedValue(job)
    const w = show(job)
    await w.get(ask).trigger('click')
    await flushPromises()
    expect(w.text()).toContain('私下保管')
    expect(document.activeElement).toBe(w.get(cancel).element)
    await w.get(cancel).trigger('keydown', { key: 'Escape' })
    await flushPromises()
    expect(document.activeElement).toBe(w.get(ask).element)
    expect(mock.get).not.toHaveBeenCalled()
    await w.get(ask).trigger('click')
    await w.get(confirm).trigger('click')
    await flushPromises()
    expect(mock.get).toHaveBeenCalledExactlyOnceWith('/api/v1/jobs/private-id', expect.any(AbortSignal))
    expect(mock.post).not.toHaveBeenCalled()
    expect(mock.click).toHaveBeenCalledExactlyOnceWith('GenomeDock-reference.json')
    const status = w.get('#reference-export-requested')
    expect(status.text()).toContain('已请求保存 GenomeDock-reference.json')
    expect(status.text()).not.toContain('private-id')
    i18n.global.locale.value = 'en'
    await flushPromises()
    expect(status.text()).toContain('Save requested for GenomeDock-reference.json')
    expect(status.text()).toContain('Downloads folder')
    const blob: Blob = mock.create.mock.calls[0][0]
    expect(blob.size).toBeLessThanOrEqual(REFERENCE_RECEIPT_MAX_BYTES)
    const text = await new Promise<string>((resolve, reject) => {
      const reader = new FileReader()
      reader.onload = () => resolve(String(reader.result))
      reader.onerror = reject
      reader.readAsText(blob)
    })
    const expected = { kind, sha256, index_sha256: kind === 'reads_cram' ? index : null, reference }
    expect(JSON.parse(text)).toStrictEqual({ schema: 1, ...expected })
    expect(parseReferenceReceipt(text)).toStrictEqual(expected)
    await w.setProps({ job: { ...job, id: 'other' } })
    expect(w.find('#reference-export-requested').exists()).toBe(false)
  },
)
it('refuses revoked or changed records without exposing details', async () => {
  const job = make()
  mock.get
    .mockRejectedValueOnce(new Error('/private/path'))
    .mockResolvedValueOnce({ ...job, id: 'other' })
    .mockResolvedValueOnce({ ...job, result: { sha256, reference: { ...reference, bases: 77 } } })
  const w = show(job)
  for (let i = 0; i < 3; i++) {
    await w.get(ask).trigger('click')
    await w.get(confirm).trigger('click')
    await flushPromises()
    expect(w.get('[role=alert]').text()).toContain('No record exported')
    expect(w.html()).not.toContain('private')
    expect(w.find(confirm).exists()).toBe(false)
    expect(w.find('#reference-export-requested').exists()).toBe(false)
  }
  expect(mock.create).not.toHaveBeenCalled()
})
it.each(['cancel', 'switch', 'reference', 'unmount'])('ignores a late result after %s', async (action) => {
  let resolve!: (job: Job) => void
  mock.get.mockReturnValue(new Promise((done) => (resolve = done)))
  const w = show()
  await w.get(ask).trigger('click')
  await w.get(confirm).trigger('click')
  expect(w.get<HTMLButtonElement>(confirm).element.disabled).toBe(true)
  if (action === 'cancel') await w.get(cancel).trigger('click')
  if (action === 'switch') await w.setProps({ job: { ...make(), id: 'other' } })
  if (action === 'reference')
    await w.setProps({
      job: { ...make(), result: { sha256, reference: { ...reference, assembly: 'GRCh38' } } },
    })
  if (action === 'unmount') w.unmount()
  expect(mock.get.mock.calls[0][1].aborted).toBe(true)
  resolve(make())
  await flushPromises()
  expect(mock.create).not.toHaveBeenCalled()
})
