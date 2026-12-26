// SPDX-License-Identifier: AGPL-3.0-only
import { expect, it } from 'vitest'
import { calibrationBins, eyeBand } from './TraitCalibration'
it('recovers the 70% EUREYE counts and pools the reversed 80–90% strata with sample weights', () => {
  expect(calibrationBins.map((x) => [x.lo, x.hi, x.hits, x.n])).toEqual([
    [70, 75, 192, 235],
    [75, 80, 195, 222],
    [80, 90, 595, 659],
    [90, 95, 907, 946],
    [95, 100, 904, 913],
  ])
  expect(calibrationBins.reduce((n, b) => n + b.hits, 0)).toBe(2793)
  expect(calibrationBins.reduce((n, b) => n + b.n, 0)).toBe(2975)
  for (const [i, b] of calibrationBins.entries()) {
    expect(b.low).toBeLessThan(b.rate)
    expect(b.high).toBeGreaterThan(b.rate)
    expect(b.rate).toBeGreaterThan(calibrationBins[i - 1]?.rate ?? 0)
  }
  expect(eyeBand([0, 0.3, 0.7])?.lo).toBe(70)
  expect(eyeBand([0.85, 0.1, 0.05])?.rate).toBeCloseTo(595 / 659, 8)
  expect(eyeBand([0, 0.05, 0.95])?.lo).toBe(95)
  expect(eyeBand([1, 0, 0])?.lo).toBe(95)
  for (const s of [null, [], [0.69999, 0.3, 0.00001], [0.2, 0.7, 0.1], [1, 0.1, 0], [NaN, 0, 1]])
    expect(eyeBand(s)).toBeUndefined()
})

// Rahat et al., doi:10.17582/journal.pjz/20190602080610, table III.
// Aggregate only. One row with a non-normalized score vector was excluded.
// Columns: lower bound, sample count, hits, unadjusted sum of squared errors.
it('reproduces the external transfer warning with independent aggregate observations', () => {
  const groups = [
    [80, 9, 5, 2.923314407332],
    [90, 3, 2, 0.887110141668],
    [95, 7, 6, 0.933146907792],
  ]
  let raw = 0,
    recalibrated = 0,
    n = 0
  for (const [lo, count, hits, sse] of groups) {
    const { rate } = calibrationBins.find((b) => b.lo === lo)!
    recalibrated += hits * (1 - rate) ** 2 + (count - hits) * rate ** 2
    raw += sse
    n += count
  }
  expect(raw / n).toBeCloseTo(0.249662, 6)
  expect(recalibrated / n).toBeCloseTo(0.274293, 6)
  expect(recalibrated).toBeGreaterThan(raw)
})
