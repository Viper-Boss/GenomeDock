// SPDX-License-Identifier: AGPL-3.0-only
import { position } from './locus'

export function safeContig(name: string) {
  return /^[a-zA-Z0-9][a-zA-Z0-9_.-]{0,99}$/.test(name) && !/^all$/i.test(name)
}
export function bounds(first: string, last: string, cutoff: string, limit: number) {
  const max = Math.min(limit, 0xffffffff)
  const start = position(first, max),
    end = position(last, max),
    threshold = position(cutoff, 1000)
  if (!start || !end || !threshold || start > end || end - start >= 20000) return
  return { start, end, threshold }
}

export interface Region {
  chrom: string
  start: number
  end: number
  threshold: number
}
export interface Gap {
  start: number
  end: number
  length: number
  min_depth: number
  mean_depth: number
  zero_bases: number
}
export interface Scan extends Region {
  min_depth: number
  max_depth: number
  mean_depth: number
  depths: number[]
  length: number
  gaps: Gap[]
  gap_count: number
  low_bases: number
  zero_bases: number
  longest_gap: number
}

// Do not fill missing sites with zero. Reject a stale response, inconsistent
// position count, or ranges that disagree with the per-base evidence.
export function consistent(data: Scan, q: Region) {
  const n = q.end - q.start + 1
  if (
    !data ||
    typeof q.chrom !== 'string' ||
    !safeContig(q.chrom) ||
    !Number.isInteger(q.start) ||
    !Number.isInteger(q.end) ||
    q.start < 1 ||
    q.end > 0xffffffff ||
    n < 1 ||
    n > 20000 ||
    !Number.isInteger(q.threshold) ||
    q.threshold < 1 ||
    q.threshold > 1000 ||
    data.chrom !== q.chrom ||
    data.start !== q.start ||
    data.end !== q.end ||
    data.threshold !== q.threshold ||
    data.length !== n ||
    !Array.isArray(data.depths) ||
    data.depths.length !== n ||
    !Array.isArray(data.gaps) ||
    data.gap_count !== data.gaps.length
  )
    return false
  let low = 0,
    smallest = Infinity,
    largest = 0,
    total = 0,
    runTotal = 0,
    zero = 0,
    group = 0,
    longest = 0,
    run = 0,
    min = Infinity,
    empty = 0
  for (let i = 0; i < n; i++) {
    const d = data.depths[i]
    if (!Number.isInteger(d) || d < 0 || d > 0xffffffff) return false
    smallest = Math.min(smallest, d)
    largest = Math.max(largest, d)
    total += d
    if (d >= q.threshold) continue
    low++
    run++
    runTotal += d
    min = Math.min(min, d)
    if (d === 0) {
      zero++
      empty++
    }
    if (i + 1 < n && data.depths[i + 1] < q.threshold) continue
    const gap = data.gaps[group++]
    if (
      !gap ||
      gap.end !== q.start + i ||
      gap.start !== gap.end - run + 1 ||
      gap.length !== run ||
      gap.min_depth !== min ||
      gap.mean_depth !== runTotal / run ||
      gap.zero_bases !== empty
    )
      return false
    longest = Math.max(longest, run)
    run = 0
    runTotal = 0
    empty = 0
    min = Infinity
  }
  return (
    data.min_depth === smallest &&
    data.max_depth === largest &&
    data.mean_depth === total / n &&
    group === data.gap_count &&
    low === data.low_bases &&
    zero === data.zero_bases &&
    longest === data.longest_gap
  )
}

// BED3: convert 1-based inclusive intervals to zero-based half-open intervals.
// Revalidate before serialization. Ignore display zoom and pagination.
export function coverageBed(scan: Scan, onlyZero: boolean) {
  if (!consistent(scan, scan)) return
  const rows = scan.gaps.filter((g) => !onlyZero || g.zero_bases > 0)
  if (!rows.length) return
  return rows.map((g) => [scan.chrom, g.start - 1, g.end].join('\t')).join('\n') + '\n'
}

// Display only. Use the minimum of each strip column so even an isolated
// zero remains visible. Ranges and counts always come from exact positions.
export function strip(scan: Scan, start: number, end: number) {
  const length = end - start + 1
  const columns = Math.min(length, 112)
  return Array.from({ length: columns }, (_, i) => {
    const from = Math.floor((i * length) / columns) + start
    const to = Math.floor(((i + 1) * length) / columns) + start - 1
    let min = Infinity,
      at = from
    for (let p = from; p <= to; p++) {
      const d = scan.depths[p - scan.start]
      if (d < min) {
        min = d
        at = p
      }
    }
    return { from, to, min, at }
  })
}
