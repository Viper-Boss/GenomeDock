// SPDX-License-Identifier: AGPL-3.0-only
import { isPooled } from './FrequencyLabels'
import { isGd110, type FixedPair } from './KinshipModel'

export interface LinkageInput {
  panel_sha256: string
  population: string
  rsids: [string, string]
  counts: [number, number, number, number]
  source: string
  release: string
  recombination: number
  map_source: string
}
export interface LinkageResult {
  builtin: boolean
  rsids: [string, string]
  sha256: string
  n: number
  d: number
  d_prime: number
  r2: number
  recombination: number
  numerator: number
  denominator: number
  pi: number
}
export function permitsLinkage(pair?: FixedPair) {
  return !!pair && isGd110(pair.full) && !isPooled(pair.full.population)
}

// The example intentionally fails validation until the user supplies
// authorized counts, sources and a recombination fraction for this pair.
export function linkageTemplate(pair: FixedPair) {
  if (!permitsLinkage(pair)) throw new Error('Unavailable for this panel')
  const { markers, sha256, population } = pair.full
  const first = markers[0]
  const second = markers.find((m) => m.chromosome === first.chromosome && m.pos > first.pos)
  if (!second) throw new Error('No matching locus')
  return {
    panel_sha256: sha256,
    population,
    rsids: [first.rsid, second.rsid],
    counts: [0, 0, 0, 0],
    source: '',
    release: '',
    recombination: null,
    map_source: '',
  }
}

export function parseLinkage(text: string, pair: FixedPair): LinkageInput {
  const source = (v: unknown) =>
    typeof v === 'string' &&
    v.trim().length > 0 &&
    !/[\p{Cc}\p{Cf}\p{Zl}\p{Zp}]/u.test(v) &&
    new TextEncoder().encode(v).length <= 160
  const data: LinkageInput = JSON.parse(text)
  if (
    !permitsLinkage(pair) ||
    !data ||
    Object.keys(data).length !== 8 ||
    data.panel_sha256 !== pair.full.sha256 ||
    data.population !== pair.full.population ||
    !Array.isArray(data.rsids) ||
    data.rsids.length !== 2 ||
    !Array.isArray(data.counts) ||
    data.counts.length !== 4 ||
    !data.counts.every((n) => Number.isSafeInteger(n) && n > 0 && n <= 4294967295) ||
    ![data.source, data.release, data.map_source].every(source) ||
    !Number.isFinite(data.recombination) ||
    data.recombination < 0 ||
    data.recombination > 0.5
  )
    throw new Error('Invalid aggregate data')
  const [a, b] = data.rsids.map((id) => pair.full.markers.find((m) => m.rsid === id))
  const [ref, second, first, both] = data.counts
  if (
    !a ||
    !b ||
    a.chromosome !== b.chromosome ||
    a.pos >= b.pos ||
    a.an !== b.an ||
    ref + second + first + both !== a.an ||
    first + both !== a.ac ||
    second + both !== b.ac
  )
    throw new Error('Inconsistent allele counts')
  return data
}

// Validate the reported haplotype statistics against the authorized
// aggregate counts. Only typed metrics and a digest may enter the report.
export function linkageSummary(
  data: LinkageResult | undefined,
  input: LinkageInput | undefined,
  pair: FixedPair | undefined,
  passed: boolean,
  en: boolean,
) {
  if (!input && data === undefined) return null
  if (!input || !pair || !permitsLinkage(pair) || passed !== (data !== undefined))
    throw new Error('Unexpected linkage result')
  const { rsids, counts, recombination } = parseLinkage(JSON.stringify(input), pair)
  const l = (a: string, b: string) => (en ? b : a)
  const metrics: string[][] = []
  if (data !== undefined) {
    const n = counts.reduce((a, b) => a + b, 0)
    const p = (counts[2] + counts[3]) / n,
      q = (counts[1] + counts[3]) / n
    const d = counts[3] / n - p * q
    const max = d >= 0 ? Math.min(p * (1 - q), (1 - p) * q) : Math.min(p * q, (1 - p) * (1 - q))
    const r2 = (d * d) / (p * q * (1 - p) * (1 - q))
    const close = (x: number, y: number) => Number.isFinite(x) && Math.abs(x - y) < 1e-8
    if (
      !data ||
      typeof data.sha256 !== 'string' ||
      !/^[a-f0-9]{64}$/.test(data.sha256) ||
      !Array.isArray(data.rsids) ||
      data.rsids.length !== 2 ||
      data.rsids.some((id, i) => id !== rsids[i]) ||
      data.n !== n ||
      !close(data.recombination, recombination) ||
      !close(data.d, d) ||
      !close(data.d_prime, d / max) ||
      !close(data.r2, r2) ||
      ![data.numerator, data.denominator, data.pi].every((v) => Number.isFinite(v) && v > 0) ||
      data.numerator > 1 ||
      data.denominator > 1 ||
      !close(data.numerator / data.denominator / data.pi, 1)
    )
      throw new Error('Inconsistent linkage result')
    const fmt = (n: number) => Number(n.toPrecision(6)).toString()
    metrics.push(
      [l('两位点联合 PI', 'Joint PI'), fmt(data.pi)],
      [l('重组率', 'Recombination fraction'), fmt(recombination)],
      [l('单倍型计数', 'Haplotypes'), String(n)],
      ['D', fmt(data.d)],
      ['D′', fmt(data.d_prime)],
      ['r²', fmt(data.r2)],
    )
  }
  return {
    title: l('两位点连锁研究', 'Two-locus linkage study'),
    sha256: data?.sha256,
    metrics,
    warning: data
      ? l(
          '单独解读联合 PI，不得与 GD22 CPI 或其他位点的 PI 相乘。',
          'Interpret joint PI separately. Never multiply it by GD22 CPI or any other PI.',
        )
      : l('GD110 或 GD22 未通过检查，未计算两位点联合 PI。', 'GD110 or GD22 checks failed. Joint PI withheld.'),
    notes: [
      l(
        (data?.builtin ? '1000 Genomes Phase 3 · ' + pair.full.population + ' · ' : '') +
          'LD 描述所选人群中两个位点的等位基因共同出现的情况。D 和 D′ 有方向，r² 表示相关强度。',
        (data?.builtin ? '1000 Genomes Phase 3 · ' + pair.full.population + ' · ' : '') +
          'LD describes how alleles at two sites occur together in the selected population. D and D′ are signed. r² measures strength of association.',
      ),
      l(
        '联合 PI 比较两种假设下观察到子代双位点分型的条件概率。H1 假设 B 为一方家长，H2 以同人群随机无亲缘者替代 B。',
        'Joint PI compares conditional probabilities of the offspring’s two-site genotypes. H1 assumes B is a parent. H2 substitutes an unrelated person from the same population.',
      ),
      l(
        '使用汇总单倍型计数，假设随机婚配、双亲重组率相同。频率与图谱的代表性、分型错误、突变和人群分层均会影响结果。',
        'Uses aggregate haplotype counts, random mating and the same recombination fraction for both parents. Frequency and map applicability, errors, mutations and population structure can affect results.',
      ),
      l(
        '研究预览，未经法医验证。联合 PI 不代表亲子概率，无法确认或排除亲子关系。',
        'Research preview without forensic validation. Joint PI gives no parentage probability and cannot establish or exclude parentage.',
      ),
    ],
  }
}
