// SPDX-License-Identifier: AGPL-3.0-only
import { flushPromises, mount } from '@vue/test-utils'
import { beforeEach, expect, it, vi } from 'vitest'
import { createI18n } from 'vue-i18n'
import YearReview from './YearReview.vue'
import { api } from '../../api/client'
import { annualHtml, summarize, validateAnnual, type Annual } from './yearReview'
import { downloadReport } from './localReport'

vi.mock('../../api/client', () => ({ api: { post: vi.fn() } }))
vi.mock('./localReport', async (importOriginal) => ({
  ...(await importOriginal<typeof import('./localReport')>()),
  downloadReport: vi.fn(),
}))
beforeEach(() => vi.resetAllMocks())

function snapshot(year = 2026): Annual {
  return {
    year,
    excluded_files: 0,
    excluded_jobs: 0,
    current_year: 2026,
    years: [2026, 2025],
    generated_at: '2026-03-01T00:01:02.001Z',
    months: Array.from({ length: 12 }, (_, i) => ({
      month: i + 1,
      files: 0,
      bytes: 0,
      completed: 0,
      failed: 0,
      cancelled: 0,
      interrupted: 0,
    })),
    formats: [],
    tasks: [],
    verification: { hashed: 0, alignments: 0, passed: 0, failed: 0 },
  }
}
function activity(year = 2026) {
  const a = snapshot(year)
  Object.assign(a.months[0], { files: 4, bytes: 1024, completed: 2, failed: 3, cancelled: 1, interrupted: 1 })
  a.formats = [{ format: 'bam', count: 4, bytes: 1024 }]
  a.tasks = [{ kind: 'index', count: 2 }]
  a.verification = { hashed: 1, alignments: 4, passed: 1, failed: 1 }
  return a
}
const label = (s: string) => s
it('uses server UTC time and distinguishes zero, partial year and missing checks', () => {
  const a = activity()
  expect(validateAnnual(a, null)).toBe(true)
  const s = summarize(a, true, label)
  expect(s.months[1]).toMatchObject({ future: false, files: 0 })
  expect(s.months[3].future).toBe(true)
  expect(s.checks.map((c) => c.value)).toEqual(['1 / 4', 4, 1, 1, 2])
  expect(summarize(activity(2025), true, label).until).toBe(12)
  a.generated_at = '2026-03-01T00:30:00+01:00'
  expect(summarize(a, true, label).until).toBe(2)
})
it('rejects stale years, partial, future and contradictory totals', () => {
  const a = activity()
  expect(validateAnnual(a, 2025)).toBe(false)
  for (const bad of [
    { generated_at: '2026-03-01' },
    { months: a.months.slice(1) },
    { formats: [] },
    { tasks: [] },
    { verification: { ...a.verification, passed: 4 } },
  ]) {
    expect(validateAnnual({ ...a, ...bad }, null)).toBe(false)
  }
  a.months[10].interrupted = 1
  expect(validateAnnual(a, null)).toBe(false)
})
it('counts cancellations and interruptions as activity even without completed tasks', () => {
  const a = snapshot()
  expect(summarize(a, false, label).empty).toBe(true)
  a.months[0].cancelled = 1
  expect(summarize(a, false, label).empty).toBe(false)
  a.months[0].cancelled = 0
  a.months[1].interrupted = 2
  expect(summarize(a, false, label).empty).toBe(false)
})
it('does not expose arbitrary group names or paths and creates static offline HTML', async () => {
  const a = activity()
  a.formats[0].format = 'C:\\Users\\sensitive.bam'
  a.excluded_files = 1
  a.excluded_jobs = 2
  a.tasks[0].kind = '<script>private()</script>'
  const summary = summarize(a, true, label)
  expect(summary.formats[0].label).toBe('Other')
  expect(summary.tasks[0].label).toBe('Other')
  const blob = annualHtml(summary, true)
  const html = await new Promise<string>((resolve, reject) => {
    const reader = new FileReader()
    reader.onload = () => resolve(String(reader.result))
    reader.onerror = reject
    reader.readAsText(blob)
  })
  expect(html).not.toMatch(/private\(\)|sensitive|<script|https?:|src=|href=/i)
  expect(html).toContain("default-src 'none'")
  expect(html).toContain('No check result')
  expect(html).toContain('Totals may be incomplete.')
  expect(html).toContain('Mar')
  expect(html).not.toContain('Apr')
})

async function mountPanel(data: Annual) {
  vi.mocked(api.post).mockResolvedValueOnce(data)
  const wrapper = mount(YearReview, {
    global: {
      plugins: [
        createI18n({ legacy: false, locale: 'en', messages: { en: { kinds: { index: 'Build index' } } } }),
      ],
      stubs: { RouterLink: true },
    },
  })
  await flushPromises()
  return wrapper
}
it('offers month detail and only exports after confirmation', async () => {
  const w = await mountPanel(activity())
  expect(api.post).toHaveBeenCalledWith('/api/v1/genome/year-review', { year: null }, expect.any(AbortSignal))
  expect(w.findAll('.month:disabled')).toHaveLength(9)
  expect(w.text()).toContain('Build index')
  await w.get('.month').trigger('click')
  expect(w.get('.readout').text()).toContain('Jan')
  const start = w.findAll('button').find((b) => b.text() === 'Export for print')!
  await start.trigger('click')
  expect(downloadReport).not.toHaveBeenCalled()
  await w
    .findAll('button')
    .find((b) => b.text() === 'Cancel')!
    .trigger('click')
  expect(downloadReport).not.toHaveBeenCalled()
  await start.trigger('click')
  await w.get('[aria-describedby="annual-warning"]').trigger('click')
  expect(downloadReport).toHaveBeenCalledWith(expect.any(Blob), 'GenomeDock-Annual.html')
  expect(api.post).toHaveBeenCalledTimes(1)
  w.unmount()
})
it('invalidates old summaries and confirmations when switching years', async () => {
  const w = await mountPanel(activity())
  await w
    .findAll('button')
    .find((b) => b.text() === 'Export for print')!
    .trigger('click')
  let resolve!: (d: Annual) => void
  vi.mocked(api.post)
    .mockReturnValueOnce(
      new Promise((done) => {
        resolve = done
      }),
    )
    .mockResolvedValueOnce(snapshot())
  await w.get('select').setValue('2025')
  expect(w.find('.trend').exists()).toBe(false)
  expect(w.find('#annual-warning').exists()).toBe(false)
  await w.get('select').setValue('2026')
  resolve(activity(2025))
  await flushPromises()
  expect(vi.mocked(api.post).mock.calls[1][2]?.aborted).toBe(true)
  expect(w.text()).toContain('No activity recorded')
  expect(w.text()).not.toContain('Export for print')
  expect(downloadReport).not.toHaveBeenCalled()
  w.unmount()
})
it('shows load errors separately from empty activity', async () => {
  const w = await mountPanel(snapshot())
  vi.mocked(api.post).mockRejectedValueOnce(new Error('secret/source'))
  await w.get('select').setValue('2025')
  await flushPromises()
  expect(w.get('[role=alert]').text()).toContain('unavailable')
  expect(w.text()).not.toContain('No activity recorded')
  expect(w.text()).not.toContain('secret')
  w.unmount()
})
