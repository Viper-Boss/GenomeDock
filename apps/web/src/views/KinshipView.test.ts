// SPDX-License-Identifier: AGPL-3.0-only
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { createApp, nextTick } from 'vue'
import KinshipView from './KinshipView.vue'
import { summary } from '../components/KinshipReport'
import { i18n } from '../i18n'
import { parsePanel, template, type Model } from '../components/KinshipModel'
import { pdf } from '../components/KinshipPdf'
import { PDFDocument } from 'pdf-lib'

const mocks = vi.hoisted(() => ({ post: vi.fn(), get: vi.fn() }))
vi.mock('../api/client', () => ({ api: mocks, ApiError: class extends Error {} }))
const stats = { records: 7, eligible: 4, unsupported: 0, filtered: 1, low_quality: 1, missing: 1, unpaired: 1 }
const pairs = { comparable: 3, ibs0: 1, ibs1: 1, ibs2: 1, trio_comparable: 0, mendel_errors: 0, known_ibs0: 0 }
const pair = {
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
      for (const mode of ['single', 'multi', 'none']) {
        const enabled = mode !== 'none'
        fake.fillText.mockClear()
        const data = summary(
          mode === 'multi'
            ? expandedData
            : enabled
              ? panelData
              : {
                  ...trio,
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
        expect(doc.getPageCount()).toBe(2)
        expect(fake.fillText.mock.calls.map((c) => c[0]).join('')).not.toContain('private-')
        expect(fake.fillText.mock.calls.some((c) => c[0].includes('ISFG'))).toBe(true)
        const page = fake.fillText.mock.calls.map((c) => c[0]).join(' ')
        expect(page.includes('Panel SHA-256')).toBe(enabled)
        if (enabled) {
          if (mode === 'multi') {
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
