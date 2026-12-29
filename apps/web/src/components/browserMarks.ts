// SPDX-License-Identifier: AGPL-3.0-only
import { safeContig } from './personal/coverageGaps'

export interface Locus { chrom: string; start: number; end: number }
export interface Mark extends Locus { label: string }
export interface Sequence { name: string; length: number }

export const markLimit = 128
export const bedBytes = 65536
export const windowSize = 20000

export function sequenceLimits(rows: readonly Sequence[]) {
  const limits = new Map<string, number>()
  for (const row of rows) {
    if (!safeContig(row.name)) continue
    // Duplicate names cannot be resolved by spelling or by adding a chr prefix.
    limits.set(row.name, limits.has(row.name) || !Number.isSafeInteger(row.length) || row.length < 1
      ? 0 : Math.min(row.length, 0xffffffff))
  }
  return limits
}

export function validRegion(r: Locus, limits: Map<string, number>) {
  return Number.isSafeInteger(r.start) && Number.isSafeInteger(r.end) && r.start >= 1 &&
    r.end >= r.start && r.end <= (limits.get(r.chrom) ?? 0)
}

export const locus = (r: Locus) => r.chrom + ':' + r.start + '-' + r.end
export const pageCount = (r: Locus) => Math.ceil((r.end - r.start + 1) / windowSize)
export function windowAt(r: Locus, index: number): Locus | undefined {
  if (!Number.isSafeInteger(index) || index < 0 || index >= pageCount(r)) return
  const start = r.start + index * windowSize
  return { chrom: r.chrom, start, end: Math.min(start + windowSize - 1, r.end) }
}

export function cleanLabel(value: string) {
  // Keep free text out of the frame and out of requests, including markup,
  // hidden direction changes and non-printing control characters.
  if (value.length > 80 || /[<>\p{Cc}\p{Cf}\p{Zl}\p{Zp}]/u.test(value)) return
  return value.trim()
}

export type BedProblem = 'size' | 'count' | 'format' | 'region' | 'repeat' | 'empty' | 'label'
export type BedPreview = { rows: Mark[] } | { problem: BedProblem; line?: number }

// BED3/4 is 0-based half-open. The rest of the UI uses 1-based inclusive
// positions. Validate all rows before changing the in-memory collection.
export function parseBed(text: string, limits: Map<string, number>, existing: readonly Mark[]): BedPreview {
  if (text.length > bedBytes || new TextEncoder().encode(text).length > bedBytes) return { problem: 'size' }
  const seen = new Set(existing.map(locus))
  const rows: Mark[] = []
  const lines = text.replace(/^\uFEFF/, '').split(/\r?\n/)
  for (const [i, raw] of lines.entries()) {
    if (!raw.trim() || raw.startsWith('#')) continue
    const line = i + 1
    if (rows.length + existing.length >= markLimit) return { problem: 'count', line }
    const cells = raw.split('\t')
    const [chrom, lo, hi, note = ''] = cells
    if ((cells.length !== 3 && cells.length !== 4) ||
        !/^\d{1,10}$/.test(lo) || !/^\d{1,10}$/.test(hi)) return { problem: 'format', line }
    const label = cleanLabel(note)
    if (label === undefined) return { problem: 'label', line }
    const row = { chrom, start: Number(lo) + 1, end: Number(hi), label }
    if (!validRegion(row, limits)) return { problem: 'region', line }
    if (seen.has(locus(row))) return { problem: 'repeat', line }
    rows.push(row)
    seen.add(locus(row))
  }
  return rows.length ? { rows } : { problem: 'empty' }
}

// IGV features use 0-based half-open coordinates. Never spread a Mark here.
// Only numbered intersections with the already requested window enter IGV.
export function markerTrack(rows: readonly Mark[], current: Locus) {
  return rows.flatMap((r, i) => {
    if (r.chrom !== current.chrom || r.end < current.start || r.start > current.end) return []
    return [{ chr: current.chrom, start: Math.max(r.start, current.start) - 1,
      end: Math.min(r.end, current.end), name: '#' + (i + 1) }]
  })
}
