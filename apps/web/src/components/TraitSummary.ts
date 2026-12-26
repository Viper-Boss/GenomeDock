// SPDX-License-Identifier: AGPL-3.0-only
import { eyeBand, percent } from './TraitCalibration'
import { validPrediction, type Prediction } from './TraitPrediction.vue'
import { topics } from '../views/TraitsLibrary'

type Marker = {
  rs: string
  status: string
  genotype: string | null
  dp: number | null
  gq: number | null
  qual: number | null
}
export type TraitResult = { topic: string; assembly: string; edition: number; prediction: Prediction; rows: Marker[] }
export type Card = { title: string; summary: string; detail: string; source: string; called: number; expected: number }
export type Report = { assembly: string; en: boolean; cards: Card[]; usable: number; expected: number; date: string }

const markers: Record<string, string[]> = {
  blood: ['rs8176746', 'rs8176747', 'rs8176719'],
  hair: ['rs1805007', 'rs1805008', 'rs1805009', 'rs16891982', 'rs1426654', 'rs12913832'],
  eyes: ['rs12913832', 'rs1800407', 'rs12896399', 'rs16891982', 'rs1393350', 'rs12203592'],
  texture: ['rs3827760', 'rs11803731'],
  earwax: ['rs17822931'],
  lactose: ['rs4988235'],
  height: ['rs724016', 'rs1042725', 'rs4896582', 'rs10946808'],
  skin: ['rs16891982', 'rs1426654', 'rs2424984'],
  alcohol: ['rs671', 'rs1229984'],
}
const failures = ['quality', 'duplicate', 'missing', 'genotype', 'contig', 'mismatch']
// Only the presentation fields below reach the renderer. Never pass through a
// profile alias, file path, sample identifier, genotype or individual call.
export function summarize(reports: TraitResult[], en: boolean, now = new Date()): Report {
  const l = (a: string, b: string) => (en ? b : a)
  const assembly = reports[0]?.assembly
  if (reports.length !== topics.length || !['GRCh37', 'GRCh38'].includes(assembly)) throw Error('Invalid batch')
  const unique = new Map<string, Marker>()
  const cards = topics.map(({ id, label }) => {
    const report = reports.find((x) => x.topic === id)
    if (
      !report ||
      report.assembly !== assembly ||
      report.edition !== (id === 'eyes' ? 3 : ['skin', 'height'].includes(id) ? 4 : 2) ||
      !validPrediction(id, report.prediction, ['skin', 'height'].includes(id) ? report.rows : undefined) ||
      report.rows.length !== markers[id].length
    )
      throw Error('Invalid topic')
    const p = report.prediction
    const flags = markers[id].map((rs) => {
      const row = report.rows.find((x) => x.rs === rs)
      if (!row) throw Error('Missing marker')
      const previous = unique.get(rs)
      if (
        previous &&
        (previous.status !== row.status ||
          previous.genotype !== row.genotype ||
          previous.dp !== row.dp ||
          previous.gq !== row.gq ||
          previous.qual !== row.qual)
      )
        throw Error('Inconsistent marker')
      unique.set(rs, row)
      if (row.status === 'called') {
        if (
          !row.genotype ||
          !Number.isInteger(row.dp) ||
          Number(row.dp) < 10 ||
          !Number.isInteger(row.gq) ||
          Number(row.gq) < 30 ||
          !Number.isFinite(row.qual) ||
          Number(row.qual) < 30
        )
          throw Error('Invalid quality')
        return true
      }
      if (!failures.includes(row.status) || row.genotype !== null) throw Error('Invalid call')
      return false
    })
    const called = flags.filter(Boolean).length
    const expected = flags.length
    const common = { title: label[en ? 1 : 0], called, expected }
    const unknown = l('资料不足', 'Insufficient data')
    if (id === 'blood') {
      if (p.candidate && called !== expected) throw Error('Incomplete ABO')
      const msg =
        p.reason === 'phase'
          ? l('相位不明', 'Unresolved phase')
          : p.reason === 'conflict'
            ? l('标记组合冲突', 'Conflicting markers')
            : unknown
      return {
        ...common,
        summary: p.candidate ? l('常见 ABO 候选 · ', 'Common ABO candidate · ') + p.candidate : msg,
        detail: l(
          '三标记未覆盖稀有亚型、其他基因和 RhD。不能用于输血、配血或临床判断。',
          'Three markers cannot resolve rare subgroups, other genes or RhD. Do not use for medical care or transfusion.',
        ),
        source: 'ABO   /   PMC12432810 · PMC3732019',
      }
    }
    if (id === 'eyes') {
      if (p.scores && called !== expected) throw Error('Incomplete iris')
      const names = en ? ['Blue', 'Intermediate', 'Brown'] : ['蓝色', '中间色', '棕色']
      const winner = p.scores?.findIndex((x) => x >= 0.7) ?? -1
      const band = eyeBand(p.scores)
      const scores = p.scores?.map((x, i) => names[i] + ' ' + (x * 100).toFixed(1) + '%').join('  ·  ')
      return {
        ...common,
        summary: p.scores ? (names[winner] ?? l('没有明显倾向', 'Inconclusive')) : unknown,
        detail:
          (scores ? scores + '\n' : '') +
          (band
            ? 'EUREYE ' +
              band.range +
              ' · ' +
              band.hits +
              '/' +
              band.n +
              ' (' +
              percent(band.rate) +
              ') ' +
              l(
                '欧洲队列实测一致。仅分组参考，不代表个人准确率。',
                'agreement in Europe. Group only, not personal accuracy.',
              )
            : l(
                '70% 为显示阈值。当前结果不提供分段校准。得分不代表个人准确率。',
                '70% display threshold. No cohort estimate here. Scores do not measure personal accuracy.',
              )),
        source: 'IrisPlex   /   PMID 20947461 · 21813346',
      }
    }
    if (id === 'hair') {
      if ((p.pigment != null && !flags.slice(3).every(Boolean)) || (p.red && !flags.slice(0, 3).every(Boolean)))
        throw Error('Incomplete hair')
      const red =
        p.red && 'cases' in p.red
          ? l('红发队列计数 ', 'Red hair cohort ') +
            p.red.cases +
            ' / ' +
            p.red.total +
            l('，不能当作个人概率。', ' is not a personal probability.')
          : l('红发证据不足。', 'Red hair evidence unavailable.')
      return {
        ...common,
        summary:
          p.pigment == null
            ? l('深浅资料不足', 'Shade unavailable')
            : l('色素模型值 ', 'Pigment score ') + p.pigment.toFixed(1),
        detail:
          l(
            '模型范围 4486.6–18534.4，越高估计越深。测试集 R² 为 0.252，不能确定发色。',
            'Higher values suggest darker hair (4486.6–18534.4). Test R² 0.252. Exact colour is uncertain.',
          ) +
          ' ' +
          red,
        source: 'Valenzuela 2011 · Table 3   /   Morgan 2018 · Supplementary Table 2',
      }
    }
    if (p.reason === null && called !== expected) throw Error('Incomplete marker set')
    const terms: Record<string, [string, string]> = {
      height: [l('四位点身高差值', 'Four-site height contrast'), 'Lettre 2008 · Table 1 (subset)   /   PMC2687076'],
      skin: [
        l('上臂内侧明度估计', 'Inner arm lightness'),
        'Valenzuela 2011 · Table 3   /   doi 10.4172/2157-7145.1000139',
      ],
      alcohol: [
        l('乙醇与乙醛代谢', 'Ethanol and acetaldehyde'),
        'ALDH2 · ADH1B   /   PMID 23909789 · 3885259 · 6378668',
      ],
      texture: [l('发丝粗细与卷曲', 'Thickness and curl'), 'EDAR · TCHH   /   PMID 18704500 · PMC2775823'],
      earwax: [l('干湿类型关联', 'Wet and dry patterns'), 'ABCC11   /   PMID 16444273'],
      lactose: [l('成年乳糖酶活性', 'Adult lactase activity'), 'MCM6 · LCT   /   PMID 11788828 · 17159977'],
    }
    return {
      ...common,
      summary: p.reason ? unknown : terms[id][0],
      detail: en ? p.summary_en! : p.summary_zh!,
      source: terms[id][1],
    }
  })
  return {
    assembly,
    en,
    cards,
    usable: [...unique.values()].filter((x) => x.status === 'called').length,
    expected: unique.size,
    date: now.toISOString().slice(0, 19).replace('T', ' ') + ' UTC',
  }
}
