// SPDX-License-Identifier: AGPL-3.0-only
import { modelSummary, type Model, type FixedPair } from './KinshipModel'
import { linkageSummary, type LinkageInput } from './KinshipLinkage'
import { jointSummary, type JointStudy } from './KinshipJoint'
import { validCalls, variantOnly, type Calls } from './callNotes'
type Stats = Record<
  'records' | 'eligible' | 'filtered' | 'missing' | 'low_quality' | 'unsupported' | 'unpaired',
  number
>
export interface Comparison {
  model?: Model | null
  assembly: string
  chromosomes: number
  represented: number
  third: Stats | null
  trio_comparable: number
  mendel_errors: number
  known_ibs0: number
  per_chromosome: {
    chrom: string
    comparable: number
    ibs0: number
    trio_comparable: number
    mendel_errors: number
    known_ibs0: number
  }[]
  calls?: Calls[]
  left: Stats
  right: Stats
  comparable: number
  ibs0: number
  ibs1: number
  ibs2: number
  identical: boolean
}

// Only aggregate numbers, fixed labels and a locally generated date reach the PDF.
export function summary(
  r: Comparison,
  en: boolean,
  finished: Date,
  pair?: FixedPair,
  linkage?: LinkageInput,
  joint?: JointStudy,
) {
  if ((linkage && joint) || (r.model?.linkage !== undefined && r.model?.joint !== undefined))
    throw new Error('Choose a single linkage study')
  const l = (zh: string, english: string) => (en ? english : zh)
  const metrics: [keyof Stats, string][] = [
    ['records', l('读取记录', 'Records read')],
    ['unsupported', l('不支持的记录', 'Unsupported records')],
    ['filtered', l('未通过过滤', 'Did not pass filters')],
    ['missing', l('缺少数据', 'Missing data')],
    ['low_quality', l('质量或深度不足', 'Low quality or depth')],
    ['eligible', l('符合条件', 'Eligible')],
    ['unpaired', l('符合条件但未配对', 'Eligible but unmatched')],
  ]
  const fmt = (n: number) => {
    if (!Number.isSafeInteger(n) || n < 0) throw new Error('Invalid count')
    return n.toLocaleString('en-US')
  }
  if (
    !['GRCh37', 'GRCh38', 'sandbox'].includes(r.assembly) ||
    (r.model &&
      ((r.model.multiple_per_chromosome
        ? r.model.expected <= r.chromosomes
        : r.model.expected !== r.chromosomes) ||
        r.model.complete > (r.third ? r.trio_comparable : r.comparable) ||
        r.comparable > r.model.expected ||
        r.per_chromosome.some(
          (chr) => chr.comparable > (r.model!.multiple_per_chromosome ? r.model!.expected : 1),
        ))) ||
    r.chromosomes > 22 ||
    r.chromosomes < 1 ||
    r.represented > r.chromosomes ||
    r.represented > r.comparable ||
    (r.represented === 0) !== (r.comparable === 0) ||
    r.ibs0 + r.ibs1 + r.ibs2 !== r.comparable ||
    r.identical !== (r.comparable > 0 && r.ibs2 === r.comparable) ||
    [r.left, r.right].some((s) => s.eligible !== s.unpaired + r.comparable || s.eligible > s.records)
  )
    throw new Error('Invalid comparison')
  const assembly =
    r.assembly === 'sandbox'
      ? l('合成练习 · 非人类标准参考', 'Synthetic exercise · nonstandard reference')
      : r.assembly
  const people = [r.left, r.right, ...(r.third ? [r.third] : [])]
  if (
    r.calls &&
    (r.calls.length !== people.length || !r.calls.every((c, i) => validCalls(c, people[i].eligible)))
  )
    throw new Error('Invalid call counts')
  const names = ['A', 'B', 'C']
  // On a complete marker panel every site was called, so no 0/0 is a finding.
  const complete = !!r.model && r.model.complete === r.model.expected
  const limited = people.map((s, i) => !complete && variantOnly(r.calls?.[i], s.eligible))
  // Zero is a finding only if both files could have shown a mismatch.
  const opposite = (n: number, other: number) => (n || !(limited[0] || limited[other]) ? fmt(n) : '—')
  const counts = [
    [l('可比位点', 'Comparable sites'), fmt(r.comparable)],
    [l('不共享 · IBS0', 'None shared · IBS0'), opposite(r.ibs0, 1)],
    [l('共享一个 · IBS1', 'One shared · IBS1'), fmt(r.ibs1)],
    [l('共享两个 · IBS2', 'Two shared · IBS2'), fmt(r.ibs2)],
  ]
  const general = !r.comparable
    ? l(
        '没有可比位点。请检查两份文件的检测范围、质量和过滤条件。',
        'No comparable sites. Check the tested regions, call quality and filters in both files.',
      )
    : r.identical
      ? l(
          '所有可比位点的基因型一致。请排查重复样本或可比位点过少。',
          'All comparable calls agree. Check for duplicate samples or too few shared sites.',
        )
      : r.assembly === 'sandbox'
        ? l('仅供合成练习，不能用于评估亲子关系。', 'Synthetic exercise only. Cannot assess parentage.')
        : r.represented < r.chromosomes || (!r.model && r.chromosomes < 22)
          ? l('部分常染色体没有可比数据。', 'Some autosomes have no comparable sites.')
          : ''
  // C has no part in the A/B counts. It is named with the trio check instead.
  const list = names.filter((_, i) => limited[i])
  const ab = list.filter((name) => name !== 'C')
  const warning = [
    r.comparable && ab.length
      ? l(
          ab.join('、') + ' 几乎没有可用的 0/0 记录（须写明 ALT），IBS0 会偏低。“—”表示无法判断。',
          'Almost no usable 0/0 records (ALT required) in ' +
            ab.join(', ') +
            '. IBS0 is understated. A dash means unknown.',
        )
      : '',
    general,
  ]
    .filter(Boolean)
    .join('\n')
  const trio = !!r.third
  if (
    r.trio_comparable > r.comparable ||
    r.mendel_errors > r.trio_comparable ||
    r.known_ibs0 > r.mendel_errors ||
    (r.third && r.third.eligible !== r.trio_comparable + r.third.unpaired) ||
    (!trio && r.trio_comparable !== 0) ||
    r.per_chromosome.length !== r.chromosomes ||
    r.per_chromosome.filter((row) => row.comparable > 0).length !== r.represented ||
    (['comparable', 'ibs0', 'trio_comparable', 'mendel_errors', 'known_ibs0'] as const).some(
      (key) => r.per_chromosome.reduce((sum, row) => sum + row[key], 0) !== r[key],
    ) ||
    r.per_chromosome.some(
      (row) =>
        row.ibs0 > row.comparable ||
        row.trio_comparable > row.comparable ||
        row.mendel_errors > row.trio_comparable ||
        row.known_ibs0 > row.mendel_errors,
    ) ||
    [r.left, r.right, r.third].some(
      (s) => s && s.records !== s.filtered + s.missing + s.low_quality + s.unsupported + s.eligible,
    )
  )
    throw new Error('Invalid trio')
  const seen = new Set<string>()
  const trioCounts = [
    [l('三方可比位点', 'Trio sites'), fmt(r.trio_comparable)],
    [l('遗传不一致', 'Mendel errors'), fmt(r.mendel_errors)],
    [l('A 与 C · IBS0', 'A and C · IBS0'), opposite(r.known_ibs0, 2)],
  ]
  const cols = [
    l('染色体', 'Chromosome'),
    l('双人位点', 'Pair sites'),
    'A/B IBS0',
    l('三人位点', 'Trio sites'),
    l('遗传不一致', 'Mendel errors'),
    'A/C IBS0',
  ]
  if (
    pair &&
    (!r.model ||
      r.chromosomes !== 22 ||
      (r.model.status === 'individual_only' &&
        (r.identical ||
          r.ibs0 !== 0 ||
          r.mendel_errors !== 0 ||
          r.per_chromosome.some(
            (chr) =>
              chr.comparable !==
              pair.full.markers.filter((m) => String(m.chromosome) === chr.chrom.replace(/^chr/, '')).length,
          ))))
  )
    throw new Error('Invalid GD110 quality summary')
  const model = r.model ? modelSummary(r.model, r.assembly, trio, en, pair) : null
  const notes = [
    l(
      'A 为子代，B 为待比较的父或母。IBS 表示基因型共有的等位基因数。每栏统计相应的位点数。',
      'A is the offspring and B the putative parent. IBS counts matching alleles in a pair of genotypes. Each category counts sites.',
    ),
    ...(trio
      ? [
          l(
            'C 为已知的另一方家长。三人检查只用三人均可比的位点。若子代基因型无法由 B 和 C 各传递一个等位基因组成，计作遗传不一致。A 和 C 的 IBS0 包含在此计数内。',
            'C is the known other parent. On trio sites only, a Mendel error means A cannot inherit one allele from each of B and C to form the observed genotype. A/C IBS0 is a subset of these errors.',
          ),
        ]
      : []),
    l(
      '未配对指通过筛选但未用于比较的记录。A 和 B 按双人范围统计，若有 C 则 C 按三人范围统计。',
      'Unmatched records passed quality filters but were not compared. A and B use the pair denominator. C uses the trio denominator.',
    ),
    l(
      '仅记录变异的 VCF 会偏向共有变异。缺失按未知处理。位点可能连锁，不能按相互独立的证据累乘。',
      'Variant-only VCFs bias the comparison towards shared variants. Missing data are unknown. Linked sites cannot be multiplied as independent evidence.',
    ),
    l(
      '未核验样本身份和采样过程。突变、分型错误、近亲或双胞胎均可能影响解读，请交有资质的机构复核。',
      'Identity and collection are unverified. Mutations, call errors, close relatives or twins may affect interpretation. Seek accredited review.',
    ),
    model
      ? model.notes[5]
      : l(
          '缺少验证过的位点组合与人群频率，未计算似然比、亲权指数（PI / CPI）或亲子概率。',
          'No validated marker panel or population frequencies. No likelihood ratio, PI, CPI or parentage probability was calculated.',
        ),
    l('方法背景，仅供参考，不代表符合鉴定标准。', 'Method background only. No claim of compliance.') +
      ' ISFG (2007, PMID 19083766) · PLINK 2.0 --mendel / IBS · GB/T 37223-2018',
    ...(r.calls?.some((c) => c.unfiltered)
      ? [
          l(
            '下列符合条件的记录未做过滤（FILTER 为“.”），只按 GQ 和 DP 筛选：',
            'Eligible records that were never filtered (FILTER is "."), selected by GQ and DP only: ',
          ) + r.calls.map((c, i) => names[i] + ' ' + fmt(c.unfiltered)).join(' · '),
        ]
      : []),
  ]
  return {
    model,
    joint: jointSummary(r.model?.joint, joint, pair, !!model?.subsetSha, en),
    linkage: linkageSummary(r.model?.linkage, linkage, pair, !!model?.subsetSha, en),
    trioCounts: trio ? trioCounts.slice(0, r.trio_comparable ? 3 : 1) : [],
    trioWarning: !trio
      ? ''
      : !r.trio_comparable
        ? l('无三方可比位点，无法检查遗传一致性。', 'No comparable trio sites for an inheritance check.')
        : r.mendel_errors
          ? list.length
            ? l(
                '存在遗传不一致记录。' + list.join('、') + ' 缺少 0/0 记录，计数偏低。请复核样本来源、分型和质量。',
                'Mendel errors observed, understated without 0/0 records in ' +
                  list.join(', ') +
                  '. Review samples and genotyping.',
              )
            : l(
                '存在遗传不一致记录。请复核样本来源、分型和质量。',
                'Mendel errors observed. Review sample origin, genotyping and quality.',
              )
          : list.length
            ? l(
                list.join('、') + ' 缺少 0/0 记录，会漏计遗传不一致，0 不能说明一致。',
                'Without 0/0 records in ' +
                  list.join(', ') +
                  ' Mendel errors are missed. Zero does not show consistency.',
              )
            : '',
    notes,
    cols: cols.slice(0, trio ? 6 : 3),
    chromRows: r.per_chromosome.map((row) => {
      const m = /^(?:chr)?([1-9]|1[0-9]|2[0-2])$/.exec(row.chrom)
      if (!m || seen.has(m[1])) throw new Error('Invalid chromosome')
      seen.add(m[1])
      return [
        m[1],
        fmt(row.comparable),
        row.comparable ? opposite(row.ibs0, 1) : '—',
        fmt(row.trio_comparable),
        row.trio_comparable ? fmt(row.mendel_errors) : '—',
        row.trio_comparable ? opposite(row.known_ibs0, 2) : '—',
      ].slice(0, trio ? 6 : 3)
    }),
    title: trio
      ? l('三人遗传一致性报告', 'Trio inheritance report')
      : l('双样本位点比较报告', 'Two-sample site comparison'),
    date: finished.toISOString().replace('T', ' ').slice(0, 19) + ' UTC',
    assembly,
    warning,
    scope:
      (model ? l('仅预选位点 · ', 'Panel only · ') : '') +
      l('有可比位点的常染色体', 'Autosomes with comparable sites') +
      '  ' +
      fmt(r.represented) +
      ' / ' +
      fmt(r.chromosomes),
    counts: r.comparable ? counts : counts.slice(0, 1),
    labels: [
      l('质量检查', 'Quality review'),
      l('A · 子代', 'A · Offspring'),
      l('B · 待比较', 'B · Putative'),
      ...(trio ? [l('C · 已知', 'C · Known')] : []),
    ],
    rows: metrics.map(([key, name]) => [
      name,
      fmt(r.left[key]),
      fmt(r.right[key]),
      ...(r.third ? [fmt(r.third[key])] : []),
    ]),
    method: l(
      '按常染色体序列 MD5 校验参考，比较位置、REF 和 ALT 一致的双等位单碱基位点。仅计 FILTER 为 PASS 或“.”（未做过滤）的二倍体 GT，要求 GQ ≥ 20、DP ≥ 10。',
      'Reference checked by autosomal MD5. Counts use biallelic single-base sites with matching position, REF and ALT. Requires FILTER PASS or "." (never filtered), diploid GT, GQ ≥ 20 and DP ≥ 10.',
    ),

    limits: l(
      '仅供研究。测序误差、样本来源和位点选择都会影响计数。没有经过验证的亲子判定阈值，无法确认或排除亲子关系，不可用于司法鉴定。有疑问请交有资质的机构复核。',
      'Research only. Sequencing errors, sample origin and site selection affect counts. No validated parentage threshold. This cannot establish or exclude parentage or serve as legal evidence. Seek accredited review.',
    ),
  }
}
export type Summary = ReturnType<typeof summary>
