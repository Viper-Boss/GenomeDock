// SPDX-License-Identifier: AGPL-3.0-only
import { beforeEach, it, expect, vi } from 'vitest'
import { flushPromises, mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import { api, request } from '../../api/client'
import LocusCard from './LocusCard.vue'
import { comparison, depthParts, position, type Allele, type CallSummary } from './locus'

vi.mock('../../api/client', () => ({ api: { post: vi.fn() }, request: vi.fn() }))
beforeEach(() => vi.resetAllMocks())
const seq = { chr: 'chr1', length: 200, clinical: true }
const row: Allele = {
  pos: 51,
  reference: 'T',
  alt: 'G',
  gt: '1|2',
  index: 2,
  kind: 'SNV',
  zygosity: 'het',
  filter: 'PASS',
  qual: 29,
  dp: 40,
  gq: 0,
  ref_depth: 2,
  alt_depth: 6,
  count: null,
  conflict: false,
  evidence: [],
}
const data: CallSummary = { records: 1, reference_only: 0, missing: 0, unsupported: 0, total: 1, rows: [row] }
const db = { assembly: 'GRCh38', sha256: 'c'.repeat(64), date: '2026-01-10' }

it('accepts only positive 1-based integer coordinates in the selected sequence', () => {
  expect(position(' 1 ', 200)).toBe(1)
  expect(position('200', 200)).toBe(200)
  for (const value of ['0', '201', '-1', '+1', '1.5', '2e1', '1,0', '9007199254740993', ''])
    expect(position(value, 200)).toBeUndefined()
})

it('requires a verified build and the exact, carried ALT to seed comparison', () => {
  for (const build of ['hg38', 'GRCh36', '', null]) expect(comparison(build, seq, 51, row)).toBeUndefined()
  expect(comparison('GRCh38', { ...seq, clinical: false }, 51, row)).toBeUndefined()
  expect(comparison('GRCh38', seq, 55, row)).toBeUndefined()
  for (const change of [
    { index: 3 },
    { gt: './2' },
    { alt: 'N' },
    { alt: '<DEL>' },
    { alt: 'T' },
    { alt: 'A,C' },
    { gt: '0/0' },
    { reference: 'A'.repeat(101) },
    { alt: 'C'.repeat(101) },
  ]) {
    expect(comparison('GRCh38', seq, 51, { ...row, ...change })).toBeUndefined()
  }
  expect(comparison('GRCh37', { ...seq, length: 51 }, 51, { ...row, reference: 'TA' })).toBeUndefined()
  expect(comparison('GRCh37', seq, 51, { ...row, gt: '2' })).toEqual({
    assembly: 'GRCh37',
    chr: 'chr1',
    pos: 51,
    reference: 'T',
    alt: 'G',
  })
})

it('uses paired AD values alone and never infers a missing count from total depth', () => {
  expect(depthParts(row)).toEqual({ reference: 25, alternate: 75 })
  expect(depthParts({ ...row, ref_depth: 0 })).toEqual({ reference: 0, alternate: 100 })
  for (const change of [
    { alt_depth: undefined },
    { ref_depth: null },
    { ref_depth: -1 },
    { ref_depth: 1.5 },
    { ref_depth: 0, alt_depth: 0 },
  ]) {
    expect(depthParts({ ...row, ...change })).toBeUndefined()
  }
})

async function open(clinical = true) {
  vi.mocked(api.post)
    .mockResolvedValueOnce([
      { alias: 'Sample A', id: 'A', active: true },
      { alias: 'Withdrawn', id: 'B', active: false },
    ])
    .mockResolvedValueOnce({
      sequences: [{ ...seq, clinical }],
      assembly: 'GRCh38',
      notes: [
        { favorite: true, target: { kind: 'variant', chr: 'chr1', pos: 51 }, body: 'private text' },
        { favorite: true, target: { kind: 'variant', chr: 'chr1', pos: 51 } },
        { favorite: true, target: { kind: 'variant', chr: 'chr2', pos: 52 } },
      ],
    })
  vi.mocked(request).mockResolvedValueOnce([db, { ...db, assembly: 'GRCh37', sha256: 'a'.repeat(64) }])
  const view = mount(LocusCard, {
    global: { plugins: [createI18n({ legacy: false, locale: 'en' })], stubs: { RouterLink: true } },
  })
  await flushPromises()
  expect(view.text()).not.toContain('Withdrawn')
  await view.get('#locus-profile').setValue('A')
  await flushPromises()
  expect(view.text()).not.toContain('private text')
  expect(view.findAll('#locus-saved option')).toHaveLength(2)
  await view.get('#locus-saved').setValue('0')
  expect(vi.mocked(api.post)).toHaveBeenCalledTimes(2)
  return view
}

it('renders separate ALT calls, provenance and warnings, sharing only the selected locus', async () => {
  const view = await open()
  expect(view.findAll('#locus-clinvar option')).toHaveLength(2)
  await view.get('#locus-clinvar').setValue(db.sha256)
  vi.mocked(api.post).mockResolvedValueOnce({
    ...data,
    total: 2,
    rows: [
      { ...row, index: 1, alt: 'A', alt_depth: null, count: 0, filter: 'q10' },
      {
        ...row,
        count: 1,
        conflict: true,
        evidence: [
          {
            variation_id: 7,
            classification: 'X',
            review: null,
            condition: null,
            conflict: true,
            conflicts: 'Y',
          },
        ],
      },
    ],
  })
  await view.get('form').trigger('submit')
  await flushPromises()
  expect(api.post).toHaveBeenLastCalledWith(
    '/api/v1/profiles',
    {
      action: 'browse',
      id: 'A',
      query: {
        chr: 'chr1',
        lo: 51,
        hi: 51,
        pass: false,
        kind: '',
        zygosity: '',
        min_qual: null,
        page: 0,
        clinvar: db.sha256,
        evidence: '',
      },
    },
    expect.any(AbortSignal),
  )
  const [one, two] = view.findAll('.locus-allele')
  expect(one.text()).toContain('ALT #1 Unknown')
  expect(one.text()).toContain('No exact match')
  expect(one.text()).toContain('Filter pass unconfirmed')
  expect(one.find('.bar').exists()).toBe(false)
  expect(two.text()).toContain('Variation ID 7')
  expect(two.text()).toContain('Conflicting evidence')
  expect(two.get('.bar i').attributes('style')).toContain('25%')
  expect(two.findAll('.metrics b').map((e) => e.text())).toEqual(['1|2', '40', '0', '29'])
  await two.get('.locus-compare').trigger('click')
  expect(view.emitted('compare')).toEqual([
    [{ assembly: 'GRCh38', chr: 'chr1', pos: 51, reference: 'T', alt: 'G' }],
  ])
  await view.get('#locus-clinvar').setValue('')
  expect(view.find('#locus-result').exists()).toBe(false)
  view.unmount()
})

it('keeps unverified sequences VCF-only and distinguishes no record from missing GT', async () => {
  const view = await open(false)
  expect(view.get('#locus-clinvar').attributes('disabled')).toBeDefined()
  for (const [answer, message] of [
    [{ ...data, records: 0, total: 0, rows: [] }, 'No VCF record starts here'],
    [{ ...data, missing: 1, total: 0, rows: [] }, 'Incomplete or missing GT'],
    [{ ...data, reference_only: 1, total: 0, rows: [] }, 'REF-only calls may be filtered'],
    [{ ...data, unsupported: 1, total: 0, rows: [] }, 'Unsupported alleles, ploidy'],
    [data, 'Not queried'],
  ] as const) {
    vi.mocked(api.post).mockResolvedValueOnce(answer)
    await view.get('form').trigger('submit')
    await flushPromises()
    expect(view.get('#locus-result').text()).toContain(message)
    expect(view.find('.locus-allele').exists()).toBe(answer.total > 0)
    expect(view.find('.locus-compare').exists()).toBe(false)
  }
  view.unmount()
})

it('drops superseded replies and clears the selected profile on revoked access', async () => {
  const view = await open()
  let finish!: (value: CallSummary) => void
  vi.mocked(api.post).mockReturnValueOnce(
    new Promise<CallSummary>((resolve) => {
      finish = resolve
    }),
  )
  await view.get('form').trigger('submit')
  const signal = vi.mocked(api.post).mock.calls[2][2]
  await view.get('#locus-pos').setValue('52')
  expect(signal?.aborted).toBe(true)
  finish(data)
  await flushPromises()
  expect(view.find('#locus-result').exists()).toBe(false)
  vi.mocked(api.post).mockRejectedValueOnce({ status: 403, message: 'private-path' })
  await view.get('form').trigger('submit')
  await flushPromises()
  expect(view.get('[role=alert]').text()).toContain('Access unavailable')
  expect(view.text()).not.toContain('Sample A')
  expect(view.text()).not.toContain('private-path')
  expect(view.find('#locus-saved').exists()).toBe(false)
  view.unmount()
})

it.each([
  [409, 'CONFLICT', 'Tasks are busy or profile data changed'],
  [422, 'REFERENCE_MISMATCH', 'sequence names, lengths, M5'],
  [422, 'INVALID_INPUT', 'single-sample BGZF VCF'],
  [503, 'ENGINE_NOT_FOUND', 'samtools and bcftools'],
  [404, 'NOT_FOUND', 'Local data not found'],
] as const)('explains %s / %s without leaking raw errors', async (status, code, message) => {
  const view = await open()
  vi.mocked(api.post)
    .mockResolvedValueOnce(data)
    .mockRejectedValueOnce({ status, body: { code, message_en: 'private-path', detail: 'private-sample' } })
  await view.get('form').trigger('submit')
  await flushPromises()
  expect(view.find('.locus-allele').exists()).toBe(true)
  await view.get('form').trigger('submit')
  await flushPromises()
  expect(view.get('[role=alert]').text()).toContain(message)
  expect(view.text()).not.toContain('private-')
  expect(view.find('#locus-result').exists()).toBe(false)
  view.unmount()
})
