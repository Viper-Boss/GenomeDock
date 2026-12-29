// SPDX-License-Identifier: AGPL-3.0-only
import { expect, it, vi } from 'vitest'
import { flushPromises, mount } from '@vue/test-utils'
import { i18n } from '../../i18n'
import { request } from '../../api/client'
import type { Row } from './atlas'
import { compare, comparisonCSV } from './qcCompare'
import StudioView from '../../views/StudioView.vue'

vi.mock('vue-router', () => ({ useRoute: () => ({ query: {} }) }))
vi.mock('../../api/client', () => ({ api: { post: vi.fn() }, request: vi.fn(), errorText: String }))

const row = (id: string, depth: number | null, length = 100, breadth: number | null = 95): Row => ({
  id,
  label: id,
  length,
  depth,
  breadth,
})

it('weights only shared measurements and sorts the union, including baseline-only chromosomes', () => {
  const result = compare(
    [row('chr1', 0), row('chr10', 20, 300), row('chrY', null), row('chrX', 40)],
    [row('chr10', 10, 300), row('chr2', 8), row('chr1', 10), row('chrY', 50)],
    'depth',
  )!
  expect(result).toMatchObject({ a: 15, b: 10, delta: 5, count: 2, max: 10 })
  expect(result.pairs.map((p) => [p.id, p.delta])).toEqual([
    ['chr1', -10],
    ['chr2', null],
    ['chr10', 10],
    ['chrX', null],
    ['chrY', null],
  ])
  const text = comparisonCSV(result.pairs, 'depth')
  expect(text).toContain('chr1,100,0,10,-10')
  expect(text).toContain('chr2,100,,8,')
  expect(text).toContain('chrX,100,40,,')
})
it('uses percentage points, and has no numeric result for disjoint or ambiguous inputs', () => {
  const a = row('chr1', 1, 50, 85),
    b = row('chr1', 1, 50, 97.5)
  const r = compare([a], [b], 'breadth')!
  expect(r.delta).toBe(-12.5)
  expect(comparisonCSV(r.pairs, 'breadth')).toContain('delta_percentage_points\r\nchr1,50,85,97.5,-12.5')
  for (const other of [[], [b, b], [row('1', 1, 50)], [row('chr1', 1, 49)], [row('chr1', 1, 50, null)]]) {
    expect(compare([a], other, 'breadth')).toBeUndefined()
  }
  expect(compare([a, a], [b], 'depth')).toBeUndefined()
})
it('will not serialize arbitrary labels, unsafe lengths or malformed measurements', () => {
  const pair = { id: 'chr4', length: 20, a: 0, b: 1, delta: -1 }
  for (const extra of [
    { id: '=SUM(A2)' },
    { id: 'chr4,other' },
    { length: 0 },
    { length: Infinity },
    { a: NaN },
    { b: Infinity },
  ]) {
    expect(() => comparisonCSV([{ ...pair, ...extra }], 'depth')).toThrow()
  }
})
it('clears the comparison on a mismatch, a broken job chain, and a change of source', async () => {
  const runs = ['now', 'prior', 'other', 'unknown', 'broken', 'wrong-input']
  const kinds = ['quickcheck', 'coverage', 'flagstat', 'stats']
  vi.mocked(request).mockImplementation(async (_, path) => {
    if (path.endsWith('workflows'))
      return runs.map((id) => ({
        id,
        state: 'completed',
        template_id: 'genome_qc',
        input_file_id: id === 'wrong-input' ? 'not-the-input' : id,
        steps: kinds.map((k) => ({ job_id: id + '_' + k })),
      }))
    if (path.endsWith('/genes')) return []
    if (path.includes('files?')) return { items: [], total: 0 }
    const [id, kind] = path.split('/').pop()!.split('_')
    const reference_id = id === 'other' ? 'different' : 'ref'
    if (path.includes('/files/'))
      return {
        file: {
          id,
          header: { sequences: [{ name: 'chr1', length: 120 }] },
          format: 'bam',
          exists: true,
          reference_id,
        },
        matches: [{ file_id: id, reference_id, report: { status: 'exact', md5_verified: id !== 'unknown' } }],
      }
    return {
      kind,
      state: 'completed',
      input_file_id: id === 'broken' && kind === 'stats' ? 'unrelated' : id,
      params: { reference_id },
      result: {
        passed: true,
        rows: [
          { name: 'chr1', end: 120, mean_depth: id === 'now' ? 22 : 18, cov_bases: 110, coverage_pct: 91.67 },
        ],
      },
    }
  })
  const view = mount(StudioView, { global: { plugins: [i18n], stubs: { RouterLink: true } } })
  try {
    await flushPromises()
    await view.get('#studio-run').setValue('now')
    await flushPromises()
    for (const id of ['other', 'unknown', 'broken', 'wrong-input', '']) {
      await view.get('#studio-baseline').setValue('prior')
      await flushPromises()
      expect(view.get('#qc-comparison').text()).toContain('+4')
      expect(view.get('#compare-csv').attributes('disabled')).toBeDefined()
      await view.get('#compare-allow').setValue(true)
      expect(view.get('#compare-csv').attributes('disabled')).toBeUndefined()
      await view.get('#compare-breadth').trigger('click')
      expect(view.get('#compare-csv').attributes('disabled')).toBeDefined()
      if (id) await view.get('#studio-baseline').setValue(id)
      else await view.get('#studio-run').setValue('')
      await flushPromises()
      expect(view.find('#qc-comparison').exists()).toBe(false)
      if (id) expect(view.find('[role=alert]').exists()).toBe(true)
    }
  } finally {
    view.unmount()
  }
})
