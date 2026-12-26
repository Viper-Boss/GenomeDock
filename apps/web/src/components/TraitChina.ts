// SPDX-License-Identifier: AGPL-3.0-only
import { interval, topScore } from './TraitCalibration'
// Zhang et al., Front Cell Dev Biol (2021), Table 1, clinical controls only.
// CC BY, doi:10.3389/fcell.2021.713209. Counts are eyes, never calibration labels.
const counts = [212, 687, 1079, 1636, 864]
const eyes = counts.reduce((sum, n) => sum + n, 0)
export const photoBenchmark = {
  eyes,
  grades: counts.map((n, i) => ({ grade: i + 1, n, share: n / eyes })),
}
export const limit = 16384
export function template() {
  return {
    country: 'CN',
    model: 'GenomeDock-IrisPlex-v3',
    outcome: 'photo-top-agreement',
    cohort: '',
    source: '',
    release: '',
    top: 'brown',
    bins: [70, 75, 80, 85, 90, 95].map((lo) => ({
      lo,
      fit_n: 0,
      fit_hits: 0,
      test_n: 0,
      test_hits: 0,
      test_sse: 0 as number | null,
    })),
  }
}
type Band = { lo: number; hi: number; n: number; hits: number; test: number; correct: number; sse: number }
function check(ok: unknown): asserts ok {
  if (!ok) throw Error('Invalid aggregate')
}
function keys(value: object, expected: object) {
  check(
    value &&
      Object.keys(value).sort().join('|') === Object.keys(expected).sort().join('|') &&
      Object.keys(expected).every((k) => Object.prototype.hasOwnProperty.call(value, k)),
  )
}
export function calibrate(text: string) {
  check(new TextEncoder().encode(text).length <= limit)
  const x: ReturnType<typeof template> = JSON.parse(text)
  const t = template()
  keys(x, t)
  check(
    x.country === t.country && x.model === t.model && x.outcome === t.outcome && ['brown', 'blue'].includes(x.top),
  )
  for (const v of [x.cohort, x.source, x.release])
    check(typeof v === 'string' && v.trim().length > 0 && v.length <= 120 && !/[\p{C}<>]/u.test(v))
  check(Array.isArray(x.bins) && x.bins.length === 6)
  const pool: Band[] = []
  const cells: (Band & { upper: number; bounded: boolean })[] = []
  let total = 0
  for (const [i, b] of x.bins.entries()) {
    keys(b, t.bins[i])
    const { lo, fit_hits: h, fit_n: n, test_n: m, test_hits: c, test_sse: s } = b
    check(
      lo === t.bins[i].lo &&
        [n, h, m, c].every((k) => Number.isSafeInteger(k) && k >= 0 && k <= 10000000) &&
        h <= n &&
        c <= m,
    )
    // Test SSE is the sum of squared residuals using each original winning score.
    const a = lo / 100,
      z = (lo + 5) / 100
    // The score of a hit can be at most z, and the score of a miss at least a.
    // Missing SSE is explicit. Use a guaranteed lower bound, never a bin midpoint.
    const lower = c * (1 - z) ** 2 + (m - c) * a ** 2
    const upper = c * (1 - a) ** 2 + (m - c) * z ** 2
    check(s === null || (Number.isFinite(s) && s >= 0 && s >= lower - 1e-8 && s <= upper + 1e-8))
    if (n === 0) {
      check(m === 0 && (s === null || s === 0))
      continue
    }
    // Refuse sparse cells. This technical floor is not evidence of external validity.
    check(n >= 30 && m >= 30)
    total += m
    let p = { lo, hi: lo + 5, n, hits: h, test: m, correct: c, sse: s ?? lower }
    cells.push({ ...p, upper: s ?? upper, bounded: s === null })
    while (pool.length) {
      const prev = pool[pool.length - 1]
      if (prev.hits * p.n <= p.hits * prev.n) break
      pool.pop()
      p = {
        lo: prev.lo,
        hi: p.hi,
        n: p.n + prev.n,
        hits: p.hits + prev.hits,
        test: p.test + prev.test,
        correct: p.correct + prev.correct,
        sse: p.sse + prev.sse,
      }
    }
    pool.push(p)
  }
  check(total > 0)
  let raw = 0,
    fitted = 0
  const bands = pool.map((p) => {
    const rate = p.hits / p.n
    const loss = p.correct * (1 - rate) ** 2 + (p.test - p.correct) * rate ** 2
    raw += p.sse
    fitted += loss
    return { ...p, rate, loss, observed: interval(p.correct, p.test) }
  })
  // A pooled gain must not mask worse holdout performance in the user's own cell.
  const bins = cells.map((b) => {
    const p = bands.find((x) => x.lo <= b.lo && b.hi <= x.hi)!
    const loss = b.correct * (1 - p.rate) ** 2 + (b.test - b.correct) * p.rate ** 2
    return {
      ...b,
      rate: p.rate,
      observed: interval(b.correct, b.test),
      fitted: loss / b.test,
      raw: b.sse / b.test,
      upper: b.upper / b.test,
      improved: fitted + 1e-9 < raw && p.loss + 1e-9 < p.sse && loss + 1e-9 < b.sse,
    }
  })
  return {
    bins,
    bounded: cells.some((b) => b.bounded),
    upper: cells.reduce((sum, b) => sum + b.upper, 0) / total,
    cohort: x.cohort,
    source: x.source,
    release: x.release,
    top: x.top,
    bands,
    raw: raw / total,
    fitted: fitted / total,
    total,
    apply(scores: number[]) {
      const score = topScore(scores)
      if (score === undefined || scores[x.top === 'brown' ? 2 : 0] < 0.7 || fitted + 1e-9 >= raw) return
      if (!bins.some((b) => b.improved && score >= b.lo / 100 && (score < (b.lo + 5) / 100 || b.lo === 95))) return
      return bands.find(
        (p) => score >= p.lo / 100 && (score < p.hi / 100 || p.hi === 100) && p.loss + 1e-9 < p.sse,
      )
    },
  }
}
