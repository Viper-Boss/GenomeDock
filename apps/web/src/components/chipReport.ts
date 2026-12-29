// SPDX-License-Identifier: AGPL-3.0-only
import type { Summary } from './KinshipReport'
import type { AlignmentFormat } from './kinshipFiles'
import { filterSummary, variantOnly, type Calls, type FilterCounts } from './callNotes'

export const formats = { wegene: 'WeGene', '23andme': '23andMe', ancestry: 'AncestryDNA' }
export type Format = keyof typeof formats
export type Build = 'GRCh37' | 'GRCh38'
export type Chip = { format: Format; path: string; assembly: Build; measured: boolean; forward: true }
const fields = ['records', 'eligible', 'missing', 'unsupported', 'imputed', 'duplicates', 'unconfirmed'] as const
type ChipStats = Record<(typeof fields)[number], number> & {
  format: Format
  assembly: Build
  assembly_in_header: boolean
  source: 'declared' | 'labeled' | 'unknown' | 'mixed'
}
export type Preview = ChipStats & { token: string }
const wgsFields = ['records', 'eligible', 'missing', 'unsupported', 'filtered', 'low_quality', 'unpaired'] as const
type WgsStats = Record<(typeof wgsFields)[number], number>
const counts = ['comparable', 'ibs0', 'ibs1', 'ibs2'] as const
type Counts = Record<(typeof counts)[number], number>
export type ChipCoverageRow = {
  chrom: number
  targets: number
  eligible: number
  comparable: number
  uncovered: number
}
export type ChipResult = Counts & {
  assembly: Build
  left: ChipStats
  right: ChipStats | null
  wgs: WgsStats | null
  wgs_calls?: Calls
  filter?: FilterCounts
  alignment?: { format: AlignmentFormat; uncovered: number } | null
  coverage?: ChipCoverageRow[] | null
  resumed?: number
  incompatible: number
  represented: number
  per_chromosome: (Counts & { chrom: number })[]
}

function check(ok: boolean) {
  if (!ok) throw new Error('Invalid comparison')
}
function validCount(n: number) {
  return Number.isSafeInteger(n) && n >= 0
}
function match(stats: ChipStats, expected: ChipStats) {
  check(stats.format === expected.format && stats.assembly === expected.assembly &&
    stats.assembly_in_header === expected.assembly_in_header && stats.source === expected.source &&
    fields.every((k) => stats[k] === expected[k]))
}

export function verifyPreview(r: Preview, chip: Chip) {
  check(typeof r.token === 'string' && !!r.token && r.format === chip.format && r.assembly === chip.assembly)
  check(typeof r.assembly_in_header === 'boolean' && fields.every((k) => validCount(r[k]) && r[k] <= r.records))
  check(r.records > 0 && r.records === r.eligible + r.missing + r.unsupported + r.imputed + r.unconfirmed + r.duplicates)
  check(['declared', 'labeled', 'unknown', 'mixed'].includes(r.source))
  if (r.source === 'declared') check(chip.measured)
  if (r.source === 'unknown' || r.source === 'mixed') check(r.eligible === 0)
  return r
}

export function sourceName(r: ChipStats, en: boolean) {
  switch (r.source) {
    case 'declared': return en ? 'Direct calls confirmed by user' : '由用户确认仅含实测'
    case 'labeled': return en ? 'Direct calls selected by row label' : '按行标记筛选实测'
    case 'mixed': return en ? 'Mixed data cannot be separated' : '实测与推算无法分离'
    case 'unknown': return en ? 'Unknown call provenance' : '无法确认分型来源'
  }
}

function checkCounts(r: Counts) {
  check(counts.every((k) => validCount(r[k])) && r.comparable === r.ibs0 + r.ibs1 + r.ibs2)
}

function checkCoverage(r: ChipResult) {
  const rows = r.coverage
  if (r.resumed !== undefined) {
    check(!!r.alignment && Array.isArray(rows) && validCount(r.resumed) && r.resumed <= rows.length)
  }
  // Older reports have totals only. Never synthesize chromosome coverage
  // from per_chromosome, which omits targets with no comparable calls.
  if (rows == null) return
  check(!!r.alignment && !!r.wgs && Array.isArray(rows) && rows.length <= 22)
  const compared = new Map(r.per_chromosome.map((row) => [row.chrom, row.comparable]))
  const seen = new Set<number>()
  for (const row of rows) {
    check(validCount(row.chrom) && row.chrom >= 1 && row.chrom <= 22 && !seen.has(row.chrom))
    seen.add(row.chrom)
    check(validCount(row.targets) && row.targets > 0 && validCount(row.eligible) && row.eligible <= row.targets)
    check(validCount(row.comparable) && row.comparable <= row.eligible && row.comparable === (compared.get(row.chrom) ?? 0))
    check(validCount(row.uncovered) && row.uncovered <= row.targets - row.eligible)
  }
  const sum = (k: Exclude<keyof ChipCoverageRow, 'chrom'>) => rows.reduce((n, row) => n + row[k], 0)
  check(sum('targets') === r.wgs!.records && sum('eligible') === r.wgs!.eligible &&
    sum('comparable') === r.comparable && sum('uncovered') === r.alignment!.uncovered)
}

// Validate against both previews before rendering. Only numbers and fixed
// labels reach the shared PDF renderer. No tokens, paths, sample or marker IDs.
export function chipSummary(
  r: ChipResult, left: Preview, right: Preview | undefined, en: boolean, date: Date, alignment?: AlignmentFormat,
  allowUnfiltered = false,
): Summary {
  check(r.assembly === left.assembly && ['GRCh37', 'GRCh38'].includes(r.assembly))
  match(r.left, left)
  checkCounts(r)
  const overlap = r.comparable + r.incompatible
  check(validCount(r.incompatible) && validCount(r.represented) && overlap <= r.left.eligible)
  if (alignment) {
    check(!right && (alignment === 'bam' || alignment === 'cram') && r.alignment?.format === alignment)
    check(validCount(r.alignment!.uncovered) && r.alignment!.uncovered <= r.wgs!.missing && r.wgs!.records === left.eligible)
  } else {
    check(r.alignment == null)
  }
  if (right) {
    check(r.wgs === null && !!r.right && r.right.assembly === r.assembly && overlap <= r.right.eligible)
    match(r.right!, right)
  } else {
    const b = r.wgs!
    check(r.right === null && wgsFields.every((k) => validCount(b[k]) && b[k] <= b.records))
    check(overlap <= b.eligible && b.eligible === r.comparable + b.unpaired &&
      b.records === b.filtered + b.missing + b.low_quality + b.unsupported + b.eligible)
  }
  const seen = new Set<number>()
  check(Array.isArray(r.per_chromosome) && r.per_chromosome.length <= 22)
  for (const row of r.per_chromosome) {
    checkCounts(row)
    check(validCount(row.chrom) && row.chrom >= 1 && row.chrom <= 22 && !seen.has(row.chrom))
    seen.add(row.chrom)
  }
  check(r.per_chromosome.filter((c) => c.comparable > 0).length === r.represented)
  for (const k of counts) check(r.per_chromosome.reduce((sum, c) => sum + c[k], 0) === r[k])
  checkCoverage(r)
  if (alignment || right) check(!allowUnfiltered && r.filter == null && r.wgs_calls == null)
  if (r.filter) check(overlap + r.filter.pair_candidates - r.filter.pair_used <= left.eligible)
  const filtering = r.wgs && !alignment
    ? filterSummary(r.filter, [r.wgs], r.wgs_calls ? [r.wgs_calls] : undefined, r.comparable, 0, allowUnfiltered, false, en)
    : null
  const limited = !!r.wgs && variantOnly(r.wgs_calls, r.wgs.eligible)

  const l = (zh: string, english: string) => en ? english : zh
  const fmt = (n: number) => n.toLocaleString(en ? 'en-US' : 'zh-CN')
  // Zero is a finding only if the VCF lists reference calls at all.
  const opposite = (n: number) => (n || !limited ? fmt(n) : '—')
  const b = r.right ?? r.wgs!
  const chipNote = (s: ChipStats) =>
    formats[s.format] + ' · ' + sourceName(s, en) + ' · ' +
    (s.assembly_in_header ? l('文件头标明版本', 'Build in header') : l('用户指定版本', 'User-specified build'))
  const quality = (s: ChipStats) => fmt(s.imputed + s.unconfirmed + s.duplicates)
  const sourceB = right ? chipNote(right) : alignment
    ? alignment.toUpperCase() + l(
        ' · 仅扫描 A 的实测候选位点。缺失中有 ' + fmt(r.alignment!.uncovered) + ' 个位点未返回记录（含无合格覆盖）。未覆盖不推定为 0/0。',
        ' · Targets are eligible A sites. Missing calls include ' + fmt(r.alignment!.uncovered) + ' sites without a record, including sites without usable coverage. Never assume 0/0 for uncovered sites.',
      )
    : l('单样本 VCF · 二倍体 GT、GQ ≥ 20、DP ≥ 10。仅记录变异的 VCF 会产生选择偏差。', 'Single-sample VCF · Diploid GT, GQ ≥ 20, DP ≥ 10. Variant-only VCFs bias the comparison.')
  const metrics = [
    [l('可比位点', 'Comparable sites'), fmt(r.comparable)],
    [l('不共享 · IBS0', 'None shared · IBS0'), opposite(r.ibs0)],
    [l('共享一个 · IBS1', 'One shared · IBS1'), fmt(r.ibs1)],
    [l('共享两个 · IBS2', 'Two shared · IBS2'), fmt(r.ibs2)],
  ]
  const general = !r.comparable
    ? l('没有可比位点。请检查参考版本、分型范围和质量。', 'No comparable sites. Review builds, coverage and quality.')
    : r.ibs2 === r.comparable
      ? l('全部可比位点一致。请检查是否重复使用了同一样本，或重合位点过少。', 'All compared calls agree. Check for duplicate samples and limited overlap.')
      : r.represented < 22
        ? l('部分常染色体缺少可比位点，证据不足。', 'Some autosomes lack comparable sites. Evidence is insufficient.')
        : ''
  return {
    filtering,
    title: l('芯片双样本位点比较', 'Two-sample chip comparison'),
    date: date.toISOString().slice(0, 19).replace('T', ' ') + ' UTC',
    assembly: r.assembly,
    scope: l('存在可比位点的常染色体', 'Autosomes with comparable sites') + '  ' + r.represented + ' / 22',
    counts: r.comparable ? metrics : metrics.slice(0, 1),
    warning: [
      r.comparable && limited
        ? l('B 几乎没有可用的 0/0 记录（须写明 ALT），IBS0 会偏低。“—”表示无法判断。', 'Almost no usable 0/0 records (ALT required) in B. IBS0 is understated. A dash means unknown.')
        : '',
      general,
    ].filter(Boolean).join('\n'),
    labels: [l('质量检查', 'Quality review'), 'A · ' + formats[left.format], 'B · ' + (right ? formats[right.format] : alignment?.toUpperCase() ?? 'WGS')],
    rows: [
      [alignment ? l('芯片记录 / 扫描目标', 'Chip records / targets') : l('读取记录', 'Records read'), fmt(left.records), fmt(b.records)],
      [l('缺失分型', 'Missing calls'), fmt(left.missing), fmt(b.missing)],
      [l('不支持的记录', 'Unsupported'), fmt(left.unsupported), fmt(b.unsupported)],
      [l('推算、来源未知或重复', 'Imputed, unknown or duplicate'), quality(left), right ? quality(right) : '—'],
      [alignment ? l('过滤、深度或质量不符', 'Filtered, depth or quality') : l('过滤或质量不足', 'Filtered or low quality'), '—', r.wgs ? fmt(r.wgs.filtered + r.wgs.low_quality) : '—'],
      [l('符合条件', 'Eligible'), fmt(left.eligible), fmt(b.eligible)],
      [l('符合条件但未配对', 'Eligible but unmatched'), fmt(left.eligible - r.comparable), fmt(b.eligible - r.comparable)],
    ],
    limits: l(
      '仅供研究。重合位点过少时证据不足，样本来源或分型误差也会影响计数。无法确认或排除亲子关系，不能用于司法鉴定，请由有资质的机构复核。',
      'Research only. Sparse overlap gives insufficient evidence. Sample provenance and call errors also affect counts. Cannot establish or exclude parentage or serve as legal evidence. Seek accredited review.',
    ),
    method: alignment ? l(
      '只比较同版本正链常染色体单碱基位点。由读段估计分型，MAPQ、BQ 均 ≥ 20，DP 为 10–250，最优与次优 PL 差 ≥ 20，非参考型另需 GQ ≥ 20。未通过的位点保留为未知。',
      'Forward-strand autosomal sites on the same build only. Calls from reads require MAPQ and BQ ≥ 20, DP 10–250 and a gap ≥ 20 between the two best PLs. Non-reference calls also require GQ ≥ 20. Failed calls remain unknown.',
    ) : l(
      '仅计两份数据都明确分型的同版本正链常染色体单碱基位点。芯片来源与方向依赖导出说明和用户核对。缺失始终视为未知。',
      'Only explicit autosomal single-base calls on the same build and forward strand are compared. Chip provenance and strand rely on export documentation and user review. Missing calls remain unknown.',
    ),
    notes: [
      'A · ' + chipNote(left),
      'B · ' + sourceB,
      l('因等位基因不兼容而排除的重合位点 ', 'Overlapping sites excluded for incompatible alleles ') + fmt(r.incompatible),
      l('IBS0、IBS1、IBS2 分别统计两份分型共享 0、1、2 个等位基因的位点数，不能折算成亲子概率。', 'IBS0, IBS1 and IBS2 count sites sharing zero, one or two alleles. They cannot be converted into a parentage probability.'),
    ],
    cols: [l('染色体', 'Chromosome'), l('可比位点', 'Compared'), 'IBS0', 'IBS1', 'IBS2'],
    chromRows: r.per_chromosome.map((c) => [String(c.chrom), ...counts.map((k) => k === 'ibs0' ? opposite(c[k]) : fmt(c[k]))]),
    model: null, linkage: null, joint: null, trioCounts: [], trioWarning: '',
  }
}
