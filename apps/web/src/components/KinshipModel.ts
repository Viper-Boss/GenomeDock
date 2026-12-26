// SPDX-License-Identifier: AGPL-3.0-only
import type { JointResult } from './KinshipJoint'
import type { LinkageResult } from './KinshipLinkage'
interface Marker {
  rsid: string
  chromosome: number
  pos: number
  reference: string
  alt: string
  ac: number
  an: number
}
export interface PanelInput {
  assembly: 'GRCh37' | 'GRCh38' | 'sandbox'
  population: string
  source: string
  release: string
  markers: Marker[]
}
export interface Panel extends PanelInput {
  id: string
  sha256: string
  builtin: boolean
}
export const template: PanelInput = {
  assembly: 'sandbox',
  population: 'SYNTHETIC',
  release: 'demo-v1',
  source: 'Synthetic teaching example only. Fictional marker labels.',
  markers: [
    { rsid: 'rs990000000001', chromosome: 1, pos: 101, reference: 'A', alt: 'C', ac: 50, an: 200 },
    { rsid: 'rs990000000002', chromosome: 2, pos: 201, reference: 'G', alt: 'T', ac: 80, an: 200 },
  ],
}
const markerId = /^rs[1-9][0-9]{0,11}$/
export function parsePanel(raw: string): PanelInput {
  const p: PanelInput = JSON.parse(raw)
  const text = (s: string) =>
    typeof s === 'string' &&
    s.trim().length > 0 &&
    !/[\p{Cc}\p{Cf}]/u.test(s) &&
    new TextEncoder().encode(s).length <= 160
  if (
    Object.keys(p).length !== 5 ||
    !['GRCh37', 'GRCh38', 'sandbox'].includes(p.assembly) ||
    ![p.source, p.release, p.population].every(text) ||
    !Array.isArray(p.markers) ||
    p.markers.length < 1 ||
    p.markers.length > 22 ||
    new Set(p.markers.map((m) => m.chromosome)).size !== p.markers.length ||
    new Set(p.markers.map((m) => m.rsid)).size !== p.markers.length ||
    p.markers.some(
      (m) =>
        Object.keys(m).length !== 7 ||
        typeof m.rsid !== 'string' ||
        !markerId.test(m.rsid) ||
        ![m.ac, m.an, m.pos, m.chromosome].every((n) => Number.isSafeInteger(n) && n > 0) ||
        m.chromosome > 22 ||
        m.an > 4294967295 ||
        m.pos > (p.assembly === 'sandbox' ? 1000000 : 4294967295) ||
        m.ac >= m.an ||
        m.an % 2 !== 0 ||
        m.reference === m.alt ||
        ![m.reference, m.alt].every((b) => typeof b === 'string' && /^[ACGT]$/.test(b)),
    )
  )
    throw new Error('Invalid panel')
  return p
}
export function sharesChromosome(panel: Panel) {
  return new Set(panel.markers.map((m) => m.chromosome)).size < panel.markers.length
}
const gd110 = '1000G Phase 3 · GD110 v1'
const gd22 = '1000G Phase 3 · GD22 v1'
export interface FixedPair {
  full: Panel
  core: Panel
}
interface Subset {
  release: string
  sha256: string
  rsids: string[]
  excluded: number
  log10_cpi: number
}
export function isGd110(p: Panel) {
  return p.builtin && p.release === gd110
}
function sameMarker(a: Marker, b: Marker) {
  return (
    a.rsid === b.rsid &&
    a.chromosome === b.chromosome &&
    a.pos === b.pos &&
    a.reference === b.reference &&
    a.alt === b.alt &&
    a.ac === b.ac &&
    a.an === b.an
  )
}
// Resolve before comparison, independently of the observed genotypes.
// A user import with matching labels must never stand in for a built-in.
export function fixedPair(full: Panel, library: Panel[]): FixedPair | undefined {
  if (!isGd110(full)) return
  const matches = library.filter(
    (p) => p.builtin && p.release === gd22 && p.population === full.population && p.assembly === full.assembly,
  )
  const core = matches[0]
  if (
    matches.length !== 1 ||
    full.assembly === 'sandbox' ||
    full.source !== core.source ||
    full.markers.length !== 110 ||
    core.markers.length !== 22 ||
    core.sha256 === full.sha256 ||
    [full, core].some(
      (p) =>
        p.sha256 !== p.id ||
        !/^[a-f0-9]{64}$/.test(p.sha256) ||
        new Set(p.markers.map((m) => m.rsid)).size !== p.markers.length,
    ) ||
    core.markers.some((m, i) => m.chromosome !== i + 1 || !full.markers.some((v) => sameMarker(m, v)))
  ) {
    throw new Error('Invalid built-in GD22 panel')
  }
  return { full, core }
}
type Status = 'ok' | 'individual_only' | 'missing' | 'mismatch' | 'identical' | 'incompatible' | 'insufficient'
export interface Model extends Omit<Panel, 'markers' | 'builtin'> {
  joint?: JointResult
  linkage?: LinkageResult
  subset?: Subset
  subset_status?: 'identical'
  multiple_per_chromosome: boolean
  expected: number
  complete: number
  status: Status
  log10_cpi: number | null
  rows: {
    rsid: string
    chrom: string
    pos: number
    alt_frequency: number
    numerator: number
    denominator: number
    pi: number
  }[]
}
function subsetLog(model: Model, pair?: FixedPair) {
  const { subset, subset_status: status } = model
  if (!pair) {
    if (subset !== undefined || status !== undefined || (model.release === gd110 && model.multiple_per_chromosome))
      throw new Error('Unexpected GD22 subset')
    return null
  }
  const { full, core } = pair
  if (
    !fixedPair(full, [core]) ||
    model.sha256 !== full.sha256 ||
    model.release !== full.release ||
    model.assembly !== full.assembly ||
    model.population !== full.population ||
    model.source !== full.source ||
    !model.multiple_per_chromosome ||
    model.expected !== 110
  )
    throw new Error('GD110 provenance mismatch')
  if (model.status !== 'individual_only') {
    if (subset !== undefined || status !== undefined) throw new Error('Subset before quality checks')
    return null
  }
  if (
    model.rows.some(
      (row) =>
        !full.markers.some(
          (m) =>
            m.rsid === row.rsid &&
            String(m.chromosome) === row.chrom.replace(/^chr/, '') &&
            m.pos === row.pos &&
            Math.abs(m.ac / m.an - row.alt_frequency) < 1e-12,
        ),
    )
  )
    throw new Error('GD110 site mismatch')
  if (status === 'identical' && subset === undefined) return null
  if (
    status !== undefined ||
    !subset ||
    subset.release !== gd22 ||
    subset.sha256 !== core.sha256 ||
    subset.excluded !== 88 ||
    !Array.isArray(subset.rsids) ||
    subset.rsids.length !== 22 ||
    !Number.isFinite(subset.log10_cpi)
  )
    throw new Error('Invalid GD22 subset')
  // Only these 22 predefined terms enter the log sum, regardless of row order.
  let log = 0
  for (const [i, m] of core.markers.entries()) {
    const row = model.rows.find((r) => r.rsid === m.rsid)
    if (m.rsid !== subset.rsids[i] || !row) throw new Error('Invalid GD22 marker')
    log += Math.log10(row.pi)
  }
  if (Math.abs(log - subset.log10_cpi) > 1e-8 || !Number.isFinite(10 ** log) || 10 ** log === 0)
    throw new Error('Invalid GD22 total')
  return log
}
export function modelSummary(model: Model, assembly: string, trio: boolean, en: boolean, pair?: FixedPair) {
  const l = (a: string, b: string) => (en ? b : a)
  const reason: Record<Status, string> = {
    individual_only: l(
      '完整位点已通过筛选，仅在本页显示各位点 PI。',
      'Complete panel. Individual PI values are available on screen only.',
    ),
    ok: l('满足本模型的数据条件。', 'Data requirements for this model met.'),
    missing: l('位点缺失、重复或未通过质控。', 'Missing, duplicate or low-quality calls.'),
    mismatch: l('位点的参考或替代等位基因不匹配。', 'Reference or alternate allele mismatch.'),
    incompatible: l(
      '发现遗传不一致，需复核样本与分型。',
      'Inheritance inconsistency. Check samples and genotype calls.',
    ),
    identical: l(
      '两份样本在组合中的分型完全相同，需排查重复。',
      'Two samples agree on every panel marker. Rule out duplicates.',
    ),
    insufficient: l('位点组合不足两个标记。', 'Fewer than two markers in the panel.'),
  }
  const { id, sha256, status, expected, complete, rows, log10_cpi: log } = model
  const multiple = model.multiple_per_chromosome
  const passing = status === 'ok' || status === 'individual_only'
  if (
    typeof status !== 'string' ||
    typeof sha256 !== 'string' ||
    !/^[a-f0-9]{64}$/.test(sha256) ||
    id !== sha256 ||
    assembly !== model.assembly ||
    !Number.isInteger(expected) ||
    !Number.isInteger(complete) ||
    expected < 1 ||
    typeof multiple !== 'boolean' ||
    expected > (multiple ? 128 : 22) ||
    (multiple && expected < 2) ||
    (status === 'ok' && multiple) ||
    (status === 'individual_only' && !multiple) ||
    (status === 'ok' ? !Number.isFinite(log) : log !== null) ||
    complete < 0 ||
    complete > expected ||
    !Object.prototype.hasOwnProperty.call(reason, status) ||
    !Array.isArray(rows) ||
    (passing ? complete !== expected || expected < 2 || rows.length !== expected : rows.length !== 0)
  )
    throw new Error('Invalid model')
  const sites = new Set<string>(),
    chromosomes = new Set<string>(),
    names = new Set<string>()
  const fmt = (v: number) => Number(v.toPrecision(6)).toString()
  let sum = 0
  const table = rows.map((r) => {
    const chrom = /^(?:chr)?([1-9]|1[0-9]|2[0-2])$/.exec(r.chrom)?.[1]
    if (
      !chrom ||
      sites.has(chrom + ':' + r.pos) ||
      names.has(r.rsid) ||
      typeof r.rsid !== 'string' ||
      !markerId.test(r.rsid) ||
      !Number.isSafeInteger(r.pos) ||
      r.pos < 1 ||
      ![r.alt_frequency, r.numerator, r.denominator, r.pi].every((v) => Number.isFinite(v) && v > 0) ||
      r.alt_frequency >= 1 ||
      r.numerator > 1 ||
      r.denominator > 1 ||
      Math.abs(r.numerator / r.denominator / r.pi - 1) > 1e-8
    )
      throw new Error('Invalid likelihood')
    sites.add(chrom + ':' + r.pos)
    chromosomes.add(chrom)
    names.add(r.rsid)
    return [r.rsid, chrom + ':' + r.pos, fmt(r.alt_frequency), fmt(r.numerator), fmt(r.denominator), fmt(r.pi)]
  })
  const hasRepeats = chromosomes.size < rows.length
  if (passing && multiple !== hasRepeats) throw new Error('Invalid marker layout')
  if (status === 'ok') for (const row of rows) sum += Math.log10(row.pi)
  if (log !== null && (Math.abs(log - sum) > 1e-8 || !Number.isFinite(10 ** log) || 10 ** log === 0))
    throw new Error('Inconsistent CPI')
  const fixedLog = subsetLog(model, pair)
  const subtotal = fixedLog !== null
  if (subtotal) {
    const members = new Set(pair!.core.markers.map((m) => m.rsid))
    for (const row of table) row.push(members.has(row[0]) ? l('计入', 'Included') : l('不计入', 'Excluded'))
  }
  const notes = [
    pair
      ? l(
          'GD110 全部 110 个位点须通过质控。基础 CPI 只采用预先固定的 GD22，每条常染色体一个标记。其余 88 个不累计。',
          'All 110 GD110 sites must pass quality checks. Baseline CPI uses only the fixed GD22 subset, one site per autosome. The other 88 are excluded.',
        )
      : multiple
        ? l(
            '仅统计预选位点。部分标记位于同一染色体，独立性未经验证，不计算 CPI 或其对数。',
            'Panel sites only. Some markers share a chromosome. Independence is unverified, so CPI and its logarithm are withheld.',
          )
        : l(
            '本报告所有统计仅涉及预选位点。每条常染色体最多一个标记。缺失或不一致时不剔除位点凑算指数。',
            'All report statistics cover only preselected markers, at most one per autosome. No dropping missing or inconsistent sites to obtain an index.',
          ),
    l(
      'H1 假设 B 为 A 的一方生物学家长。H2 用所选人群中随机、无亲缘关系的人替代 B。',
      'H1 assumes B is a biological parent of A. H2 replaces B with a random unrelated person from the selected population.',
    ),
    trio
      ? l(
          '两种假设都以 C 为另一方家长，按 C 的分型计算。',
          'Both hypotheses condition on C as the other parent and use C’s genotype.',
        )
      : l(
          '另一方家长未知，按相同人群频率平均。',
          'The other parent is unobserved and averaged over the same population.',
        ),
    pair
      ? l(
          'PI 是两种假设下子代分型的条件概率比。GD22 假设位点独立。因同一染色体的标记可能连锁，不能累乘全部 110 个 PI。',
          'PI compares conditional probabilities of the offspring genotype. GD22 assumes independent sites. Linkage may affect markers on the same chromosome. Never combine all 110 PIs.',
        )
      : multiple
        ? l(
            'PI 比较 H1 与 H2 下观察到子代分型的条件概率。各位点单独解读，请勿将 PI 相乘。',
            'PI compares conditional probabilities of the observed offspring genotype under H1 and H2. Review sites separately. Do not multiply the values.',
          )
        : l(
            '单个位点亲权指数 PI 是两种假设下观察到子代分型的条件概率比。累计指数 CPI 是各位点 PI 的乘积。',
            'PI is the ratio of conditional probabilities of the observed offspring genotype under H1 and H2. CPI multiplies the individual marker PIs.',
          ),
    multiple
      ? l(
          '假设随机婚配且人群频率适用，未建模突变、分型错误、近亲或人群分层。合并样本可能掩盖人群差异。',
          'Assumes random mating and applicable frequencies. Mutations, calling errors, close kin and population structure are unmodeled. Pooling can obscure subgroup differences.',
        )
      : l(
          '假设位点独立、随机婚配、频率适用。未建模突变、分型错误、近亲或人群亚结构。有限样本及合并群体的差异可能影响结果。',
          'Assumes independent markers, random mating and applicable frequencies. Mutations, call errors, relatedness and population structure are not modeled. Finite samples and population pooling add uncertainty.',
        ),
    l(
      '研究演示，未经法医验证。指数不能当作亲子概率，不能据此确认或排除亲子关系。',
      'Research demonstration without forensic validation. Indices do not give a parentage probability and cannot establish or exclude parentage.',
    ),
  ]
  return {
    title: l('预选位点 · 亲权指数研究', 'Preselected panel · Parentage indices'),
    subsetSha: subtotal ? pair!.core.sha256 : null,
    badge: subtotal
      ? l('已核对预设 GD22 子集。', 'Fixed GD22 subset verified.')
      : model.subset_status === 'identical'
        ? l('GD22 有样本分型完全相同，暂不计算累计指数。', 'Matching GD22 profiles. Combined index withheld.')
        : passing
          ? reason[status]
          : l('未计算指数。', 'Indices withheld. ') + reason[status],
    coverage: l('完整位点', 'Complete sites') + '  ' + complete + ' / ' + expected,
    sha256,
    metrics: subtotal
      ? [
          ['GD22 CPI', fmt(10 ** fixedLog)],
          ['GD22 log10(CPI)', fmt(fixedLog)],
        ]
      : !multiple && log !== null
        ? [
            ['CPI', fmt(10 ** log)],
            ['log10(CPI)', fmt(log)],
          ]
        : [],
    headers: ['rsID', l('位置', 'Locus'), 'AF', 'P(A | H1)', 'P(A | H2)', 'PI', ...(subtotal ? ['GD22'] : [])],
    rows: table,
    notes,
  }
}
