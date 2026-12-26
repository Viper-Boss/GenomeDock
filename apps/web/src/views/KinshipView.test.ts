// SPDX-License-Identifier: AGPL-3.0-only
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { createApp, nextTick } from 'vue'
import KinshipView from './KinshipView.vue'
import { summary } from '../components/KinshipReport'
import { i18n } from '../i18n'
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
    for (const english of [true, false]) {
      fake.fillText.mockClear()
      const data = summary(
        {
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
      expect(fake.fillText.mock.calls.every((c) => c[2] === 812 || c[2] < 791)).toBe(true)
    }
  } finally {
    source.mockRestore()
    png.mockRestore()
  }
})
