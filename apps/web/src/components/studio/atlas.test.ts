// SPDX-License-Identifier: AGPL-3.0-only
import { afterEach, describe, expect, it, vi } from 'vitest'
import type { FileDetail } from '../../api/types'
import type { Coverage } from '../genomeSummary'
import {
  bookmarks,
  exactMatch,
  example,
  model,
  perMb,
  prepareStudio,
  primaryRows,
  takeReport,
  validHit,
  windowAt,
  type Gene,
  type Note,
} from './atlas'

const row = (name: string, end = 101, mean_depth = 10, coverage_pct = 50): Coverage => ({
  name,
  end,
  mean_depth,
  coverage_pct,
  cov_bases: Math.round((end * coverage_pct) / 100),
})
const rows = primaryRows([row('chr1'), row('2', 200), row('X', 1)])
const gene: Gene = { chr: 'chr1', lo: 46, hi: 56, symbol: 'SYNTH', gid: 'a' }

describe('historical chromosome reports', () => {
  it('starts with 24 primary nuclear lengths but no invented personal values', () => {
    expect(example.map((r) => r.label)).toEqual([
      ...Array.from({ length: 22 }, (_, i) => String(i + 1)),
      'X',
      'Y',
    ])
    expect(example[0]).toMatchObject({ id: 'chr1', length: 248956422 })
    expect(example[23]).toMatchObject({ id: 'chrY', length: 57227415 })
    expect(example.every((r) => r.depth === null && r.breadth === null)).toBe(true)
    expect(model(example, 'density').items.every((r) => r.value === null)).toBe(true)
  })
  it('orders primary chromosomes numerically, preserving observed lengths and exact header names', () => {
    const input = [
      row('chrY'),
      row('chr10', 1234),
      row('chrM'),
      row('X'),
      row('2'),
      row('chr1'),
      row('chr1_alt'),
      row('GL00'),
    ]
    expect(primaryRows(input).map(({ id, label, length }) => [id, label, length])).toEqual([
      ['chr1', '1', 101],
      ['2', '2', 101],
      ['chr10', '10', 1234],
      ['X', 'X', 101],
      ['chrY', 'Y', 101],
    ])
    expect(input[0].name).toBe('chrY')
    expect(primaryRows([])).toEqual([])
  })
  it('rejects duplicate names and aliases even with identical lengths, and unsafe lengths', () => {
    for (const alias of ['chr1', '1']) expect(primaryRows([row('X'), row('chr1'), row(alias)])).toEqual([])
    for (const length of [0, -1, 1.5, NaN, Infinity, 2 ** 53]) {
      expect(primaryRows([row('Y'), row('2', length)])).toEqual([])
    }
  })
  it('keeps zero depth and breadth distinct from unavailable or invalid measurements', () => {
    const historical = primaryRows([
      row('1', 100, 0, 0),
      row('2', 100, 20, 100),
      row('3', 100, 40, 110),
      row('4', 100, -2, 30),
      row('5', 100, NaN, -1),
      { name: '6', end: 55 } as Coverage,
    ])
    expect(historical.map((r) => r.breadth)).toEqual([0, 100, null, 30, null, null])
    expect(historical.map((r) => r.depth)).toEqual([0, 20, 40, null, null, null])
    const scene = model(historical, 'coverage')
    expect(scene.max).toBe(40)
    expect(scene.items.map((i) => i.value)).toEqual([0, 0.5, 1, null, null, null])
    expect(model(historical, 'structure').items.every((i) => i.value === null)).toBe(true)
    expect(model([], 'coverage')).toEqual({ max: 0, items: [] })
  })
  it('scales records per Mb by observed length and uses only exact keys, including an all-zero scene', () => {
    const d = primaryRows([row('chr1', 2_000_000), row('2', 500_000), row('X')])
    const s = model(d, 'density', { chr1: 8, '2': 4, chrX: 5 })
    expect(s.max).toBe(8)
    expect(s.items.map((i) => i.value)).toEqual([0.5, 1, null])
    const zeros = model(d, 'density', { chr1: 0, '2': 0 })
    expect(zeros.max).toBe(0)
    expect(zeros.items.map((i) => i.value)).toEqual([0, 0, null])
    for (const n of [-1, 1.2, NaN, Infinity, 2 ** 53]) expect(perMb({ chr1: n }, d[0])).toBeNull()
    expect(perMb(undefined, d[0])).toBeNull()
    expect(perMb({ '1': 7 }, d[0])).toBeNull()
  })
})

function detail() {
  return {
    file: {
      id: 'test',
      format: 'bam',
      exists: true,
      reference_id: 'ref',
      header: {
        sequences: rows.map((r) => ({ name: r.id, length: r.length })),
      },
    },
    matches: [{ file_id: 'test', reference_id: 'ref', report: { status: 'exact', md5_verified: true } }],
  } as FileDetail
}
describe('binding a historical report to its alignment and reference', () => {
  it('requires a unique exact MD5 match for this file and expected reference', () => {
    const d = detail()
    expect(exactMatch(d, rows)).toBe(d.matches[0])
    d.file.format = 'cram'
    expect(exactMatch(d, rows, 'ref')).toBe(d.matches[0])
    expect(exactMatch(d, rows, 'other')).toBeUndefined()
    d.matches.push({ ...d.matches[0], reference_id: 'other' })
    expect(exactMatch(d, rows, 'ref')).toBe(d.matches[0])
    d.file.reference_id = null
    expect(exactMatch(d, rows)).toBeUndefined()
    d.matches.push({ ...d.matches[0] })
    expect(exactMatch(d, rows, 'ref')).toBeUndefined()
  })
  it('rejects stale, ambiguous and merely name-compatible evidence', () => {
    expect(exactMatch(detail(), [])).toBeUndefined()
    const alter: ((d: FileDetail) => void)[] = [
      (d) => {
        d.file.exists = false
      },
      (d) => {
        d.file.format = 'vcf'
      },
      (d) => {
        d.file.header = null
      },
      (d) => {
        d.matches[0].file_id = 'wrong'
      },
      (d) => {
        d.matches[0].reference_id = 'wrong'
      },
      (d) => {
        d.matches[0].report.status = 'partial'
      },
      (d) => {
        d.matches[0].report.md5_verified = false
      },
      (d) => {
        d.file.header!.sequences[0].length++
      },
      (d) => {
        d.file.header!.sequences[0].name = '1'
      },
      (d) => {
        d.file.header!.sequences.pop()
      },
      (d) => {
        d.file.header!.sequences.push({ ...d.file.header!.sequences[0] })
      },
      (d) => {
        d.file.header!.sequences.push({ ...d.file.header!.sequences[0], name: '1' })
      },
    ]
    for (const mutate of alter) {
      const d = detail()
      mutate(d)
      expect(exactMatch(d, rows), String(mutate)).toBeUndefined()
    }
  })
})
describe('bookmarks and search markers', () => {
  it('restricts favorite genes to this annotation index and strips note content', () => {
    const target = { ...gene, index: 'idx', kind: 'gene' }
    const saved = { target, favorite: true, text: 'not for display' }
    const notes: Note[] = [
      saved,
      { ...saved, favorite: false },
      ...[{ kind: 'variant' }, { index: 'other' }, { hi: 999 }, { chr: '1' }].map((patch) => ({
        ...saved,
        target: { ...target, ...patch },
      })),
    ]
    expect(bookmarks(notes, 'idx', rows)).toEqual([gene])
    expect(bookmarks(notes, '', rows)).toEqual([])
  })
  it('requires integral inclusive positions on the exact sequence', () => {
    for (const patch of [
      { lo: 0 },
      { lo: 57 },
      { hi: 102 },
      { lo: 1.1 },
      { hi: NaN },
      { chr: '1' },
      { chr: 'chrY' },
    ])
      expect(validHit({ ...gene, ...patch }, rows)).toBe(false)
    expect(validHit({ ...gene, lo: 1, hi: 101 }, rows)).toBe(true)
  })
  it('projects one-based endpoints and centers, eliminating duplicate bookmarks under a search hit', () => {
    const start = { ...gene, lo: 1, hi: 1 },
      end = { ...gene, lo: 101, hi: 101 }
    const marks = [start, { ...start }, end, gene, { ...gene, chr: 'X', lo: 1, hi: 1 }, { ...gene, hi: 102 }]
    const scene = model(rows, 'structure', undefined, marks, { ...gene })
    expect(scene.items[0].marks).toEqual([
      { position: 0, favorite: true },
      { position: 1, favorite: true },
      { position: 0.5, favorite: false },
    ])
    expect(scene.items[1].marks).toEqual([])
    expect(scene.items[2].marks).toEqual([{ position: 0, favorite: true }])
    expect(model(rows, 'structure', undefined, [gene], gene).items[0].marks).toEqual([
      { position: 0.5, favorite: false },
    ])
  })
})

describe('inclusive browser windows', () => {
  it('clamps to sequence edges, one base and the 20 kb limit', () => {
    expect(windowAt(50000, 25000, 60000)).toEqual([15000, 34999])
    expect(windowAt(50000, 1, 50)).toEqual([1, 50])
    expect(windowAt(50000, 80000, 50)).toEqual([49951, 50000])
    expect(windowAt(19, 9, 500)).toEqual([1, 19])
    expect(windowAt(1, 0, 50)).toEqual([1, 1])
    expect(windowAt(43, 5.6, -2)).toEqual([6, 6])
    expect(windowAt(43, 5.6, 4.8)).toEqual([4, 8])
  })
  it('does not emit invalid coordinates for bad numeric input', () => {
    for (const n of [NaN, Infinity, -Infinity]) {
      expect(windowAt(42, n, 3)).toEqual([1, 3])
      expect(windowAt(42, 20, n)).toEqual([20, 20])
    }
    for (const length of [0, -1, 1.5, NaN, Infinity, 2 ** 53])
      expect(() => windowAt(length, 4, 8)).toThrow(RangeError)
  })
})
describe('ephemeral report handoff', () => {
  afterEach(() => {
    takeReport()
    vi.useRealTimers()
  })
  it('consumes the latest ID at most once and never returns the replaced ID', () => {
    vi.useFakeTimers()
    expect(takeReport()).toBe('')
    prepareStudio('old')
    prepareStudio('current')
    vi.advanceTimersByTime(14999)
    expect(takeReport()).toBe('current')
    expect(takeReport()).toBe('')
  })
  it('expires at fifteen seconds and discards stale navigation', () => {
    vi.useFakeTimers()
    prepareStudio('stale')
    vi.advanceTimersByTime(15000)
    expect(takeReport()).toBe('')
    vi.advanceTimersByTime(5000)
    expect(takeReport()).toBe('')
  })
})
