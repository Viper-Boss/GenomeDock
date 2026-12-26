// SPDX-License-Identifier: AGPL-3.0-only
// OLS from sample moments. The test set is never used to fit the line.
export interface Scale {
  model: string
  assembly: string
  sha256: string
  edition: number
}
export function cmTemplate({ model, assembly, sha256, edition }: Scale) {
  const moments = () => ({
    n: 0,
    mean_score: null,
    sd_score: null,
    min_score: null,
    max_score: null,
    mean_cm: null,
    sd_cm: null,
    r: null,
  })
  return {
    format: 'GD-adult-height-v1',
    model,
    assembly,
    sha256,
    edition,
    score: 'complete_raw_sum',
    population: 'EAS',
    sex: '',
    min_age: null,
    max_age: null,
    source: '',
    cohort: '',
    release: '',
    independent: false,
    measured: false,
    fit: moments(),
    test: moments(),
  }
}
type Moments = Record<keyof ReturnType<typeof cmTemplate>['fit'], number>
const keys = (x: unknown, expected: object) =>
  !!x &&
  typeof x === 'object' &&
  !Array.isArray(x) &&
  Object.keys(x).sort().join('|') === Object.keys(expected).sort().join('|') &&
  Object.keys(expected).every((key) => Object.prototype.hasOwnProperty.call(x, key))
function valid(m: Moments, template: object) {
  if (!keys(m, template) || !Object.values(m).every(Number.isFinite)) return false
  const { n, mean_score: x, sd_score: s, min_score: lo, max_score: hi, mean_cm: y, sd_cm: t, r } = m
  // Bounded sample variance and contributions of at least one observation at either extreme.
  const v = s * s * (n - 1)
  return (
    Number.isSafeInteger(n) &&
    n >= 100 &&
    n <= 1e9 &&
    lo < x &&
    x < hi &&
    Number.isFinite(v) &&
    Math.max(Math.abs(lo), Math.abs(hi)) < 1e5 &&
    s > 1e-8 &&
    v <= n * (hi - x) * (x - lo) + 1e-9 &&
    v + 1e-9 >= (hi - x) ** 2 + (x - lo) ** 2 &&
    y >= 100 &&
    y <= 230 &&
    t >= 1 &&
    t <= 30 &&
    r > 0 &&
    r < 1
  )
}
export function calibrate(raw: string, m: Scale) {
  const expected = cmTemplate(m)
  if (raw.length > 16384) throw Error('size')
  const data = JSON.parse(raw)
  if (
    !keys(data, expected) ||
    !(['format', 'model', 'assembly', 'sha256', 'edition', 'score', 'population'] as const).every(
      (k) => data[k] === expected[k],
    ) ||
    ![data.source, data.cohort, data.release].every(
      (v) =>
        typeof v === 'string' &&
        v.trim().length > 0 &&
        v.length <= 160 &&
        !/[\u0000-\u001f\u202a-\u202e\u2066-\u2069]/.test(v),
    ) ||
    !['female', 'male'].includes(data.sex) ||
    !Number.isInteger(data.min_age) ||
    !Number.isInteger(data.max_age) ||
    data.min_age < 18 ||
    data.max_age > 120 ||
    data.min_age > data.max_age ||
    data.measured !== true ||
    data.independent !== true ||
    !valid(data.fit, expected.fit) ||
    !valid(data.test, expected.test)
  )
    throw Error('schema')
  const f: Moments = data.fit,
    h: Moments = data.test
  const slope = (f.r * f.sd_cm) / f.sd_score
  const center = (x: number) => f.mean_cm + slope * (x - f.mean_score)
  const bias = center(h.mean_score) - h.mean_cm
  const rmse = Math.hypot(
    bias,
    Math.sqrt((h.n - 1) / h.n) * Math.hypot(slope * h.sd_score - h.r * h.sd_cm, h.sd_cm * Math.sqrt(1 - h.r * h.r)),
  )
  const baseline = Math.hypot(f.mean_cm - h.mean_cm, h.sd_cm * Math.sqrt((h.n - 1) / h.n))
  const low = Math.max(f.min_score, h.min_score),
    high = Math.min(f.max_score, h.max_score)
  if (
    ![bias, rmse, slope, baseline].every(Number.isFinite) ||
    slope <= 0 ||
    rmse <= 0 ||
    low >= high ||
    rmse >= baseline ||
    rmse >= h.sd_cm * Math.sqrt((h.n - 1) / h.n) ||
    Math.abs(bias) > rmse / 2
  )
    throw Error('validation')
  return {
    source: String(data.source),
    release: String(data.release),
    cohort: String(data.cohort),
    sex: String(data.sex),
    minAge: Number(data.min_age),
    maxAge: Number(data.max_age),
    n: f.n,
    testN: h.n,
    low,
    high,
    slope,
    intercept: center(0),
    rmse,
    bias,
    baseline,
    estimate(x: number, age: number, sex: string) {
      if (
        !Number.isFinite(x) ||
        x < low ||
        x > high ||
        sex !== data.sex ||
        !Number.isInteger(age) ||
        age < data.min_age ||
        age > data.max_age
      )
        return null
      const cm = center(x)
      return Number.isFinite(cm) && cm >= 80 && cm <= 250 ? cm : null
    },
  }
}
