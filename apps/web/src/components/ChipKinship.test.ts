// SPDX-License-Identifier: AGPL-3.0-only
import { flushPromises, mount } from '@vue/test-utils'
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import ChipKinship from './ChipKinship.vue'
import KinshipView from '../views/KinshipView.vue'
import { i18n } from '../i18n'
import { chipSummary, verifyPreview, type ChipResult, type Preview } from './chipReport'

const mocks = vi.hoisted(() => ({ get: vi.fn(), post: vi.fn(), pdf: vi.fn() }))
vi.mock('../api/client', () => ({ api: mocks, ApiError: class extends Error {} }))
vi.mock('./KinshipPdf', () => ({ pdf: mocks.pdf }))
vi.mock('../stores/app', () => ({ useApp: () => ({ usage: { offline: true } }) }))
const options = {
  plugins: [i18n],
  stubs: {
    RouterLink: true,
    ChipMarkers: { template: '<div id="markers" />' },
    PathPicker: {
      emits: ['pick', 'close'],
      template: `<button id="choose" @click="$emit('pick', ['/fixture/private.txt']); $emit('close')">Select</button>
      <button id="other" @click="$emit('pick', ['/fixture/other.zip']); $emit('close')">Other</button>`,
    },
  },
}
const props = {
  choices: [{ id: 'wgs', name: 'private.vcf.gz' }],
  references: [{ id: 'ref', name: 'private-reference' }],
  loading: false, listError: '',
}
const sample: Preview = {
  format: 'wegene', assembly: 'GRCh37', token: 'private-token', assembly_in_header: true, source: 'labeled',
  records: 14, eligible: 6, missing: 1, unsupported: 2, imputed: 2, duplicates: 2, unconfirmed: 1,
}
const chip = { format: 'wegene', assembly: 'GRCh37', measured: false, path: '/fixture/private.txt', forward: true } as const
const counts = { comparable: 3, ibs0: 0, ibs1: 2, ibs2: 1 }
const result: ChipResult = {
  assembly: 'GRCh37', left: sample, right: null, incompatible: 1,
  wgs: { records: 7, eligible: 4, missing: 0, low_quality: 1, filtered: 1, unsupported: 1, unpaired: 1 },
  ...counts, represented: 1, per_chromosome: [{ chrom: 7, ...counts }],
}
const show = () => mount(ChipKinship, { props, global: options })
let w: ReturnType<typeof show>
async function click(...ids: string[]) {
  for (const id of ids) await w.get('#' + id).trigger('click')
  await flushPromises()
}
async function setup() {
  await click('chip-a-pick', 'choose')
  await w.get('#chip-a-assembly').setValue('GRCh37')
  await w.get('#chip-a-forward').setValue(true)
}
async function wgs() {
  await w.get('#chip-vcf').setValue('wgs')
  await w.get('#chip-reference').setValue('ref')
  await w.get('#chip-consent-b').setValue(true)
  await w.get('#chip-distinct').setValue(true)
}
async function allow() {
  await w.get('#chip-consent-a').setValue(true)
  await w.get('#chip-adult').setValue()
  await w.get('#chip-purpose').setValue(true)
}
const disabled = (id: string) => (w.get('#' + id).element as HTMLButtonElement).disabled
beforeEach(() => {
  vi.resetAllMocks()
  mocks.post.mockImplementation(async (p: string) => p.endsWith('/preview') ? sample : result)
  w = show()
})
afterEach(() => {
  w.unmount()
  vi.restoreAllMocks()
})
it('reviews just the chip with authorization, sends only approved inputs, and drops report on change', async () => {
  await setup()
  await allow()
  await w.get('#chip-child').setValue()
  expect(disabled('chip-preview')).toBe(true)
  await w.get('#chip-guardian').setValue(true)
  await click('chip-preview')
  expect(mocks.post).toHaveBeenCalledExactlyOnceWith('/api/v1/kinship/chip/preview',
    { chip, consent: true, minor: 'authorized', research_only: true }, expect.any(AbortSignal))
  expect(w.find('#markers').exists()).toBe(true)
  expect(disabled('chip-run')).toBe(true)
  await wgs()
  expect(w.get('#chip-consent-b').element.parentElement?.textContent).toMatch(/未经填充的单样本 WGS VCF|single-sample WGS VCF.*non-imputed/)
  await click('chip-run')
  expect(mocks.post).toHaveBeenLastCalledWith('/api/v1/kinship/chip/compare', {
    left: { ...chip, token: sample.token }, vcf_id: 'wgs', reference_id: 'ref',
    consent_left: true, consent_right: true, distinct: true, minor: 'authorized', research_only: true,
  }, expect.any(AbortSignal))
  expect(w.get('#chip-report').text()).toContain('IBS1')
  expect(w.get('#chip-report').text()).not.toMatch(/private|fixture/)
  await w.get('#chip-a-assembly').setValue('GRCh38')
  expect(w.find('#chip-report').exists()).toBe(false)
  expect(w.find('#markers').exists()).toBe(false)
  expect(disabled('chip-preview')).toBe(true)
  expect((w.get('#chip-consent-a').element as HTMLInputElement).checked).toBe(false)
  expect((w.get('#chip-a-forward').element as HTMLInputElement).checked).toBe(false)
})
it('requires explicit direct-source selection and blocks unconfirmed or inseparable calls', async () => {
  await setup()
  await wgs()
  await allow()
  for (const source of ['unknown', 'mixed']) {
    mocks.post.mockResolvedValueOnce({ ...sample, source, eligible: 0, unconfirmed: 7 })
    await click('chip-preview')
    expect(w.find('#chip-checked').exists()).toBe(true)
    expect(w.find('#markers').exists()).toBe(false)
    expect(disabled('chip-run')).toBe(true)
  }
  expect(() => verifyPreview({ ...sample, source: 'declared' }, chip)).toThrow()
  expect(() => verifyPreview({ ...sample, token: '' }, chip)).toThrow()
  expect(() => verifyPreview({ ...sample, assembly: 'GRCh38' }, chip)).toThrow()
  expect(() => verifyPreview({ ...sample, eligible: 14 }, chip)).toThrow()
  expect(() => verifyPreview({ ...sample, source: 'unknown' }, chip)).toThrow()
})
it('rejects repeat files and mismatched builds, and uses only two approved chips for chip pairing', async () => {
  await w.get('#chip-pair').setValue('chip')
  await setup()
  await click('chip-b-pick', 'choose')
  await w.get('#chip-b-assembly').setValue('GRCh37')
  await w.get('#chip-b-forward').setValue(true)
  await allow()
  await w.get('#chip-consent-b').setValue(true)
  expect(disabled('chip-preview')).toBe(true)
  await click('chip-b-pick', 'other')
  await w.get('#chip-b-format').setValue('ancestry')
  await w.get('#chip-b-assembly').setValue('GRCh38')
  await w.get('#chip-b-forward').setValue(true)
  await allow()
  await w.get('#chip-consent-b').setValue(true)
  expect(disabled('chip-preview')).toBe(true)
  await w.get('#chip-b-assembly').setValue('GRCh37')
  await w.get('#chip-b-forward').setValue(true)
  await w.get('#chip-b-measured').setValue(true)
  await allow()
  const right = { ...sample, source: 'declared', format: 'ancestry', token: 'private-second-token', imputed: 0, unconfirmed: 0, eligible: 9 }
  mocks.post.mockResolvedValueOnce(sample).mockResolvedValueOnce(right).mockResolvedValueOnce({ ...result, right, wgs: null })
  expect(disabled('chip-preview')).toBe(true)
  await w.get('#chip-consent-b').setValue(true)
  await click('chip-preview')
  expect(disabled('chip-run')).toBe(true)
  await w.get('#chip-distinct').setValue(true)
  await click('chip-run')
  expect(mocks.post.mock.calls[2][1]).toEqual({
    left: { ...chip, token: sample.token },
    right: { ...chip, path: '/fixture/other.zip', format: 'ancestry', measured: true, token: right.token },
    consent_left: true, consent_right: true, distinct: true, minor: 'none', research_only: true,
  })
  expect(w.get('#chip-report').text()).toContain('AncestryDNA')
  await w.get('#chip-consent-b').setValue(false)
  expect(w.find('#chip-report').exists()).toBe(false)
  expect(w.find('#chip-checked').exists()).toBe(false)
})
it('aborts an in-flight preview and never shows stale results', async () => {
  let resolve!: (x: Preview) => void
  mocks.post.mockReturnValueOnce(new Promise<Preview>((r) => { resolve = r }))
  await setup()
  await allow()
  await click('chip-preview', 'chip-stop')
  expect(mocks.post.mock.calls[0][2].aborted).toBe(true)
  resolve(sample)
  await flushPromises()
  expect(w.find('#chip-checked').exists()).toBe(false)
})
it('keeps private inputs and chromosome-specific values out of downloaded summaries', async () => {
  await setup()
  await wgs()
  await allow()
  await click('chip-preview', 'chip-run')
  mocks.pdf.mockRejectedValueOnce(new Error('no canvas'))
  await click('chip-pdf')
  await vi.waitFor(() => expect(mocks.pdf).toHaveBeenCalledTimes(1))
  const payload = mocks.pdf.mock.calls[0][0]
  expect(payload.chromRows).toEqual([])
  expect(JSON.stringify(payload)).not.toMatch(/private|fixture/)
  window.dispatchEvent(new Event('pagehide'))
  await flushPromises()
  expect(w.find('#chip-report').exists()).toBe(false)
  expect(w.text()).not.toContain('private.txt')
})
it('does not imply normal results with no overlap or accept inconsistent counts', () => {
  const summary = (r: ChipResult) => chipSummary(r, sample, undefined, true, new Date(0))
  const empty = summary({ ...result, comparable: 0, ibs0: 0, ibs1: 0, ibs2: 0, represented: 0,
    per_chromosome: [], wgs: { ...result.wgs!, unpaired: 4 } })
  expect(empty.warning).toMatch(/no comparable/i)
  expect(summary(result).warning).toMatch(/insufficient/i)
  const identical = { ...counts, ibs1: 0, ibs2: counts.comparable }
  expect(summary({ ...result, ...identical, per_chromosome: [{ chrom: 1, ...identical }] }).warning).toMatch(/duplicate samples/i)
  expect(empty.counts).toHaveLength(1)
  expect(() => summary({ ...result, comparable: 1 })).toThrow()
  expect(() => summary({ ...result, incompatible: 2 })).toThrow()
  expect(() => summary({ ...result, wgs: { ...result.wgs!, unpaired: 2 } })).toThrow()
  expect(() => summary({ ...result, left: { ...sample, eligible: 5 } })).toThrow()
  expect(() => summary({ ...result, per_chromosome: [{ ...counts, chrom: 0 }] })).toThrow()
  expect(() => summary({ ...result, per_chromosome: [{ ...counts, chrom: 1, ibs0: 1 }] })).toThrow()
  expect(() => summary({ ...result, per_chromosome: [{ ...counts, chrom: 1, ibs1: -1 }] })).toThrow()
})
function aligned(format: 'bam' | 'cram'): ChipResult {
  return { ...result, alignment: { format, uncovered: 1 },
    wgs: { records: 6, eligible: 4, missing: 1, filtered: 0, unsupported: 0, low_quality: 1, unpaired: 1 } }
}
async function chooseReads(format: 'bam' | 'cram') {
  mocks.get.mockImplementation(async (path: string) => {
    if (path.endsWith('/references')) return [
      { id: 'ref', name: 'verified', validation_status: 'verified' },
      { id: 'skip', name: 'unverified', validation_status: 'pending' },
    ]
    const url = new URL(path, 'http://localhost')
    const kind = url.searchParams.get('format')
    const exists = url.searchParams.get('page') === '2'
    return { total: 2, items: [{ id: 'local-' + kind, display_name: exists ? 'private.' + kind : 'missing', format: kind, exists }] }
  })
  expect(mocks.get).not.toHaveBeenCalled()
  await w.get('#chip-pair').setValue('alignment')
  await flushPromises()
  expect(w.find('#chip-vcf').exists()).toBe(false)
  expect(w.get('#chip-alignment').text()).not.toContain('missing')
  expect(w.get('#chip-reference').text()).not.toContain('unverified')
  await setup()
  await w.get('#chip-alignment').setValue('local-' + format)
  await w.get('#chip-reference').setValue('ref')
  await allow()
  await click('chip-preview')
  expect(disabled('chip-run')).toBe(true)
  await w.get('#chip-consent-b').setValue(true)
  await w.get('#chip-distinct').setValue(true)
  expect(disabled('chip-run')).toBe(false)
}
it.each(['bam', 'cram'] as const)('compares a chip directly to registered %s and exports the coverage limitations', async format => {
  await chooseReads(format)
  mocks.post.mockResolvedValueOnce(aligned(format))
  await click('chip-run')
  expect(mocks.post).toHaveBeenLastCalledWith('/api/v1/kinship/chip/compare', {
    left: { ...chip, token: sample.token }, alignment_id: 'local-' + format, reference_id: 'ref',
    consent_left: true, consent_right: true, distinct: true, minor: 'none', research_only: true,
  }, expect.any(AbortSignal))
  const report = w.get('#chip-report').text()
  expect(report).toContain(format.toUpperCase())
  expect(report).toContain('0/0')
  expect(report).not.toMatch(/private|fixture|VCF/)
  mocks.pdf.mockRejectedValueOnce(new Error('no canvas'))
  await click('chip-pdf')
  await vi.waitFor(() => expect(mocks.pdf).toHaveBeenCalledTimes(1))
  const payload = mocks.pdf.mock.calls[0][0]
  expect(payload.chromRows).toEqual([])
  expect(payload.method).toMatch(/MAPQ.*BQ.*10–250.*PL.*GQ/)
  expect(payload.notes[1]).toMatch(/1.+0\/0/)
  expect(JSON.stringify(payload)).not.toMatch(/private|fixture|local-|VCF/)
  await w.get('#chip-alignment').setValue('')
  expect(w.find('#chip-report').exists()).toBe(false)
  expect((w.get('#chip-consent-b').element as HTMLInputElement).checked).toBe(false)
})
it('stops a scan and rejects a late response after switching back to VCF', async () => {
  await chooseReads('bam')
  let resolve!: (x: ChipResult) => void
  mocks.post.mockReturnValueOnce(new Promise<ChipResult>(r => { resolve = r }))
  await click('chip-run')
  expect(w.get('[role=status]').text()).toMatch(/2 小时|2 hours/)
  await click('chip-stop')
  expect(mocks.post.mock.calls[1][2].aborted).toBe(true)
  await w.get('#chip-pair').setValue('wgs')
  resolve(aligned('bam'))
  await flushPromises()
  expect(w.find('#chip-report').exists()).toBe(false)
  expect(w.text()).not.toContain('private.bam')
  expect((w.get('#chip-vcf').element as HTMLSelectElement).value).toBe('')
  expect(disabled('chip-preview')).toBe(true)
})
it('rejects wrong source types and impossible coverage summaries', () => {
  const summary = (r: ChipResult) => chipSummary(r, sample, undefined, true, new Date(0), 'bam')
  const ok = aligned('bam')
  expect(summary(ok).notes[1]).toContain('0/0')
  expect(() => summary(result)).toThrow()
  expect(() => summary(aligned('cram'))).toThrow()
  expect(() => summary({ ...ok, alignment: { format: 'bam', uncovered: 2 } })).toThrow()
  expect(() => summary({ ...ok, wgs: { ...ok.wgs!, records: 7, filtered: 1 } })).toThrow()
  expect(() => chipSummary(ok, sample, undefined, true, new Date(0))).toThrow()
})
it('retains a list error across mode changes and still permits chip-only use', async () => {
  mocks.get.mockRejectedValueOnce(new Error('private'))
  const parent = mount(KinshipView, { global: options })
  await flushPromises()
  await parent.get('#kin-mode-chip').trigger('click')
  expect(parent.get('[role=alert]').text()).toMatch(/未能读取|Unable to list/)
  expect(parent.text()).not.toContain('private')
  await parent.get('#chip-pair').setValue('chip')
  expect(parent.find('[role=alert]').exists()).toBe(false)
  expect(parent.find('#chip-b-pick').exists()).toBe(true)
  parent.unmount()
})
it('switches formats without carrying selections or authorizations across modes', async () => {
  mocks.get.mockImplementation(async (p: string) => p.endsWith('/references')
    ? [{ id: 'ref', name: 'r', validation_status: 'verified' }]
    : { items: [{ id: 'a', format: 'vcf_gz', bgzf: true, exists: true, display_name: 'sample' }], total: 1 })
  const parent = mount(KinshipView, { global: options })
  await flushPromises()
  await parent.get('#kin-left').setValue('a')
  await parent.get('#kin-mode-chip').trigger('click')
  expect(parent.find('#kin-left').exists()).toBe(false)
  await parent.get('#chip-a-pick').trigger('click')
  await parent.get('#choose').trigger('click')
  await parent.get('#kin-mode-vcf').trigger('click')
  expect((parent.get('#kin-left').element as HTMLSelectElement).value).toBe('')
  await parent.get('#kin-mode-chip').trigger('click')
  expect(parent.text()).not.toContain('private.txt')
  parent.unmount()
})
