// SPDX-License-Identifier: AGPL-3.0-only
// Walsh et al., PMID 21813346, Table 2. The target is top-label agreement
// with the study's image classification, not the prevalence of any colour.
// Do not substitute class-specific counts from Table 3 or individual genotypes.
const thresholds = [
  [70, 2793, 2975],
  [75, 2601, 2740],
  [80, 2406, 2518],
  [85, 2314, 2421],
  [90, 1811, 1859],
  [95, 904, 913],
  [100, 0, 0],
] as const

export function interval(hits: number, n: number) {
  const z = 1.95996398454
  const p = hits / n
  const center = (p + (z * z) / (2 * n)) / (1 + (z * z) / n)
  const half = (z * Math.sqrt((p * (1 - p) + (z * z) / (4 * n)) / n)) / (1 + (z * z) / n)
  return { rate: p, low: center - half, high: center + half }
}
function fit() {
  const pool: { lo: number; hi: number; hits: number; n: number }[] = []
  for (let i = 0; i < thresholds.length - 1; i++) {
    const [lo, c, t] = thresholds[i],
      [hi, next, total] = thresholds[i + 1]
    let bin: (typeof pool)[number] = { lo, hi, hits: c - next, n: t - total }
    // Weighted pool-adjacent-violators on disjoint bins, preserving sample sizes.
    while (pool.length) {
      const prev = pool[pool.length - 1]
      if (prev.hits * bin.n <= bin.hits * prev.n) break
      pool.pop()
      bin = { lo: prev.lo, hi, hits: prev.hits + bin.hits, n: prev.n + bin.n }
    }
    pool.push(bin)
  }
  return pool.map((b) => ({
    ...b,
    ...interval(b.hits, b.n),
    range: b.lo + '–' + (b.hi === 100 ? '100' : '<' + b.hi) + '%',
  }))
}
export const calibrationBins = fit()
export const percent = (x: number) => (100 * x).toFixed(1) + '%'
export function topScore(scores?: number[] | null) {
  if (
    !scores ||
    scores.length !== 3 ||
    scores.some((x) => !Number.isFinite(x) || x < 0 || x > 1) ||
    Math.abs(scores.reduce((x, y) => x + y, 0) - 1) > 1e-8
  )
    return
  const top = Math.max(...scores)
  if (scores[1] === top || top < 0.7) return
  return top
}
export function eyeBand(scores?: number[] | null) {
  const top = topScore(scores)
  if (top === undefined) return
  return calibrationBins.find((b) => top >= b.lo / 100 && (b.hi === 100 || top < b.hi / 100))
}
