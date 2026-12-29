// SPDX-License-Identifier: AGPL-3.0-only
import { bins } from './qcExport'

// These are the lower limits of the six samtools stats COV buckets.
// Intermediate cutoffs cannot be reconstructed from aggregate counts.
export const cutoffs = [1, 5, 10, 20, 30, 50] as const
export function observedCounts(value: unknown) {
  if (!Array.isArray(value) || value.length !== bins.length || value.length !== cutoffs.length) return null
  const counts: number[] = []
  let total = 0
  for (const n of value) {
    if (!Number.isSafeInteger(n) || n < 0 || !Number.isSafeInteger(total + n)) return null
    counts.push(n)
    total += n
  }
  return { counts, total, peak: Math.max(...counts) }
}

// Never display an exact 0% or 100% for a nonempty fraction close to a boundary.
export function percentage(part: number, total: number, locale: string) {
  if (!total) return '—'
  const n = part / total * 100
  const format = (x: number) => x.toLocaleString(locale, { maximumFractionDigits: 2 }) + '%'
  if (part && n < 0.01) return '<' + format(0.01)
  if (part < total && n > 99.99) return '>' + format(99.99)
  return format(n)
}

export interface DepthWindow {
  start: number
  end: number
  depth: number
  uncovered: number
}
// /genes/tiles uses adjacent 20 kb windows, 1-based inclusive, at most
// 50 at a time. Reject partial responses instead of charting missing bins.
export function regionScan(value: unknown, start: number, length: number) {
  if (!Number.isSafeInteger(start) || !Number.isSafeInteger(length) || start < 1 || start > length ||
      length > 0xffffffff || !Array.isArray(value) ||
      value.length !== Math.min(50, Math.ceil((length - start + 1) / 20000))) return null
  const windows: DepthWindow[] = []
  let coveredDepth = 0, bases = 0, uncovered = 0, peak = 0
  for (const item of value) {
    const left = start + bases
    const size = Math.min(20000, length - left + 1)
    if (item?.start !== left || item.end !== left + size - 1 ||
        !Number.isFinite(item.depth) || item.depth < 0 || item.depth > Number.MAX_SAFE_INTEGER ||
        !Number.isSafeInteger(item.uncovered) || item.uncovered < 0 || item.uncovered > size) return null
    windows.push({ start: item.start, end: item.end, depth: item.depth, uncovered: item.uncovered })
    coveredDepth += item.depth * size
    bases += size
    uncovered += item.uncovered
    peak = Math.max(peak, item.depth)
  }
  return { windows, bases, peak, uncovered, mean: coveredDepth / bases }
}
export type RegionScan = NonNullable<ReturnType<typeof regionScan>>
