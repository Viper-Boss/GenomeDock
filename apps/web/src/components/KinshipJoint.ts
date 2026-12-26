// SPDX-License-Identifier: AGPL-3.0-only
import { permitsLinkage } from './KinshipLinkage'
import type { FixedPair } from './KinshipModel'

export interface JointInput {
  panel_sha256: string
  population: string
  release: string
  source: string
  pairs: { rsids: [string, string]; counts: [number, number, number, number] }[]
}
export interface JointStudy {
  input: JointInput
  builtin?: boolean
  requiresRegularization?: boolean
  archive: string
}
export interface JointResult {
  builtin: boolean
  sha256: string
  map_sha256: string
  log10_cpi: number
  markers: number
  chromosomes: number
  pairs: number
  n: number
  min_count: number
  max_r2: number
  max_theta: number
  min_theta: number
  by_chromosome: number[]
  regularization?: {
    k: number
    zero_pairs: number
    log10_cpi_k05: number
    log10_cpi_k2: number
  }
}
function adjacent(pair: FixedPair) {
  const { markers } = pair.full
  if (
    !permitsLinkage(pair) ||
    markers.length !== 110 ||
    markers.some(
      (m, i) =>
        i > 0 &&
        (markers[i - 1].chromosome > m.chromosome ||
          (markers[i - 1].chromosome === m.chromosome && markers[i - 1].pos >= m.pos)),
    )
  )
    throw new Error('Invalid GD110 marker order')
  const pairs = markers
    .slice(1)
    .flatMap((m, i) => (markers[i].chromosome === m.chromosome ? [[markers[i], m]] : []))
  if (pairs.length !== 88) throw new Error('Invalid GD110 panel')
  return pairs
}
export function jointTemplate(pair: FixedPair): JointInput {
  return {
    panel_sha256: pair.full.sha256,
    population: pair.full.population,
    source: '',
    release: '',
    pairs: adjacent(pair).map(([a, b]) => ({ rsids: [a.rsid, b.rsid], counts: [0, 0, 0, 0] })),
  }
}
export function parseJoint(raw: string, pair: FixedPair) {
  return readTable(raw, pair, false)
}
export function phasedTable(raw: string, pair: FixedPair) {
  return readTable(raw, pair, true).input
}
function readTable(raw: string, pair: FixedPair, allowZero: boolean) {
  const input: JointInput = JSON.parse(raw)
  const source = (s: unknown) =>
    typeof s === 'string' &&
    s.trim().length > 0 &&
    !/[\p{Cc}\p{Cf}\p{Zl}\p{Zp}]/u.test(s) &&
    new TextEncoder().encode(s).length <= 160
  const edges = adjacent(pair)
  if (
    !input ||
    Object.keys(input).length !== 5 ||
    input.panel_sha256 !== pair.full.sha256 ||
    input.population !== pair.full.population ||
    !source(input.release) ||
    !source(input.source) ||
    !Array.isArray(input.pairs) ||
    input.pairs.length !== edges.length
  )
    throw new Error('Invalid GD110 aggregates')
  let min = Infinity,
    maxR2 = 0
  const n = pair.full.markers[0].an
  edges.forEach(([a, b], i) => {
    const row = input.pairs[i]
    if (
      !row ||
      Object.keys(row).length !== 2 ||
      !Array.isArray(row.rsids) ||
      row.rsids.length !== 2 ||
      row.rsids[0] !== a.rsid ||
      row.rsids[1] !== b.rsid ||
      !Array.isArray(row.counts) ||
      row.counts.length !== 4 ||
      !row.counts.every((c) => Number.isSafeInteger(c) && (allowZero ? c >= 0 : c > 0) && c <= n)
    )
      throw new Error('Invalid adjacent pair')
    const [c00, c01, c10, c11] = row.counts
    if (c00 + c01 + c10 + c11 !== n || a.an !== n || b.an !== n || c10 + c11 !== a.ac || c01 + c11 !== b.ac)
      throw new Error('Invalid marginals')
    const p = a.ac / n,
      q = b.ac / n,
      d = c11 / n - p * q
    min = Math.min(min, ...row.counts)
    maxR2 = Math.max(maxR2, (d * d) / (p * q * (1 - p) * (1 - q)))
  })
  return { input, n, min, maxR2 }
}
// Avoid overflow/underflow for likelihood ratios outside the range of JS numbers.
function scientific(log: number) {
  const power = Math.floor(log)
  if (!Number.isSafeInteger(power)) throw Error('Out-of-range exponent')
  const m = Number((10 ** (log - power)).toPrecision(6))
  return (m === 10 ? 1 : m) + ' × 10^' + (m === 10 ? power + 1 : power)
}
export function jointSummary(
  result: JointResult | undefined,
  study: JointStudy | undefined,
  pair: FixedPair | undefined,
  passed: boolean,
  en: boolean,
) {
  if (!study && result === undefined) return null
  const hash = (s: unknown) => typeof s === 'string' && /^[a-f0-9]{64}$/.test(s)
  if (!study || !pair || passed !== (result !== undefined) || !hash(study.archive))
    throw new Error('Unexpected joint analysis')
  const sparse = study.requiresRegularization === true
  const { n, min, maxR2, input } = readTable(JSON.stringify(study.input), pair, sparse)
  const zero = input.pairs.filter((p) => p.counts.includes(0)).length
  if (sparse && (study.builtin !== true || !zero)) throw Error('Invalid sparse joint study')
  const l = (zh: string, english: string) => (en ? english : zh)
  const fmt = (x: number) => Number(x.toPrecision(6)).toString()
  const metrics: string[][] = []
  let sensitivity: { title: string; metrics: string[][]; notes: string[] } | undefined
  if (result !== undefined) {
    if (
      !result ||
      typeof result.builtin !== 'boolean' ||
      (study.builtin && !result.builtin) ||
      !hash(result.sha256) ||
      !hash(result.map_sha256) ||
      result.n !== n ||
      result.min_count !== min ||
      result.pairs !== 88 ||
      result.markers !== 110 ||
      result.chromosomes !== 22 ||
      ![result.min_theta, result.max_theta, result.max_r2, result.log10_cpi].every(Number.isFinite) ||
      result.min_theta < 0 ||
      result.min_theta > result.max_theta ||
      result.max_theta > 0.5 ||
      result.max_r2 < 0 ||
      result.max_r2 > 1 ||
      Math.abs(result.max_r2 - maxR2) > 1e-8 ||
      !Array.isArray(result.by_chromosome) ||
      result.by_chromosome.length !== 22 ||
      !result.by_chromosome.every(Number.isFinite) ||
      Math.abs(result.by_chromosome.reduce((s, x) => s + x, 0) - result.log10_cpi) > 1e-8
    )
      throw new Error('Invalid joint summary')
    const reg = result.regularization
    if (sparse) {
      if (
        !reg ||
        reg.k !== 1 ||
        reg.zero_pairs !== zero ||
        ![reg.log10_cpi_k05, reg.log10_cpi_k2].every(Number.isFinite)
      ) {
        throw Error('Invalid sensitivity summary')
      }
      sensitivity = {
        title: l('零计数敏感性分析', 'Sensitivity to zero counts'),
        metrics: [
          [l('含零位点对', 'Pairs with zeros'), zero + ' / 88'],
          ['k = 0.5 · log10(CPI)', fmt(reg.log10_cpi_k05)],
          ['k = 2 · log10(CPI)', fmt(reg.log10_cpi_k2)],
        ],
        notes: [
          l(
            '仅对内置表中含零位点对的四种组合使用 (cᵢⱼ + k × pᵢ × pⱼ) / (AN + k)。c 是原始计数，p 是同队列边际频率，AN 是单倍型总数。保留原始边际频率。',
            'For all four cells of built-in pairs with zero counts, use (cᵢⱼ + k × pᵢ × pⱼ) / (AN + k). c is the raw count, p the cohort marginal frequency and AN the haplotype count. Marginals are preserved.',
          ),
          l(
            '主结果用 k = 1，另两次计算只改变收缩强度。差异越大，结果越依赖模型假设。这些值不能作为置信区间、亲子概率或法医结论。',
            'The main estimate uses k = 1. Only shrinkage strength changes in the two checks. Larger differences indicate greater dependence on this assumption. These values give no confidence interval, parentage probability or forensic conclusion.',
          ),
        ],
      }
    } else if (reg !== undefined) throw Error('Unexpected sensitivity summary')
    metrics.push(
      ['GD110 log10(CPI)' + (sparse ? ' · k = 1' : ''), fmt(result.log10_cpi)],
      ['GD110 CPI' + (sparse ? ' · k = 1' : ''), scientific(result.log10_cpi)],
      [l('相邻位点对', 'Adjacent pairs'), '88'],
      [l('单倍型数', 'Haplotypes'), String(result.n)],
      [l('原始最小计数', 'Raw minimum count'), String(result.min_count)],
      [l('原始最大 r²', 'Raw maximum r²'), fmt(result.max_r2)],
      [l('重组率范围', 'Recombination range'), fmt(result.min_theta) + ' – ' + fmt(result.max_theta)],
    )
  }
  return {
    title: l('GD110 全面板联合模型 · 一阶近似', 'GD110 joint model · First-order approximation'),
    metrics,
    sensitivity,
    contributions: result?.by_chromosome.map((v, i) => ['chr' + (i + 1), fmt(v)]) ?? [],
    contributionLabel:
      l('各常染色体对 log10(CPI) 的贡献', 'Autosomal contributions to log10(CPI)') + (sparse ? ' · k = 1' : ''),
    warning: result
      ? l(
          '单独解读。不可再叠加 GD22、两位点结果或任何单点 PI。',
          'Interpret separately. Never add GD22, two-locus or single-marker evidence.',
        )
      : l('GD110 或 GD22 未通过检查，未计算联合指数。', 'GD110 or GD22 checks failed. Joint index withheld.'),
    hashes: result
      ? [
          ['GD110 LD', result.sha256],
          ['cM', result.map_sha256],
          ['ZIP', study.archive],
        ]
      : [],
    notes: [
      l(
        (result?.builtin ? '1000 Genomes Phase 3 · ' + pair.full.population + ' · ' : '本地汇总 · ') +
          '用 88 对相邻标记近似 110 个位点的联合分布，可能遗漏远距离关联。',
        (result?.builtin ? '1000 Genomes Phase 3 · ' + pair.full.population + ' · ' : 'Local aggregates · ') +
          'Uses 88 adjacent pairs to approximate 110 sites. Long-range associations may be missed.',
      ),
      l(
        '比较 B 为一方家长和同人群随机无亲缘者替代 B 两种假设。将各常染色体的对数似然比相加，报告以 10 为底的对数。',
        'Compares B as a parent with an unrelated random replacement from the same population. Reports the sum of base-10 log likelihood ratios over autosomes.',
      ),
      l(
        '假设 Hardy–Weinberg 平衡、染色体间独立。双亲使用同一图谱，以 Haldane 函数估算重组率，假设无交叉干扰。',
        'Assumes Hardy–Weinberg equilibrium and independent chromosomes. Uses one map for both parents and the Haldane function without crossover interference.',
      ),
      l(
        '小计数、样本来源与图谱差异可能显著影响结果。研究预览，未经法医验证。指数无法给出亲子概率或判定亲子关系。',
        'Sparse counts and mismatched cohorts or maps can affect results. Research preview without forensic validation. A log index gives no parentage probability or determination.',
      ),
    ],
  }
}
