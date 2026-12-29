// SPDX-License-Identifier: AGPL-3.0-only
import { flushPromises, mount } from '@vue/test-utils'
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import ChipKinship from './ChipKinship.vue'
import KinshipView from '../views/KinshipView.vue'
import { i18n } from '../i18n'
import { chipSummary, verifyPreview, type ChipResult, type Preview } from './chipReport'
import { validProgress } from './useChipScan'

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
const base: ChipResult = {
  assembly: 'GRCh37', left: sample, right: null, incompatible: 1,
  wgs: { records: 7, eligible: 4, missing: 0, low_quality: 1, filtered: 1, unsupported: 1, unpaired: 1 },
  ...counts, represented: 1, per_chromosome: [{ chrom: 7, ...counts }],
}
const strict = { mode: 'strict', pair_candidates: 0, pair_used: 0, trio_candidates: 0, trio_used: 0 } as const
const accepted = { reference: 2, unfiltered: 0, unfiltered_candidates: 0 }
const result: ChipResult = { ...base, filter: strict, wgs_calls: accepted }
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
  vi.useRealTimers()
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
    allow_unfiltered: false,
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
it('displays the strict exclusion count and PDF share, then clears compatibility on chip change', async () => {
  await setup()
  await allow()
  await wgs()
  await click('chip-preview')
  expect((w.get('#chip-unfiltered').element as HTMLInputElement).checked).toBe(false)
  mocks.post.mockResolvedValueOnce({ ...result, filter: { ...strict, pair_candidates: 1 },
    wgs_calls: { ...accepted, unfiltered_candidates: 1 } })
  await click('chip-run')
  expect(w.get('#chip-report').text()).toMatch(/已排除 FILTER=\.|FILTER=\. records excluded/)
  expect(w.get('#chip-report').text()).toContain('0 / 3 (0%)')
  await w.get('#chip-unfiltered').setValue(true)
  expect(w.find('#chip-report').exists()).toBe(false)
  expect(disabled('chip-run')).toBe(true)
  await wgs()
  mocks.post.mockResolvedValueOnce({ ...result, filter: { ...strict, mode: 'compatibility', pair_candidates: 1, pair_used: 1 },
    wgs_calls: { ...accepted, unfiltered: 1, unfiltered_candidates: 1 } })
  await click('chip-run')
  expect(mocks.post.mock.calls[2][1]).toMatchObject({ allow_unfiltered: true })
  expect(w.get('#chip-report').text()).toContain('1 / 3 (33.3%)')
  mocks.pdf.mockRejectedValueOnce(new Error('no canvas'))
  await click('chip-pdf')
  await vi.waitFor(() => expect(mocks.pdf).toHaveBeenCalledTimes(1))
  expect(mocks.pdf.mock.calls[0][0].filtering.lines[1]).toContain('1 / 3 (33.3%)')
  await click('chip-a-pick', 'other')
  expect((w.get('#chip-unfiltered').element as HTMLInputElement).checked).toBe(false)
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
  mocks.post.mockResolvedValueOnce(sample).mockResolvedValueOnce(right).mockResolvedValueOnce({ ...base, right, wgs: null })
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
it('never presents a missing IBS0 in a variant-only VCF as zero', () => {
  const summary = (r: ChipResult) => chipSummary(r, sample, undefined, true, new Date(0))
  const row = result.per_chromosome[0]
  const none = { ibs0: 0, ibs1: result.ibs1, ibs2: result.ibs2 + result.ibs0 }
  const r: ChipResult = { ...result, ...none, per_chromosome: [{ ...row, ...none }, ...result.per_chromosome.slice(1)] }
  expect(summary(r).counts[1][1]).toBe('0')
  const limited = summary({ ...r, wgs_calls: { ...accepted, reference: 0, unfiltered_candidates: 1 } })
  expect(limited.counts[1][1]).toBe('—')
  expect(limited.warning).toContain('Almost no usable 0/0 records (ALT required) in B')
  expect(limited.filtering?.lines.join()).toContain('B 1')
  const complete = summary({ ...r, wgs_calls: accepted })
  expect(complete.counts[1][1]).toBe('0')
  expect(complete.warning).not.toContain('0/0')
  expect(() => summary({ ...r, wgs_calls: { ...accepted, reference: 5 } })).toThrow()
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
  return { ...base, alignment: { format, uncovered: 1 },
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
    checkpoint: false, run_id: expect.stringMatching(/^[a-f0-9]{32}$/),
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
  expect(mocks.post).toHaveBeenLastCalledWith('/api/v1/kinship/chip/control',
    { action: 'cancel', run_id: mocks.post.mock.calls[1][1].run_id }, expect.any(AbortSignal))
  expect(mocks.post.mock.calls[1][2].aborted).toBe(true)
  await w.get('#chip-pair').setValue('wgs')
  resolve(aligned('bam'))
  await flushPromises()
  expect(w.find('#chip-report').exists()).toBe(false)
  expect(w.text()).not.toContain('private.bam')
  expect((w.get('#chip-vcf').element as HTMLSelectElement).value).toBe('')
  expect(disabled('chip-preview')).toBe(true)
})
const progress = { phase: 'scanning', completed: 1, chromosomes: 2, chrom: 7, processed: 4, total: 6,
  resumed: 1, elapsed_seconds: 12, eta_seconds: 62 } as const
const stopped = { paused: true, completed: 1, chromosomes: 2 }
const control = '/api/v1/kinship/chip/control'

it('polls only this run, shows real byte and site progress, pauses then resumes under a new ID', async () => {
  await chooseReads('cram')
  await w.get('#chip-checkpoint').setValue(true)
  vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] })
  let resolve!: (x: typeof stopped) => void
  mocks.post.mockReturnValueOnce(new Promise<typeof stopped>(r => { resolve = r }))
    .mockResolvedValueOnce({ ...progress, phase: 'checking', check_bytes: 1024, checked_bytes: 512, eta_seconds: null })
    .mockResolvedValueOnce(progress)
    .mockRejectedValueOnce(new Error('private'))
    .mockResolvedValueOnce(progress)
    .mockResolvedValueOnce({ ...progress, phase: 'pausing' })
  await click('chip-run')
  const { run_id, checkpoint } = mocks.post.mock.calls[1][1]
  expect(checkpoint).toBe(true)
  expect(w.find('[role=progressbar]').exists()).toBe(false)
  await vi.advanceTimersByTimeAsync(1000)
  expect(mocks.post).toHaveBeenLastCalledWith(control, { run_id, action: 'status' }, expect.any(AbortSignal))
  expect(w.get('#chip-progress').text()).toContain('512 B / 1.0 KiB')
  expect(disabled('chip-pause')).toBe(true)
  expect(w.get('#chip-eta').text()).toBe('—')
  await vi.advanceTimersByTimeAsync(1000)
  expect(w.get('#chip-progress').text()).toContain('4 / 6')
  expect(w.get('#chip-eta').text()).toBe('01:02')
  await vi.advanceTimersByTimeAsync(1000)
  expect(w.get('#chip-progress [role=alert]').text()).not.toContain('private')
  expect(w.find('#chip-eta').exists()).toBe(false)
  await vi.advanceTimersByTimeAsync(1000)
  expect(disabled('chip-pause')).toBe(false)
  await click('chip-pause')
  expect(mocks.post).toHaveBeenLastCalledWith(control, { run_id, action: 'pause' }, expect.any(AbortSignal))
  expect(disabled('chip-run')).toBe(true)
  resolve(stopped)
  await flushPromises()
  expect(w.find('#chip-report').exists()).toBe(false)
  expect(w.get('#chip-progress').text()).toContain('1 / 2')
  expect(disabled('chip-checkpoint')).toBe(true)
  mocks.post.mockResolvedValueOnce(aligned('cram'))
  await click('chip-run')
  const resumed = mocks.post.mock.calls[7][1]
  expect(resumed.run_id).not.toBe(run_id)
  expect(resumed.checkpoint).toBe(true)
  expect(w.find('#chip-progress').exists()).toBe(false)
  expect(w.find('#chip-report').exists()).toBe(true)
  await vi.advanceTimersByTimeAsync(5000)
  expect(mocks.post).toHaveBeenCalledTimes(8)
})
it('deletes only the paused checkpoint after explicit confirmation and preserves it on failure', async () => {
  await chooseReads('bam')
  await w.get('#chip-checkpoint').setValue(true)
  mocks.post.mockResolvedValueOnce(stopped).mockRejectedValueOnce(new Error('private')).mockResolvedValueOnce({ discarded: true })
  await click('chip-run', 'chip-discard')
  expect(mocks.post).toHaveBeenCalledTimes(2)
  await click('chip-delete')
  expect(mocks.post).toHaveBeenLastCalledWith(control,
    { action: 'discard', run_id: mocks.post.mock.calls[1][1].run_id }, expect.any(AbortSignal))
  expect(w.get('[role=alert]').text()).not.toContain('private')
  await click('chip-discard', 'chip-delete')
  expect(w.find('#chip-progress').exists()).toBe(false)
})
it('requires confirmation for a service-wide purge and never sends file information', async () => {
  await chooseReads('bam')
  await click('chip-purge')
  expect(w.get('#chip-confirm-note').text()).toContain('NAS')
  expect(disabled('chip-run')).toBe(true)
  await click('chip-keep')
  expect(mocks.post).toHaveBeenCalledTimes(1)
  mocks.post.mockResolvedValueOnce({ deleted: 7 })
  await click('chip-purge', 'chip-delete')
  expect(mocks.post).toHaveBeenLastCalledWith(control, { action: 'purge' }, expect.any(AbortSignal))
  expect(w.text()).toMatch(/断点数 7|removed 7/)
})
it('aborts waiting and forgets the run without cancelling checkpoints on input changes', async () => {
  await chooseReads('bam')
  await w.get('#chip-checkpoint').setValue(true)
  mocks.post.mockReturnValueOnce(new Promise(() => {}))
  await click('chip-run')
  await w.get('#chip-reference').setValue('')
  expect(mocks.post.mock.calls[1][2].aborted).toBe(true)
  expect(w.find('#chip-progress').exists()).toBe(false)
  expect((w.get('#chip-checkpoint').element as HTMLInputElement).checked).toBe(false)
  expect(mocks.post).toHaveBeenCalledTimes(2)
})
it('waits for cancel acknowledgment before aborting and suppresses a racing comparison', async () => {
  await chooseReads('cram')
  let finish!: (data: ChipResult) => void
  let acknowledge!: (data: unknown) => void
  mocks.post.mockReturnValueOnce(new Promise<ChipResult>(resolve => { finish = resolve }))
    .mockReturnValueOnce(new Promise(resolve => { acknowledge = resolve }))
  await click('chip-run', 'chip-stop')
  const signal = mocks.post.mock.calls[1][2]
  expect(signal.aborted).toBe(false)
  expect(disabled('chip-stop')).toBe(true)
  finish(aligned('cram'))
  await flushPromises()
  expect(w.find('#chip-report').exists()).toBe(false)
  expect(disabled('chip-run')).toBe(true)
  acknowledge({ ...progress, phase: 'cancelling' })
  await flushPromises()
  expect(signal.aborted).toBe(true)
  expect(w.find('#chip-report').exists()).toBe(false)
  expect(disabled('chip-run')).toBe(false)
})
it('drops authorization and stops polling when the tab is hidden for navigation', async () => {
  await chooseReads('bam')
  await w.get('#chip-checkpoint').setValue(true)
  vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] })
  mocks.post.mockReturnValueOnce(new Promise(() => {})).mockReturnValueOnce(new Promise(() => {}))
  await click('chip-run')
  await vi.advanceTimersByTimeAsync(1000)
  window.dispatchEvent(new Event('pagehide'))
  await flushPromises()
  await vi.advanceTimersByTimeAsync(10000)
  expect(mocks.post).toHaveBeenCalledTimes(3)
  expect(mocks.post.mock.calls[1][2].aborted).toBe(true)
  expect(mocks.post.mock.calls[2][2].aborted).toBe(true)
  expect(w.find('#chip-progress').exists()).toBe(false)
  expect(w.find('#chip-checkpoint').exists()).toBe(false)
  expect(w.text()).not.toContain('private.bam')
})
it('rejects impossible progress replies', () => {
  expect(validProgress(progress)).toBe(true)
  expect(validProgress({ ...progress, chrom: 0 })).toBe(false)
  expect(validProgress({ ...progress, eta_seconds: -1 })).toBe(false)
  expect(validProgress({ ...progress, processed: 7 })).toBe(false)
  expect(validProgress({ ...progress, checked_bytes: 2, check_bytes: 1 })).toBe(false)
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
