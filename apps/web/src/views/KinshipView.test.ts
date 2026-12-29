// SPDX-License-Identifier: AGPL-3.0-only
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { createApp, nextTick } from 'vue'
import KinshipView from './KinshipView.vue'
import { summary } from '../components/KinshipReport'
import { i18n } from '../i18n'
import { fixedPair, parsePanel, template, type Model } from '../components/KinshipModel'
import { linkageTemplate, parseLinkage, type LinkageInput, type LinkageResult } from '../components/KinshipLinkage'
import { jointTemplate, parseJoint, type JointResult } from '../components/KinshipJoint'
import { pdf } from '../components/KinshipPdf'
import { PDFDocument } from 'pdf-lib'

const mocks = vi.hoisted(() => ({ post: vi.fn(), get: vi.fn(), offline: false }))
vi.mock('../stores/app', () => ({
  useApp: () => ({
    usage: {
      get offline() {
        return mocks.offline
      },
    },
  }),
}))
vi.mock('../api/client', () => ({ api: mocks, ApiError: class extends Error {} }))
const stats = { records: 7, eligible: 4, unsupported: 0, filtered: 1, low_quality: 1, missing: 1, unpaired: 1 }
const accepted = { reference: 2, unfiltered: 0, unfiltered_candidates: 0 }
const strict = { mode: 'strict', pair_candidates: 0, pair_used: 0, trio_candidates: 0, trio_used: 0 } as const
const pairs = { comparable: 3, ibs0: 1, ibs1: 1, ibs2: 1, trio_comparable: 0, mendel_errors: 0, known_ibs0: 0 }
const pair = {
  filter: strict,
  calls: [accepted, accepted],
  assembly: 'sandbox',
  chromosomes: 1,
  represented: 1,
  left: stats,
  right: stats,
  third: null,
  identical: false,
  ...pairs,
  per_chromosome: [{ chrom: 'chr1', ...pairs }],
}
const counts = { ...pairs, trio_comparable: 2, mendel_errors: 1, known_ibs0: 1 }
const trio = {
  ...pair,
  calls: [accepted, accepted, accepted],
  ...counts,
  third: { ...stats, unpaired: 2 },
  per_chromosome: [{ chrom: 'chr1', ...counts }],
}
const panel = { ...template, id: 'a'.repeat(64), sha256: 'a'.repeat(64), builtin: false }
const model: Model = {
  multiple_per_chromosome: false,
  ...panel,
  status: 'ok',
  expected: 2,
  complete: 2,
  log10_cpi: Math.log10(4),
  rows: panel.markers.map((m) => ({
    rsid: m.rsid,
    chrom: 'chr' + m.chromosome,
    pos: m.pos,
    alt_frequency: m.ac / m.an,
    numerator: 0.5,
    denominator: 0.25,
    pi: 2,
  })),
}
const panelData = {
  ...pair,
  model,
  chromosomes: 2,
  represented: 2,
  left: { ...stats, eligible: 2, records: 2, unpaired: 0, filtered: 0, low_quality: 0, missing: 0 },
  right: { ...stats, eligible: 2, records: 2, unpaired: 0, filtered: 0, low_quality: 0, missing: 0 },
  comparable: 2,
  ibs0: 0,
  ibs1: 2,
  ibs2: 0,
  per_chromosome: ['chr1', 'chr2'].map((chrom) => ({ ...pairs, chrom, ibs0: 0, ibs1: 1, ibs2: 0, comparable: 1 })),
}
const expanded = {
  ...panel,
  builtin: true,
  id: 'b'.repeat(64),
  sha256: 'b'.repeat(64),
  release: 'Expanded demo',
  assembly: 'GRCh38' as const,
  population: 'EAS',
  markers: panel.markers.map((m) => ({ ...m, chromosome: 1 })),
}
const expandedModel: Model = {
  ...model,
  ...expanded,
  multiple_per_chromosome: true,
  log10_cpi: null,
  status: 'individual_only',
  rows: model.rows.map((r) => ({ ...r, chrom: 'chr1' })),
}
const expandedData = {
  ...panelData,
  assembly: expanded.assembly,
  model: expandedModel,
  chromosomes: 1,
  represented: 1,
  per_chromosome: [{ ...panelData.per_chromosome[0], ibs1: 2, comparable: 2 }],
}
const gd110 = {
  ...expanded,
  release: '1000G Phase 3 · GD110 v1',
  markers: Array.from({ length: 110 }, (_, i) => ({
    ...expanded.markers[0],
    chromosome: 1 + Math.floor(i / 5),
    pos: 100 + i,
    rsid: 'rs' + (1000 + i),
  })),
}
const gd22 = {
  ...gd110,
  id: 'd'.repeat(64),
  sha256: 'd'.repeat(64),
  release: '1000G Phase 3 · GD22 v1',
  markers: gd110.markers.filter((_, i) => i % 5 === 2),
}
const fixed = fixedPair(gd110, [gd110, gd22])!
const subset = {
  release: gd22.release,
  sha256: gd22.sha256,
  excluded: 88,
  rsids: gd22.markers.map((m) => m.rsid),
  log10_cpi: 22 * Math.log10(2),
}
const gdModel: Model = {
  ...expandedModel,
  ...gd110,
  subset,
  expected: 110,
  complete: 110,
  rows: gd110.markers
    .map((m, i) => ({
      ...expandedModel.rows[0],
      rsid: m.rsid,
      chrom: 'chr' + m.chromosome,
      pos: m.pos,
      numerator: i % 5 === 2 ? 0.5 : 0.25,
      pi: i % 5 === 2 ? 2 : 1,
    }))
    .reverse(),
}
const gdReport = {
  ...expandedData,
  model: gdModel,
  chromosomes: 22,
  represented: 22,
  comparable: 110,
  ibs1: 110,
  left: { ...panelData.left, records: 110, eligible: 110 },
  right: { ...panelData.right, records: 110, eligible: 110 },
  per_chromosome: gd22.markers.map((m) => ({
    ...expandedData.per_chromosome[0],
    chrom: 'chr' + m.chromosome,
    comparable: 5,
    ibs1: 5,
  })),
}
const ldPanel = { ...gd110, population: 'CHB' }
const ldCore = { ...gd22, population: 'CHB' }
const ldPair = fixedPair(ldPanel, [ldPanel, ldCore])!
const ldInput: LinkageInput = {
  panel_sha256: ldPanel.sha256,
  population: ldPanel.population,
  rsids: [ldPanel.markers[0].rsid, ldPanel.markers[1].rsid],
  counts: [110, 40, 40, 10],
  source: 'private-test',
  release: 'private-v1',
  map_source: 'private-map',
  recombination: 0.05,
}
const ldResult: LinkageResult = {
  builtin: false,
  rsids: ldInput.rsids,
  n: 200,
  sha256: 'e'.repeat(64),
  d: -0.0125,
  d_prime: -0.2,
  r2: 1 / 225,
  recombination: 0.05,
  numerator: 0.15,
  denominator: 0.1,
  pi: 1.5,
}
const ldReport = { ...gdReport, model: { ...gdModel, population: ldPanel.population, linkage: ldResult } }
const jointInput = jointTemplate(ldPair)
jointInput.release = 'private-release'
jointInput.source = 'private-source'
jointInput.pairs.forEach((p) => {
  p.counts = [110, 40, 40, 10]
})
const jointStudy = { input: jointInput, archive: 'f'.repeat(64) }
const jointResult: JointResult = {
  builtin: false,
  sha256: 'a'.repeat(64),
  map_sha256: 'b'.repeat(64),
  log10_cpi: -5.5,
  markers: 110,
  chromosomes: 22,
  pairs: 88,
  n: 200,
  min_count: 10,
  max_r2: 1 / 225,
  max_theta: 0.45,
  min_theta: 0.01,
  by_chromosome: Array(22).fill(-0.25),
}
const jointReport = { ...gdReport, model: { ...gdModel, population: ldPanel.population, joint: jointResult } }
const sparseInput = structuredClone(jointInput)
sparseInput.pairs[0].counts = [100, 50, 50, 0]
const sparseStudy = { ...jointStudy, builtin: true, requiresRegularization: true, input: sparseInput }
const regularization = { k: 1, zero_pairs: 1, log10_cpi_k05: -5.625, log10_cpi_k2: -5.375 }
const sparseResult: JointResult = {
  ...jointResult,
  builtin: true,
  min_count: 0,
  max_r2: 1 / 9,
  regularization,
}
const sparseReport = { ...jointReport, model: { ...jointReport.model, joint: sparseResult } }
const mapInfo = {
  offline: false,
  supported: true,
  ready: false,
  sha256: jointStudy.archive,
  release: 'demo',
  source: 'private-map',
}
let app: ReturnType<typeof createApp>, host: HTMLDivElement
const el = (id: string) => host.querySelector<HTMLInputElement>('#kin-' + id)!
const change = (id: string, value: string) => {
  const input = el(id)
  input.value = value
  input.dispatchEvent(new Event('change'))
}
const click = async (...ids: string[]) => {
  for (const id of ids) {
    el(id).click()
    await nextTick()
  }
}
beforeEach(async () => {
  vi.resetAllMocks()
  mocks.offline = false
  const items = ['a', 'b', 'c'].map((id) => ({
    id,
    format: 'vcf_gz',
    bgzf: true,
    exists: true,
    display_name: 'private-' + id + '.vcf.gz',
  }))
  mocks.get.mockImplementation(async (path: string) =>
    path.endsWith('references')
      ? [
          { id: 'ref', name: 'private-ref', validation_status: 'verified' },
          { id: 'unverified', validation_status: 'pending' },
        ]
      : { items, total: 3 },
  )
  app = createApp(KinshipView).use(i18n)
  app.component('RouterLink', { template: '<span/>' })
  host = document.createElement('div')
  document.body.appendChild(host)
  app.mount(host)
  await vi.waitFor(() => expect(el('left')?.querySelector('[value="a"]')).toBeTruthy())
  change('left', 'a')
  change('right', 'b')
  change('reference', 'ref')
  await nextTick()
})
afterEach(() => {
  app.unmount()
  host.remove()
})
it('requires consent for all three people and lawful guardian authorization, then clears consent and results on change', async () => {
  expect(host.querySelector('[value="unverified"]')).toBeNull()
  expect(el('right').querySelector<HTMLOptionElement>('[value="a"]')?.disabled).toBe(true)
  change('third', 'c')
  await nextTick()
  await click('consent-a', 'consent-b', 'child', 'purpose', 'run')
  expect(mocks.post).not.toHaveBeenCalled()
  await click('guardian', 'run')
  expect(mocks.post).not.toHaveBeenCalled()
  mocks.post.mockResolvedValueOnce(trio)
  await click('consent-c', 'run')
  await vi.waitFor(() => expect(el('report')).toBeTruthy())
  expect(mocks.post).toHaveBeenCalledExactlyOnceWith(
    '/api/v1/kinship',
    {
      left_id: 'a',
      allow_unfiltered: false,
      right_id: 'b',
      third_id: 'c',
      reference_id: 'ref',
      consent_left: true,
      consent_right: true,
      consent_third: true,
      research_only: true,
      minor: 'authorized',
    },
    expect.any(AbortSignal),
  )
  expect(el('report').textContent).not.toContain('private-')
  expect(el('report').textContent).toContain('ISFG')
  expect(el('pdf').disabled).toBe(false)
  change('third', '')
  await nextTick()
  expect(el('report')).toBeNull()
  expect(el('consent-a').checked).toBe(false)
  expect(el('run').disabled).toBe(true)
})
it('uses compatibility only by explicit choice, resets on sample change and excludes models', async () => {
  expect(el('unfiltered').checked).toBe(false)
  const dot = { ...accepted, unfiltered: 1, unfiltered_candidates: 1 }
  mocks.post.mockResolvedValueOnce({
    ...pair, calls: [dot, dot],
    filter: { ...strict, mode: 'compatibility', pair_candidates: 1, pair_used: 1 },
  })
  await click('unfiltered')
  expect(el('model').disabled).toBe(true)
  await click('consent-a', 'consent-b', 'adult', 'purpose', 'run')
  await vi.waitFor(() => expect(el('report')).toBeTruthy())
  expect(mocks.post.mock.calls[0][1]).toMatchObject({ allow_unfiltered: true })
  expect(el('report').textContent).toContain('1 / 3 (33.3%)')
  change('third', 'c')
  await nextTick()
  expect(el('unfiltered').checked).toBe(false)
  expect(el('report')).toBeNull()
  mocks.post.mockResolvedValueOnce([])
  await click('model')
  expect(el('unfiltered').disabled).toBe(true)
})
it('rejects a legacy comparison without the requested filtering policy', async () => {
  mocks.post.mockResolvedValueOnce({ ...pair, filter: undefined })
  await click('consent-a', 'consent-b', 'adult', 'purpose', 'run')
  await vi.waitFor(() => expect(host.textContent).toMatch(/无法核实 VCF 过滤策略|Could not verify VCF filtering/))
  expect(el('report')).toBeNull()
})
it('uses the pair and trio denominators separately and fails closed on impossible summaries', () => {
  const dot = { ...accepted, unfiltered: 1, unfiltered_candidates: 1 }
  const filter = { mode: 'compatibility' as const, pair_candidates: 1, pair_used: 1, trio_candidates: 2, trio_used: 2 }
  const data = { ...trio, calls: [dot, dot, dot], filter }
  const date = new Date(0)
  const report = summary(data, true, date, undefined, undefined, undefined, true)
  expect(report.filtering?.lines.join(' ')).toContain('A 1 · B 1 · C 1')
  expect(report.filtering?.lines[1]).toContain('1 / 3 (33.3%)')
  expect(report.filtering?.lines[2]).toContain('2 / 2 (100%)')
  expect(() => summary(data, true, date)).toThrow()
  expect(() => summary({ ...data, filter: { ...filter, trio_used: 1 } }, true, date, undefined, undefined, undefined, true)).toThrow()
  expect(() => summary({ ...panelData, filter: { ...strict, mode: 'compatibility' } }, true, date, undefined, undefined, undefined, true)).toThrow()
  const excluded = summary({ ...trio, calls: [accepted, accepted, { ...accepted, unfiltered_candidates: 1 }],
    filter: { ...strict, trio_candidates: 1 } }, true, date)
  expect(excluded.filtering?.lines[2]).toContain('1 · Used 0 / 2 (0%)')
  expect(excluded.filtering?.hint).toContain('compatibility mode')
})
it('drops stale pair results after clearing while pending and prevents duplicate submissions', async () => {
  let resolve!: (value: unknown) => void
  mocks.post.mockReturnValueOnce(
    new Promise((r) => {
      resolve = r
    }),
  )
  await click('consent-a', 'consent-b', 'adult', 'purpose', 'run', 'run')
  expect(mocks.post).toHaveBeenCalledTimes(1)
  await click('clear')
  expect(mocks.post.mock.calls[0][2].aborted).toBe(true)
  resolve(pair)
  await nextTick()
  await nextTick()
  expect(el('report')).toBeNull()
  expect(el('left').value).toBe('')
})
it('warns on empty or identical samples, omits unobserved sharing metrics, and restricts the PDF data to controlled labels and counts', () => {
  const date = new Date()
  const empty = { ...stats, unpaired: stats.eligible }
  const none = summary(
    {
      ...pair,
      comparable: 0,
      ibs0: 0,
      ibs1: 0,
      ibs2: 0,
      left: empty,
      right: empty,
      represented: 0,
      per_chromosome: [{ ...pairs, comparable: 0, ibs0: 0, chrom: '1' }],
    },
    true,
    date,
  )
  expect(none.counts).toHaveLength(1)
  expect(none.filtering.lines[1]).toContain('0 / 0 (—)')
  expect(none.warning).toContain('No comparable')
  expect(
    summary(
      { ...pair, ibs0: 0, ibs1: 0, ibs2: 3, identical: true, per_chromosome: [{ ...pairs, ibs0: 0, chrom: '1' }] },
      true,
      date,
    ).warning,
  ).toContain('duplicate')
  expect(() => summary({ ...pair, assembly: 'private-id' }, false, date)).toThrow()
  expect(() => summary({ ...pair, per_chromosome: [{ ...pairs, chrom: 'private-id' }] }, true, date)).toThrow()
  expect(() => summary({ ...pair, ibs0: 0 }, false, date)).toThrow()
})

it('marks IBS0 as unknown when a file lists only variants, and keeps observed mismatches', () => {
  const date = new Date(0)
  const all = { ...accepted, reference: 4 }
  const none = { ...accepted, reference: 0, unfiltered_candidates: 1 }
  const zero = { ibs0: 0, ibs1: 1, ibs2: 2 }
  const same = { ...pair, ...zero, per_chromosome: [{ ...pair.per_chromosome[0], ...zero }] }
  expect(summary(same, true, date).counts[1][1]).toBe('0')
  expect(summary({ ...same, calls: [all, all] }, true, date).counts[1][1]).toBe('0')
  const limited = summary({ ...same, calls: [none, all] }, true, date)
  expect(limited.counts[1][1]).toBe('—')
  expect(limited.chromRows[0][2]).toBe('—')
  expect(limited.warning).toContain('Almost no usable 0/0 records (ALT required) in A. ')
  expect(limited.filtering?.lines.join()).toContain('A 1 · B 0')
  expect(summary({ ...pair, calls: [none, none] }, true, date).counts[1][1]).toBe('1')
  // C only affects the A/C column and the inheritance check.
  const clean = { trio_comparable: 2, mendel_errors: 0, known_ibs0: 0 }
  const three = summary(
    {
      ...trio,
      ...zero,
      ...clean,
      calls: [all, all, none],
      per_chromosome: [{ ...trio.per_chromosome[0], ...zero, ...clean }],
    },
    true,
    date,
  )
  expect(three.counts[1][1]).toBe('0')
  expect(three.trioCounts[2][1]).toBe('—')
  expect(three.warning).not.toContain('0/0')
  expect(three.trioWarning).toContain('in C Mendel errors are missed. Zero does not show consistency')
  const errors = summary({ ...trio, calls: [none, all, none] }, true, date).trioWarning
  expect(errors).toContain('Mendel errors observed, understated without 0/0 records in A, C')
  // Every marker of the panel was called, so having no 0/0 is a finding.
  const eligible = [panelData.left, panelData.right].map(() => ({ ...accepted, reference: 0 }))
  const full = summary({ ...panelData, calls: eligible }, true, date)
  expect(full.warning).not.toContain('0/0')
  expect(full.counts[1][1]).not.toBe('—')
  const partial = { ...model, complete: 1, status: 'missing' as const, rows: [], log10_cpi: null }
  expect(summary({ ...panelData, model: partial, calls: eligible }, true, date).warning).toContain('usable 0/0')
  expect(() => summary({ ...pair, calls: [all] }, true, date)).toThrow()
  expect(() => summary({ ...pair, calls: [all, { ...accepted, reference: 5 }] }, true, date)).toThrow()
})
it('renders two PDF pages for a full 22-autosome trio without exposing private identifiers', async () => {
  const fake = {
    scale: vi.fn(),
    fillRect: vi.fn(),
    fillText: vi.fn(),
    measureText(text: string) {
      return { width: [...text].reduce((n, c) => n + (c.charCodeAt(0) > 127 ? 11 : 6), 0) }
    },
  }
  const source = vi
    .spyOn(HTMLCanvasElement.prototype, 'getContext')
    .mockReturnValue(fake as unknown as CanvasRenderingContext2D)
  const png = vi
    .spyOn(HTMLCanvasElement.prototype, 'toDataURL')
    .mockReturnValue(
      'data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=',
    )
  try {
    for (const english of [true, false])
      for (const mode of ['single', 'multi', 'none', 'gd110', 'linkage', 'joint', 'sparse', 'compatibility']) {
        const compatible = mode === 'compatibility'
        const enabled = mode !== 'none' && !compatible
        fake.fillText.mockClear()
        const data = summary(
          mode === 'sparse'
            ? sparseReport
            : mode === 'joint'
              ? jointReport
              : mode === 'linkage'
                ? ldReport
                : mode === 'gd110'
                  ? gdReport
                  : mode === 'multi'
                    ? expandedData
                    : enabled
                      ? panelData
                      : {
                          ...trio,
                          ...(compatible ? {
                            filter: { mode: 'compatibility' as const, pair_candidates: 1, pair_used: 1, trio_candidates: 1, trio_used: 1 },
                            calls: [{ ...accepted, unfiltered: 1, unfiltered_candidates: 1 }, accepted, accepted],
                          } : {}),
                          chromosomes: 22,
                          per_chromosome: [
                            ...trio.per_chromosome,
                            ...Array.from({ length: 21 }, (_, index) => ({
                              chrom: String(index + 2),
                              comparable: 0,
                              ibs0: 0,
                              trio_comparable: 0,
                              mendel_errors: 0,
                              known_ibs0: 0,
                            })),
                          ],
                        },
          english,
          new Date(),
          mode === 'sparse' || mode === 'joint' || mode === 'linkage'
            ? ldPair
            : mode === 'gd110'
              ? fixed
              : undefined,
          mode === 'linkage' ? ldInput : undefined,
          mode === 'sparse' ? sparseStudy : mode === 'joint' ? jointStudy : undefined,
          compatible,
        )
        const blob = await pdf(data)
        const doc = await PDFDocument.load(
          new Uint8Array(
            await new Promise<ArrayBuffer>((resolve, reject) => {
              const reader = new FileReader()
              reader.onload = () => resolve(reader.result as ArrayBuffer)
              reader.onerror = () => reject(reader.error)
              reader.readAsArrayBuffer(blob)
            }),
          ),
        )
        expect(doc.getPageCount()).toBe(mode === 'sparse' ? 4 : mode === 'joint' || mode === 'linkage' ? 3 : 2)
        expect(fake.fillText.mock.calls.map((c) => c[0]).join('')).not.toContain('private-')
        expect(fake.fillText.mock.calls.some((c) => c[0].includes('ISFG'))).toBe(true)
        const page = fake.fillText.mock.calls.map((c) => c[0]).join(' ')
        expect(page).toContain(compatible ? 'FILTER=.' : 'FILTER=PASS')
        if (compatible) {
          expect(page).toContain('1 / 3 (33.3%)')
          expect(page).toContain('1 / 2 (50%)')
        }
        expect(page).toContain('A + B · ')
        if (!enabled) expect(page).toContain('A + B + C · ')
        expect(page.includes('Panel SHA-256')).toBe(enabled)
        if (enabled) {
          if (mode === 'sparse') {
            expect(page).toContain('3.16228 × 10^-6')
            expect(page).toContain(english ? 'Sensitivity to zero counts' : '零计数敏感性分析')
            expect(page).toContain('k = 0.5 · log10(CPI) -5.625')
            expect(page).toContain('k = 2 · log10(CPI) -5.375')
            expect(page.match(/chr[0-9]+ -0.25/g)).toHaveLength(22)
            expect(page).toContain('GD22 CPI')
            expect(page).not.toContain(ldInput.rsids[0])
          } else if (mode === 'joint') {
            expect(page).toContain('GD110 log10(CPI)')
            expect(page).toContain('GD22 CPI')
            expect(page).toContain(english ? 'First-order approximation' : '一阶近似')
            expect(page).toContain('cM SHA-256')
            expect(page).toContain('ZIP SHA-256')
            expect(page).not.toContain(ldPanel.population)
            expect(page).not.toContain(ldInput.rsids[0])
          } else if (mode === 'linkage') {
            expect(page).toContain('LD SHA-256')
            expect(page).toContain(english ? 'Joint PI' : '两位点联合 PI')
            expect(page).toContain('GD22 CPI')
            expect(page).not.toContain(ldPanel.population)
            expect(page).not.toContain(ldInput.rsids[0])
          } else if (mode === 'gd110') {
            expect(page).toContain('GD22 CPI')
            expect(page).toContain('GD22 SHA-256')
            expect(page).toContain('88')
            expect(page).not.toContain(gd22.markers[0].rsid)
            expect(page).not.toContain(gd110.population)
          } else if (mode === 'multi') {
            expect(page).not.toContain('log10(CPI)')
            expect(page).toContain(english ? 'Independence is unverified' : '独立性未经验证')
            expect(page).not.toContain(expanded.population)
          } else expect(page).toContain('log10(CPI)')
          expect(page).not.toContain('A/B IBS0')
          expect(page).not.toContain(panel.markers[0].rsid)
          expect(page).not.toContain(panel.population)
          expect(page).not.toContain(panel.release)
          expect(page).not.toContain(panel.source)
        }
        expect(fake.fillText.mock.calls.every((c) => c[2] === 812 || c[2] < 791)).toBe(true)
      }
  } finally {
    source.mockRestore()
    png.mockRestore()
  }
})

it('requires explicit panel choice, model assumptions and population consent and clears state on a panel change', async () => {
  mocks.post.mockResolvedValueOnce([panel])
  await click('model')
  await vi.waitFor(() => expect(el('panel')?.querySelector('option[value="' + panel.id + '"]')).toBeTruthy())
  expect(el('panel').value).toBe('')
  change('panel', panel.id)
  await nextTick()
  await click('consent-a', 'consent-b', 'adult', 'purpose', 'run')
  expect(el('run').disabled).toBe(true)
  await click('model-consent', 'run')
  expect(mocks.post).toHaveBeenCalledTimes(1)
  mocks.post.mockResolvedValueOnce(panelData)
  await click('population-consent', 'run')
  await vi.waitFor(() => expect(el('index')).toBeTruthy())
  expect(mocks.post).toHaveBeenLastCalledWith(
    '/api/v1/kinship',
    expect.objectContaining({ panel_id: panel.id, confirm_model: true }),
    expect.any(AbortSignal),
  )
  expect(el('index').textContent).toContain('log10(CPI)')
  change('panel', '')
  await nextTick()
  expect(el('report')).toBeNull()
  expect(el('run').disabled).toBe(true)
  expect(el('model-consent').checked).toBe(false)
})
it('rejects unsupported inputs and inconsistent likelihoods and withholds failed calculations', () => {
  expect(parsePanel(JSON.stringify(template))).toEqual(template)
  for (const p of [
    { ...template, name: 'private' },
    { ...template, markers: [...template.markers, template.markers[0]] },
    { ...template, markers: [{ ...template.markers[0], sample: 'private' }] },
    { ...template, markers: [{ ...template.markers[0], ac: 0 }] },
  ]) {
    expect(() => parsePanel(JSON.stringify(p))).toThrow()
  }
  expect(() => summary({ ...panelData, model: { ...model, log10_cpi: 100 } }, false, new Date())).toThrow()
  expect(() => summary({ ...panelData, model: { ...model, status: 'missing' } }, true, new Date())).toThrow()
  const failed = summary(
    { ...panelData, model: { ...model, complete: 1, status: 'missing', rows: [], log10_cpi: null } },
    true,
    new Date(),
  )
  expect(failed.model?.metrics).toHaveLength(0)
  expect(failed.model?.badge).toContain('withheld')
  expect(failed.model?.rows).toHaveLength(0)
})

it('requires explicit license confirmation before storing a local panel and confirmation before deleting it', async () => {
  mocks.post.mockResolvedValueOnce([])
  await click('model')
  await vi.waitFor(() => expect(el('add').closest('fieldset')?.disabled).toBe(false))
  await click('add')
  const file = el('import-file')
  expect(file).toBeTruthy()
  Object.defineProperty(file, 'files', {
    value: [{ name: 'local-fixture.json', size: 433, text: async () => JSON.stringify(template) }],
  })
  file.dispatchEvent(new Event('change'))
  await vi.waitFor(() => expect(el('import')?.disabled).toBe(true))
  expect(mocks.post).toHaveBeenCalledTimes(1)
  mocks.post.mockResolvedValueOnce(panel)
  await click('licensed', 'import')
  await vi.waitFor(() => expect(el('panel').querySelector('option[value="' + panel.id + '"]')).toBeTruthy())
  expect(el('panel').value).toBe('')
  change('panel', panel.id)
  await nextTick()
  await vi.waitFor(() => expect(el('remove')).toBeTruthy())
  expect(mocks.post).toHaveBeenLastCalledWith('/api/v1/frequencies', {
    action: 'import',
    panel: template,
    licensed: true,
  })
  await click('remove')
  expect(mocks.post).toHaveBeenCalledTimes(2)
  await click('remove-confirm')
  expect(mocks.post).toHaveBeenLastCalledWith('/api/v1/frequencies', { action: 'delete', id: panel.id })
  expect(el('panel').value).toBe('')
  expect(el('run').disabled).toBe(true)
})

it('filters release, build and cohort without automatic selection and limits expanded panels to individual PI', async () => {
  const original = { ...panel, builtin: true, release: 'GD21', population: 'CHB', assembly: 'GRCh38' }
  const other = { ...expanded, id: 'c'.repeat(64), sha256: 'c'.repeat(64), assembly: 'GRCh37' }
  mocks.post.mockResolvedValueOnce([original, expanded, other])
  await click('model')
  const ids = () => [...el('panel').querySelectorAll('option')].map((opt) => opt.value)
  await vi.waitFor(() => expect(ids()).toHaveLength(4))
  change('version-filter', expanded.release)
  await nextTick()
  expect(ids()).toEqual(['', expanded.id, other.id])
  change('build-filter', expanded.assembly)
  await nextTick()
  expect(ids()).toEqual(['', expanded.id])
  expect(el('panel').value).toBe('')
  change('panel', expanded.id)
  await nextTick()
  expect(host.textContent).toMatch(/超组|Superpopulations/)
  await click('consent-a', 'consent-b', 'adult', 'purpose', 'population-consent', 'model-consent')
  mocks.post.mockResolvedValueOnce(expandedData)
  await click('run')
  await vi.waitFor(() => expect(el('index')).toBeTruthy())
  expect(el('index').textContent).not.toContain('log10(CPI)')
  expect(el('index').textContent).toContain(expanded.markers[0].rsid)
  expect(el('index').textContent).toMatch(/独立性未经验证|Independence is unverified/)
  change('group-filter', 'cohort')
  await nextTick()
  expect(el('index')).toBeNull()
  expect(ids()).toEqual([''])
  expect(el('run').disabled).toBe(true)
  expect(el('model-consent').checked).toBe(false)
  change('version-filter', '')
  await nextTick()
  expect(ids()).toEqual(['', original.id])
  expect(el('panel').value).toBe('')
})
it('rejects combined output or duplicate loci on a repeated chromosome and keeps imports limited to one marker per chromosome', () => {
  for (const wrong of [
    { ...expandedModel, log10_cpi: Math.log10(4) },
    { ...expandedModel, status: 'ok' as const, log10_cpi: Math.log10(4) },
    { ...expandedModel, multiple_per_chromosome: false },
    { ...expandedModel, rows: expandedModel.rows.map((row) => ({ ...row, pos: 101 })) },
  ]) {
    expect(() => summary({ ...expandedData, model: wrong }, true, new Date())).toThrow()
  }
  const withheld = summary(
    { ...expandedData, model: { ...expandedModel, status: 'missing', complete: 1, rows: [] } },
    true,
    new Date(),
  )
  expect(withheld.model?.metrics).toHaveLength(0)
  expect(withheld.model?.rows).toHaveLength(0)
  expect(() => parsePanel(JSON.stringify({ ...template, markers: expanded.markers }))).toThrow()
})

it('accepts 128 preselected markers without any log calculation and rejects larger panels', () => {
  const full = (n: number) => {
    const source = { ...expandedData.left, records: n, eligible: n }
    return {
      ...expandedData,
      left: source,
      right: source,
      comparable: n,
      ibs1: n,
      per_chromosome: [{ ...expandedData.per_chromosome[0], comparable: n, ibs1: n }],
      model: {
        ...expandedModel,
        complete: n,
        expected: n,
        rows: Array.from({ length: n }, (_, i) => ({
          ...expandedModel.rows[0],
          rsid: 'rs' + (i + 1),
          pos: i + 1,
        })),
      },
    }
  }
  const log = vi.spyOn(Math, 'log10')
  try {
    const report = summary(full(128), true, new Date())
    expect(report.model?.rows).toHaveLength(128)
    expect(report.model?.metrics).toHaveLength(0)
    expect(() => summary(full(129), true, new Date())).toThrow()
    expect(log).not.toHaveBeenCalled()
  } finally {
    log.mockRestore()
  }
})

it('resolves the fixed subset before consent, with no post hoc selection from 110 PI values', async () => {
  mocks.post.mockResolvedValueOnce([gd110, gd22])
  await click('model')
  await vi.waitFor(() => expect(el('panel').querySelector('option[value="' + gd110.id + '"]')).toBeTruthy())
  change('panel', gd110.id)
  await nextTick()
  expect(el('subset-info').textContent).toContain('GD22')
  await click('consent-a', 'consent-b', 'adult', 'purpose', 'population-consent', 'model-consent')
  mocks.post.mockResolvedValueOnce(gdReport)
  await click('run')
  await vi.waitFor(() => expect(el('subset-hash')?.textContent).toContain(gd22.sha256))
  expect(el('index').textContent).toContain('GD22 CPI')
  const included = [...el('index').querySelectorAll('tbody tr')].filter((tr) =>
    /^(Included|计入)$/.test(tr.lastElementChild?.textContent?.trim() ?? ''),
  )
  expect(included).toHaveLength(22)
})
it('verifies population, version, membership and count data of the GD22 library, and recomputes only the fixed terms', () => {
  for (const altered of [
    { ...gd22, builtin: false },
    { ...gd22, assembly: 'GRCh37' as const },
    { ...gd22, population: 'AFR' },
    { ...gd22, release: 'later' },
    { ...gd22, sha256: 'f'.repeat(64) },
    { ...gd22, markers: gd22.markers.map((m) => ({ ...m, ac: m.ac + 1 })) },
    { ...gd22, markers: gd22.markers.map((m) => ({ ...m, alt: 'T' })) },
  ])
    expect(() => fixedPair(gd110, [altered])).toThrow()
  const log = vi.spyOn(Math, 'log10')
  try {
    const report = summary(gdReport, true, new Date(), fixed)
    expect(log).toHaveBeenCalledTimes(22)
    expect(report.model?.metrics[0]).toEqual(['GD22 CPI', '4194300'])
    expect(report.model?.rows.filter((row) => row[row.length - 1] === 'Included')).toHaveLength(22)
  } finally {
    log.mockRestore()
  }
})
it('withholds GD22 with identical profiles and rejects substituted or premature totals', () => {
  const run = (m: Model) => summary({ ...gdReport, model: m }, true, new Date(), fixed)
  expect(() => summary(gdReport, true, new Date())).toThrow()
  for (const wrong of [
    { ...subset, sha256: gd110.sha256 },
    { ...subset, excluded: 87 },
    { ...subset, release: 'v2' },
    { ...subset, rsids: [...subset.rsids].reverse() },
    { ...subset, rsids: gd110.markers.slice(0, 22).map((m) => m.rsid) },
    { ...subset, log10_cpi: subset.log10_cpi + 1 },
  ])
    expect(() => run({ ...gdModel, subset: wrong })).toThrow()
  expect(() => run({ ...gdModel, complete: 109, status: 'missing', rows: [] })).toThrow()
  expect(() => run({ ...gdModel, rows: gdModel.rows.map((r) => ({ ...r, alt_frequency: 0.24 })) })).toThrow()
  expect(() => run({ ...gdModel, subset: undefined })).toThrow()
  const withheld = run({ ...gdModel, subset: undefined, subset_status: 'identical' })
  expect(withheld.model?.metrics).toHaveLength(0)
  expect(withheld.model?.badge).toContain('withheld')
  expect(
    run({ ...gdModel, subset: undefined, complete: 109, status: 'missing', rows: [] }).model?.metrics,
  ).toHaveLength(0)
})

it('only enables linkage for a single cohort after validated aggregate input and separate authorization', async () => {
  mocks.post.mockResolvedValueOnce([gd110, gd22])
  await click('model')
  await vi.waitFor(() => expect(el('panel').querySelector('option[value="' + gd110.id + '"]')).toBeTruthy())
  change('panel', gd110.id)
  await nextTick()
  expect(el('ld')).toBeNull()
  await click('model')
  mocks.post.mockResolvedValueOnce([ldPanel, ldCore])
  await click('model')
  await vi.waitFor(() => expect(el('panel').querySelector('option[value="' + ldPanel.id + '"]')).toBeTruthy())
  change('panel', ldPanel.id)
  await nextTick()
  await click('ld')
  expect(el('ld-consent').disabled).toBe(true)
  const file = el('ld-file')
  Object.defineProperty(file, 'files', {
    value: [{ name: 'private-input.json', size: 700, text: async () => JSON.stringify(ldInput) }],
  })
  file.dispatchEvent(new Event('change'))
  await vi.waitFor(() => expect(el('ld-consent').disabled).toBe(false))
  await click('consent-a', 'consent-b', 'adult', 'purpose', 'population-consent', 'model-consent', 'run')
  expect(mocks.post).toHaveBeenCalledTimes(2)
  mocks.post.mockResolvedValueOnce(ldReport)
  await click('ld-consent', 'run')
  await vi.waitFor(() => expect(el('ld-report')).toBeTruthy())
  expect(mocks.post).toHaveBeenLastCalledWith(
    '/api/v1/kinship',
    expect.objectContaining({ linkage: ldInput, confirm_linkage: true }),
    expect.any(AbortSignal),
  )
  expect(el('ld-report').textContent).toContain('1.5')
  expect(el('report').textContent).not.toContain('private-')
  await vi.waitFor(() => expect(el('ld').disabled).toBe(false))
  await click('ld')
  expect(el('ld-report')).toBeNull()
  expect(el('run').disabled).toBe(true)
})
it('rejects placeholder data, pooled groups, mismatched counts, unsupported markers and unlicensed payload fields', () => {
  const parse = (x: unknown) => parseLinkage(JSON.stringify(x), ldPair)
  expect(parse(ldInput)).toEqual(ldInput)
  expect(() => parse(linkageTemplate(ldPair))).toThrow()
  expect(() => linkageTemplate(fixed)).toThrow()
  for (const patch of [
    { counts: [110, 41, 39, 10] },
    { counts: [100, 50, 50, 0] },
    { population: 'AFR' },
    { panel_sha256: 'a'.repeat(64) },
    { rsids: [...ldInput.rsids].reverse() },
    { rsids: [ldInput.rsids[0], ldPanel.markers[5].rsid] },
    { source: '' },
    { recombination: 0.50001 },
    { recombination: -0.1 },
    { sample: 'private' },
  ])
    expect(() => parse({ ...ldInput, ...patch })).toThrow()
})
it('checks linkage metrics, only with full-panel and subset QC, and never changes the GD22 total', () => {
  const joint = summary(ldReport, true, new Date(), ldPair, ldInput)
  expect(joint.model?.metrics).toEqual(summary(gdReport, true, new Date(), fixed).model?.metrics)
  expect(joint.linkage?.metrics[0]).toEqual(['Joint PI', '1.5'])
  expect(() => summary(ldReport, true, new Date(), ldPair)).toThrow()
  for (const patch of [
    { sha256: 'private' },
    { n: 201 },
    { d: 0 },
    { d_prime: 0.2 },
    { r2: 0 },
    { pi: 1.6 },
    { recombination: 0.1 },
  ]) {
    const unsafe = { ...ldReport, model: { ...ldReport.model, linkage: { ...ldResult, ...patch } } }
    expect(() => summary(unsafe, true, new Date(), ldPair, ldInput)).toThrow()
  }
  const fail = { ...ldReport.model, subset: undefined, subset_status: 'identical' as const }
  expect(() => summary({ ...ldReport, model: fail }, true, new Date(), ldPair, ldInput)).toThrow()
  expect(
    summary({ ...ldReport, model: { ...fail, linkage: undefined } }, true, new Date(), ldPair, ldInput).linkage
      ?.metrics,
  ).toEqual([])
})

async function chooseJoint(status = mapInfo) {
  mocks.post.mockResolvedValueOnce([ldPanel, ldCore])
  await click('model')
  await vi.waitFor(() => expect(el('panel').querySelector('option[value="' + ldPanel.id + '"]')).toBeTruthy())
  change('panel', ldPanel.id)
  await nextTick()
  expect(el('joint').checked).toBe(false)
  expect(mocks.post).toHaveBeenCalledTimes(1)
  mocks.post.mockResolvedValueOnce(status)
  await click('joint')
  await vi.waitFor(() => expect(el('map-check').disabled).toBe(false))
  expect(el('ld').disabled).toBe(true)
  expect(mocks.post).toHaveBeenLastCalledWith(
    '/api/v1/recombination',
    { action: 'status', assembly: ldPanel.assembly },
    expect.any(AbortSignal),
  )
}
it('downloads the public map only by request and requires separate full-model consent', async () => {
  await chooseJoint()
  mocks.post.mockResolvedValueOnce({ ...mapInfo, ready: true })
  await click('map-download')
  await vi.waitFor(() => expect(el('map-ready')).toBeTruthy())
  expect(mocks.post).toHaveBeenLastCalledWith(
    '/api/v1/recombination',
    { action: 'download', assembly: ldPanel.assembly },
    expect.any(AbortSignal),
  )
  expect(el('joint-consent').disabled).toBe(true)
  const input = el('joint-file')
  Object.defineProperty(input, 'files', {
    value: [{ name: 'private.json', size: 15000, text: async () => JSON.stringify(jointInput) }],
  })
  input.dispatchEvent(new Event('change'))
  await vi.waitFor(() => expect(el('joint-consent').disabled).toBe(false))
  await click('consent-a', 'consent-b', 'adult', 'purpose', 'population-consent', 'model-consent', 'run')
  expect(mocks.post).toHaveBeenCalledTimes(3)
  mocks.post.mockResolvedValueOnce(jointReport)
  await click('joint-consent', 'run')
  await vi.waitFor(() => expect(el('joint-report')).toBeTruthy())
  expect(mocks.post).toHaveBeenLastCalledWith(
    '/api/v1/kinship',
    expect.objectContaining({ confirm_joint: true, joint: jointInput }),
    expect.any(AbortSignal),
  )
  expect(mocks.post.mock.lastCall?.[1]).not.toHaveProperty('confirm_regularization')
  expect(el('regularization-consent')).toBeNull()
  expect(el('sensitivity')).toBeNull()
  expect(el('joint-report').textContent).toContain('-5.5')
  expect(el('index').textContent).toContain('GD22 CPI')
  expect(el('report').textContent).not.toContain('private')
  await vi.waitFor(() => expect(el('joint').disabled).toBe(false))
  await click('joint')
  expect(el('joint-report')).toBeNull()
  expect(el('ld').disabled).toBe(false)
})
it.each([true, false])('blocks downloads when either offline signal is set (app offline %s)', async (offline) => {
  mocks.offline = offline
  await chooseJoint({ ...mapInfo, offline: !offline })
  expect(el('map-download').disabled).toBe(true)
  await click('map-download')
  expect(mocks.post).toHaveBeenCalledTimes(2)
})
it('refuses empty templates, duplicate or reordered edges, invalid cohort, missing origin or wrong marginal counts', () => {
  expect(() => jointTemplate(fixed)).toThrow()
  const parse = (x: unknown) => parseJoint(JSON.stringify(x), ldPair)
  expect(parse(jointInput).input).toEqual(jointInput)
  expect(() => parse(jointTemplate(ldPair))).toThrow()
  const pairs = jointInput.pairs
  for (const patch of [
    { source: '' },
    { population: 'AFR' },
    { release: ' ' },
    { sample: 'private' },
    { pairs: pairs.slice(0, 87) },
    { pairs: [...pairs].reverse() },
    { pairs: [pairs[1], ...pairs.slice(1)] },
    { pairs: [{ ...pairs[0], counts: [110, 41, 39, 10] }, ...pairs.slice(1)] },
    { pairs: [{ ...pairs[0], counts: [100, 50, 50, 0] }, ...pairs.slice(1)] },
  ])
    expect(() => parse({ ...jointInput, ...patch })).toThrow()
})
it('validates the chromosome log sum independently from GD22 and refuses failed quality or ambiguous models', () => {
  const calc = (m: Model) => summary({ ...jointReport, model: m }, true, new Date(), ldPair, undefined, jointStudy)
  const result = calc(jointReport.model)
  expect(result.joint?.metrics[0]).toEqual(['GD110 log10(CPI)', '-5.5'])
  expect(result.model?.metrics).toEqual(summary(gdReport, true, new Date(), fixed).model?.metrics)
  for (const patch of [
    { n: 201 },
    { map_sha256: 'private' },
    { pairs: 87 },
    { min_count: 0 },
    { max_theta: 0.6 },
    { max_r2: 0 },
    { log10_cpi: 1 },
    { by_chromosome: [-5.5] },
  ]) {
    expect(() => calc({ ...jointReport.model, joint: { ...jointResult, ...patch } })).toThrow()
  }
  expect(() => calc({ ...jointReport.model, linkage: ldResult })).toThrow()
  expect(() => summary(jointReport, true, new Date(), ldPair)).toThrow()
  const missing = { ...jointReport.model, subset: undefined, subset_status: 'identical' as const }
  expect(() => calc(missing)).toThrow()
  expect(calc({ ...missing, joint: undefined }).joint?.metrics).toEqual([])
})

it('loads a matching built-in snapshot locally and withholds counts on sparse panels', async () => {
  await chooseJoint({ ...mapInfo, ready: true })
  const status = {
    source: jointInput.source,
    release: jointInput.release,
    available: true,
    pairs: 88,
    zero_pairs: 0,
    inconsistent_pairs: 0,
    missing_pairs: 0,
  }
  mocks.post.mockResolvedValueOnce(status).mockResolvedValueOnce(jointInput)
  await click('phased')
  await vi.waitFor(() => expect(el('phase-ready').textContent).toContain('88 / 88'))
  expect(mocks.post).toHaveBeenLastCalledWith(
    '/api/v1/frequencies',
    { action: 'phased', panel_sha256: ldPanel.sha256 },
    expect.any(AbortSignal),
  )
  expect(el('joint-consent').checked).toBe(false)
  await click('joint-consent')
  mocks.post.mockResolvedValueOnce({ ...status, available: false, zero_pairs: 3 }).mockResolvedValueOnce({
    ...jointInput,
    pairs: jointInput.pairs.map((p, i) => (i < 3 ? { ...p, counts: [100, 50, 50, 0] } : p)),
  })
  await click('phased')
  await vi.waitFor(() => expect(el('phase-issues').textContent).toContain('3 / 0 / 0'))
  expect(el('joint-consent').disabled).toBe(true)
  expect(el('joint-consent').checked).toBe(false)
  expect(el('phase-ready')).toBeNull()
  await vi.waitFor(() => expect(el('phase-table')).toBeTruthy())
  await click('zero')
  expect(el('phase-table').querySelectorAll('.phase-table > div').length).toBe(3)
  expect(() =>
    summary(jointReport, true, new Date(), ldPair, undefined, { ...jointStudy, builtin: true }),
  ).toThrow()
})

it('does not offer shrinkage for missing, inconsistent or misreported built-in data', async () => {
  await chooseJoint({ ...mapInfo, ready: true })
  const status = {
    source: sparseInput.source,
    release: sparseInput.release,
    pairs: 88,
    available: false,
    zero_pairs: 1,
    missing_pairs: 0,
    inconsistent_pairs: 0,
  }
  for (const patch of [{ missing_pairs: 1 }, { inconsistent_pairs: 1 }, { zero_pairs: 2 }]) {
    mocks.post.mockResolvedValueOnce({ ...status, ...patch })
    if ('zero_pairs' in patch) mocks.post.mockResolvedValueOnce(sparseInput)
    await click('phased')
    await vi.waitFor(() => expect(el('phased').disabled).toBe(false))
    expect(el('phase-table')).toBeNull()
    expect(el('regularization-consent')).toBeNull()
    expect(el('joint-consent').disabled).toBe(true)
  }
  expect(mocks.post).toHaveBeenCalledTimes(6)
})
it('requires a second explicit choice for sparse built-in data and clears the study on withdrawal or replacement', async () => {
  await chooseJoint({ ...mapInfo, ready: true })
  const status = {
    source: sparseInput.source,
    release: sparseInput.release,
    pairs: 88,
    available: false,
    zero_pairs: 1,
    missing_pairs: 0,
    inconsistent_pairs: 0,
  }
  mocks.post.mockResolvedValueOnce(status).mockResolvedValueOnce(sparseInput)
  await click('phased')
  await vi.waitFor(() => expect(el('regularization-consent')).toBeTruthy())
  expect(el('regularization-consent').checked).toBe(false)
  expect(el('joint-consent').disabled).toBe(true)
  await click('consent-a', 'consent-b', 'adult', 'purpose', 'population-consent', 'model-consent', 'run')
  expect(el('run').disabled).toBe(true)
  expect(mocks.post).toHaveBeenCalledTimes(4)
  await click('regularization-consent')
  expect(el('run').disabled).toBe(true)
  mocks.post.mockResolvedValueOnce(sparseReport)
  await click('joint-consent', 'run')
  await vi.waitFor(() => expect(el('sensitivity')).toBeTruthy())
  expect(mocks.post).toHaveBeenLastCalledWith(
    '/api/v1/kinship',
    expect.objectContaining({
      confirm_joint: true,
      confirm_regularization: true,
      joint: { ...sparseInput, regularize: true },
    }),
    expect.any(AbortSignal),
  )
  expect(el('contributions').querySelectorAll('dd')).toHaveLength(22)
  expect(el('sensitivity').textContent).toContain('-5.625')
  expect(el('sensitivity').textContent).toContain('-5.375')
  expect(el('joint-report').textContent).toContain('3.16228 × 10^-6')
  expect(el('index').textContent).toContain('GD22 CPI')
  await vi.waitFor(() => expect(el('joint').disabled).toBe(false))
  await click('regularization-consent')
  expect(el('report')).toBeNull()
  expect(el('joint-consent').disabled).toBe(true)
  expect(el('joint-consent').checked).toBe(false)
  await click('regularization-consent', 'joint-consent')
  mocks.post.mockResolvedValueOnce(status).mockResolvedValueOnce(sparseInput)
  await click('phased')
  await vi.waitFor(() => expect(el('regularization-consent')?.checked).toBe(false))
  expect(el('joint-consent').checked).toBe(false)
  await click('regularization-consent', 'joint-consent')
  const file = el('joint-file')
  Object.defineProperty(file, 'files', {
    value: [{ name: 'aggregate.json', size: 2000, text: async () => JSON.stringify(sparseInput) }],
  })
  file.dispatchEvent(new Event('change'))
  await vi.waitFor(() => expect(el('regularization-consent')).toBeNull())
  expect(el('joint-consent').disabled).toBe(true)
  expect(el('run').disabled).toBe(true)
})
it('rejects mixed modes, malformed sensitivity outputs and non-matching sparse counts', () => {
  const calc = (patch: Partial<JointResult>, study = sparseStudy) =>
    summary(
      { ...sparseReport, model: { ...sparseReport.model, joint: { ...sparseResult, ...patch } } },
      true,
      new Date(),
      ldPair,
      undefined,
      study,
    )
  expect(() => calc({ builtin: false })).toThrow()
  expect(() => calc({ regularization: undefined })).toThrow()
  expect(() => calc({}, { ...sparseStudy, requiresRegularization: false })).toThrow()
  expect(() => calc({}, { ...sparseStudy, builtin: false })).toThrow()
  expect(() => calc({}, { ...sparseStudy, input: jointInput })).toThrow()
  expect(() =>
    calc(
      { ...jointResult, regularization },
      { ...sparseStudy, input: jointInput, requiresRegularization: false, builtin: false },
    ),
  ).toThrow()
  for (const patch of [{ k: 0.5 }, { zero_pairs: 2 }, { log10_cpi_k05: Infinity }, { log10_cpi_k2: NaN }]) {
    expect(() => calc({ regularization: { ...regularization, ...patch } })).toThrow()
  }
  for (const log of [-440, 440]) {
    const x = calc({ log10_cpi: log, by_chromosome: Array(22).fill(log / 22) })
    expect(x.joint?.metrics[1][1]).toEqual('1 × 10^' + log)
    expect(x.model?.metrics).toEqual(summary(gdReport, true, new Date(), fixed).model?.metrics)
  }
  const failed = {
    ...sparseReport.model,
    subset: undefined,
    subset_status: 'identical' as const,
    joint: undefined,
  }
  const withheld = summary({ ...sparseReport, model: failed }, true, new Date(), ldPair, undefined, sparseStudy)
  expect(withheld.joint?.sensitivity).toBeUndefined()
  expect(withheld.joint?.contributions).toEqual([])
})
it('requires a verified local map for built-in LD and resets consent on reselection', async () => {
  await chooseJoint()
  await click('joint')
  await click('ld')
  mocks.post.mockResolvedValueOnce(jointInput).mockResolvedValueOnce(mapInfo)
  await click('ld-db')
  await vi.waitFor(() => expect(el('map-download')).toBeTruthy())
  change('ld-pair', '0')
  await nextTick()
  expect(el('ld-use').disabled).toBe(true)
  mocks.post.mockResolvedValueOnce({ ...mapInfo, ready: true })
  await click('map-download')
  await vi.waitFor(() => expect(el('ld-use').disabled).toBe(false))
  mocks.post.mockResolvedValueOnce({ ...ldInput, source: jointInput.source, release: jointInput.release })
  await click('ld-use')
  await vi.waitFor(() => expect(el('ld-consent').disabled).toBe(false))
  await click('ld-consent')
  change('ld-pair', '1')
  await nextTick()
  expect(el('ld-consent').checked).toBe(false)
  expect(el('ld-consent').disabled).toBe(true)
})
