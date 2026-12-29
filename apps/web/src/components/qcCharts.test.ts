// SPDX-License-Identifier: AGPL-3.0-only
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { createPinia } from 'pinia'
import { createMemoryHistory, createRouter } from 'vue-router'
import { i18n } from '../i18n'
import { useLive } from '../stores/live'
import ExplorerView from '../views/ExplorerView.vue'
import ChromosomeMap from './ChromosomeMap.vue'
import ObservedDepth from './ObservedDepth.vue'
import { summarize } from './genomeSummary'
import type { Job } from '../api/types'
import { observedCounts, percentage, regionScan } from './qcCharts'

const api = vi.hoisted(() => ({ get: vi.fn(), post: vi.fn() }))
vi.mock('../api/client', () => ({ api, errorText: () => 'unavailable', requestId: () => 'request' }))
const original = i18n.global.locale.value
enableAutoUnmount(afterEach)
beforeEach(() => {
  vi.resetAllMocks()
  i18n.global.locale.value = 'en'
})
afterEach(() => { i18n.global.locale.value = original })
const plugins = [i18n]
const rows = [{ name: 'chr1', end: 40005, mean_depth: 12, coverage_pct: 85, cov_bases: 34004 }]
const tiles = [
  { start: 1, end: 20000, depth: 30, uncovered: 10 },
  { start: 20001, end: 40000, depth: 7, uncovered: 200 },
  { start: 40001, end: 40005, depth: 0, uncovered: 5 },
]

it('rejects partial coverage instead of replacing missing depth or counts with zero in a report', () => {
  const row = { ...rows[0], end: 80, cov_bases: 20, coverage_pct: 100 }
  const data = [
    { kind: 'quickcheck', result: { passed: true } },
    { kind: 'stats', result: { depth_bins: [1, 2, 3, 4, 5, null] } },
    { kind: 'flagstat', result: { 'QC-passed reads': { primary: 3, 'primary mapped': 4 },
      'QC-failed reads': { primary: 0, 'primary mapped': 0 } } },
    { kind: 'coverage', result: { rows: [row] } },
  ].map((j) => ({ ...j, input_file_id: 'test', state: 'completed' })) as Job[]
  expect(summarize(data)).toMatchObject({ histogram: null, mapped_percent: null, rows: [{ coverage_pct: 25 }] })
  for (const invalid of [[row, row], [null], [{ ...row, mean_depth: null }], [{ ...row, cov_bases: undefined }],
    [{ ...row, cov_bases: 81 }], [{ ...row, end: 0 }]]) {
    data[3].result.rows = invalid
    expect(summarize(data)).toBeNull()
  }
})

it('allows only complete safe samtools COV counts and avoids false zero and full percentages', () => {
  for (const v of [null, [], Array(6), [1, 2, 3, 4, 5], [1, 1, 1, 1, 1, -1], [1, 1, 1, 1, 1, null],
    [0, 0, 0, 1, 1, 0.1], [0, 0, 0, 0, Number.MAX_SAFE_INTEGER, 1]]) expect(observedCounts(v)).toBeNull()
  expect(percentage(1, 100000, 'en')).toBe('<0.01%')
  expect(percentage(99999, 100000, 'en')).toBe('>99.99%')
  expect(percentage(0, 0, 'en')).toBe('—')
})

it('uses only observed positions as the denominator, handles real zeros and hides invalid data', async () => {
  const w = mount(ObservedDepth, { props: { histogram: [1, 2, 3, 3, 1, 0], sameReads: true }, global: { plugins } })
  const status = () => w.get('[role=status]').text()
  expect(w.get('[data-test=depth-scope]').text()).toContain('same reads as the mean depth')
  await w.setProps({ sameReads: false })
  expect(w.get('[data-test=depth-scope]').text()).toContain('may include marked duplicate reads')
  expect(status()).toContain('≥10×')
  expect(status()).toContain('70%')
  await w.findAll('button')[4].trigger('click')
  expect(status()).toContain('≥30×')
  expect(status()).toContain('10%')
  await w.findAll('button')[5].trigger('click')
  expect(status()).toContain('0 / 10 bp')
  expect(status()).toContain('0%')
  await w.setProps({ histogram: [0, 0, 0, 0, 0, 0] })
  expect(w.text()).toContain('No observed positions')
  expect(w.text()).not.toContain('%')
  await w.setProps({ histogram: null })
  expect(w.findAll('button')).toHaveLength(0)
  expect(w.text()).toContain('No depth distribution')
  expect(api.post).not.toHaveBeenCalled()
})

it('weights the last short window, validates inclusive 1-based coordinates and accepts at most one Mb', () => {
  const scan = regionScan(tiles, 1, 40005)!
  expect(scan).toMatchObject({ uncovered: 215, peak: 30, bases: 40005 })
  expect(scan.mean).toBeCloseTo(740000 / 40005)
  const page = Array.from({ length: 50 }, (_, i) => ({
    start: 17 + i * 20000, end: 16 + (i + 1) * 20000, depth: i, uncovered: 0,
  }))
  expect(regionScan(page, 17, 2000000)?.bases).toBe(1000000)
  expect(regionScan([...page, page[0]], 17, 2000000)).toBeNull()
  expect(regionScan(tiles, 0, 40005)).toBeNull()
  expect(regionScan(tiles.slice(0, 2), 1, 40005)).toBeNull()
  expect(regionScan(tiles, 1, 40004)).toBeNull()
  expect(regionScan(null, 1, 40004)).toBeNull()
  for (const patch of [{ start: 40000 }, { end: 40006 }, { uncovered: 6 }, { uncovered: -1 }, { uncovered: 0.5 },
    { depth: null }, { depth: NaN }, { depth: -1 }, { depth: Infinity }]) {
    expect(regionScan([tiles[0], tiles[1], { ...tiles[2], ...patch }], 1, 40005)).toBeNull()
  }
})

async function map() {
  const w = mount(ChromosomeMap, { props: { file: 'input', reference: 'ref', vcfs: [], rows }, global: { plugins } })
  await w.get('button').trigger('click')
  expect(api.post).not.toHaveBeenCalled()
  await w.get('.region button').trigger('click')
  await flushPromises()
  return w
}

it('selects low-depth windows, switches to fraction missing, and browses only after an explicit click', async () => {
  api.post.mockResolvedValueOnce(tiles)
  const w = await map()
  const selected = () => w.get('.columns button[aria-pressed=true]')
  expect(w.get('[data-test=qc-region]').text()).toContain('18.5×')
  await w.get('[data-test=qc-next-low]').trigger('click')
  expect(selected().attributes('aria-label')).toContain('20,001–40,000')
  await w.findAll('[data-test=qc-region] button')[1].trigger('click')
  expect(selected().get('i').attributes('style')).toContain('height: 1%')
  await selected().trigger('keydown', { key: 'End' })
  expect(selected().get('i').attributes('style')).toContain('height: 100%')
  await selected().trigger('keydown', { key: 'ArrowLeft' })
  expect(selected().attributes('aria-label')).toContain('7×')
  await selected().trigger('keydown', { key: 'ArrowRight' })
  await w.get('button[aria-label="Previous window"]').trigger('click')
  expect(selected().attributes('aria-label')).toContain('7×')
  await w.get('button[aria-label="Next window"]').trigger('click')
  expect(selected().attributes('aria-label')).toContain('40,001–40,005')
  await w.get('.threshold').setValue('0')
  expect(w.get('[data-test=qc-next-low]').attributes('disabled')).toBeDefined()
  await w.get('.threshold').setValue('')
  expect(w.find('[data-test=qc-next-low]').exists()).toBe(false)
  expect(w.emitted('open')).toBeUndefined()
  expect(api.post).toHaveBeenCalledTimes(1)
  await w.get('[data-test=qc-open-window]').trigger('click')
  expect(w.emitted('open')).toEqual([['chr1', [40001, 40005]]])
  await w.setProps({ reference: 'other' })
  expect(w.find('[data-test=qc-region]').exists()).toBe(false)
})

it('does not leave stale windows or browse controls when a fresh response is incomplete', async () => {
  i18n.global.locale.value = 'zh-CN'
  api.post.mockResolvedValueOnce(tiles).mockResolvedValueOnce(tiles.slice(1))
  const w = await map()
  expect(w.text()).toContain('未覆盖比例')
  await w.get('.region button').trigger('click')
  await flushPromises()
  expect(w.get('[role=alert]').text()).toContain('数据不完整')
  expect(w.find('.tiles').exists()).toBe(false)
  expect(w.find('[data-test=qc-open-window]').exists()).toBe(false)
})

it('sends the selected interval to the local browser and restores the selection without rescanning', async () => {
  const pinia = createPinia()
  const router = createRouter({
    history: createMemoryHistory(),
    routes: [{ path: '/:pathMatch(.*)*', component: {} }],
  })
  await router.push('/explorer')
  const file = { id: 'input', format: 'bam', exists: true, display_name: 'synthetic',
    byte_size: 1024, reference_id: 'ref', header: { sequences: [{ name: 'chr1', length: 40005 }] } }
  const data: Record<string, unknown> = { coverage: { rows }, quickcheck: { passed: true },
    stats: { depth_bins: [1, 2, 3, 4, 5, 6] }, flagstat: {} }
  const steps = Object.keys(data).map(id => ({ id, tool_id: id, state: 'completed', job_id: id }))
  api.get.mockImplementation(async (url: string) => {
    if (url.endsWith('/references')) return [{ id: 'ref', name: 'demo', validation_status: 'verified' }]
    if (url.includes('/files?')) return { items: [file], total: 1 }
    if (url.endsWith('/files/input')) return { file, matches: [] }
    if (url.endsWith('/workflows')) return [{ id: 'qc', state: 'completed', created_at: '2026-02-01T00:00:00Z',
      template_id: 'genome_qc', input_file_id: file.id, steps }]
    if (url.includes('/jobs/')) {
      const kind = url.split('/').pop()!
      return { kind, id: kind, input_file_id: file.id, state: 'completed', result: data[kind] }
    }
    if (url.includes('/gencode/')) return null
    return []
  })
  api.post.mockImplementation(async (url: string) => {
    if (url.endsWith('/tiles')) return tiles
    if (url.endsWith('/window')) return { locus: 'chr1:40001-40005', reads: 0, variants: null, genes: null }
    if (url.endsWith('/preview')) return { bytes: 0, steps: [], checkpoint_bytes: 0, available: null }
    throw Error('Unexpected request')
  })
  const w = mount(ExplorerView, { attachTo: document.body, global: { plugins: [pinia, i18n, router] } })
  await flushPromises()
  await w.get('.atlas button').trigger('click')
  await w.get('.region button').trigger('click')
  await flushPromises()
  await w.get('.columns button').trigger('keydown', { key: 'End' })
  const open = w.get('[data-test=qc-open-window]')
  ;(open.element as HTMLButtonElement).focus()
  await open.trigger('click')
  await flushPromises()
  expect(w.get('iframe').attributes('sandbox')).toBe('allow-scripts')
  expect(api.post).toHaveBeenCalledWith('/api/v1/files/input/window', {
    chrom: 'chr1', start: 40001, end: 40005, reference_id: 'ref', gene_index: null, vcf_id: null,
  })
  expect(router.currentRoute.value.fullPath).toBe('/explorer')
  await w.get('[data-test=qc-back]').trigger('click')
  await flushPromises()
  expect(document.activeElement).toBe(open.element)
  expect(w.get('.columns button[aria-pressed=true]').attributes('aria-label')).toContain('40,001–40,005')
  expect(api.post.mock.calls.filter(([url]) => url.endsWith('/tiles'))).toHaveLength(1)
  useLive(pinia).filesTick++
  await flushPromises()
  expect(w.find('[data-test=qc-region]').exists()).toBe(false)
})
