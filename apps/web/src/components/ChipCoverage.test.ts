// SPDX-License-Identifier: AGPL-3.0-only
import { mount } from '@vue/test-utils'
import { nextTick } from 'vue'
import { afterEach, expect, it } from 'vitest'
import { i18n } from '../i18n'
import ChipCoverage from './ChipCoverage.vue'
import { chipSummary, type ChipResult, type ChipCoverageRow, type Preview } from './chipReport'

const original = i18n.global.locale.value
afterEach(() => { i18n.global.locale.value = original })
const left: Preview = {
  format: 'wegene', assembly: 'GRCh37', assembly_in_header: true, source: 'labeled',
  records: 22, eligible: 20, missing: 0, unsupported: 0, imputed: 2, duplicates: 0, unconfirmed: 0,
  token: 'private-token',
}
const counts = { comparable: 10, ibs0: 1, ibs1: 4, ibs2: 5 }
const chr1 = { chrom: 1, targets: 14, eligible: 11, comparable: 10, uncovered: 1 }
const chr7 = { chrom: 7, targets: 6, eligible: 0, comparable: 0, uncovered: 3 }
const result: ChipResult = {
  assembly: 'GRCh37', left, right: null, alignment: { format: 'bam', uncovered: 4 },
  wgs: { records: 20, eligible: 11, missing: 5, low_quality: 2, unsupported: 1, filtered: 1, unpaired: 1 },
  ...counts, incompatible: 1, represented: 1, coverage: [chr7, chr1], per_chromosome: [{ chrom: 1, ...counts }],
}
const show = (r: ChipResult) => mount(ChipCoverage, { props: { result: r }, global: { plugins: [i18n] } })
const summarize = (coverage?: ChipCoverageRow[] | null) =>
  chipSummary({ ...result, coverage }, left, undefined, true, new Date(0), 'bam')

it('uses the direct chip denominator and distinguishes no record from other missing calls', async () => {
  i18n.global.locale.value = 'en'
  const view = show(result)
  expect(view.get('figcaption strong').text()).toBe('50%')
  expect(view.findAll('dd').map((v) => v.text())).toEqual(['20', '11', '10'])
  expect(view.findAll('.legend b').map((v) => v.text())).toEqual(['10', '1', '3', '1', '1', '4'])
  expect(view.text()).toContain('average sequencing depth')
  expect(view.html()).not.toContain(left.token)
  expect(view.get('summary').text()).toContain('Targets by chromosome')
  const rows = view.findAll('.chromosomes li')
  expect(rows[0].text()).toContain('Chr 1')
  expect(rows[0].text()).toContain('71.4%')
  expect(rows[1].text()).toContain('0 / 6 comparable')
  expect(rows[1].text()).toContain('No record 3')
  expect(result.coverage).toEqual([chr7, chr1])
  i18n.global.locale.value = 'zh-CN'
  await nextTick()
  expect(view.text()).toContain('亲子概率')
  expect(view.get('summary').text()).toContain('各染色体')
  await view.setProps({ result: { ...result, resumed: 1 } })
  expect(view.text()).toContain('恢复 1 条染色体')
  view.unmount()
})

it('supports older, VCF and chip reports without inventing per-chromosome coverage', async () => {
  const vcf = { ...result, coverage: undefined, alignment: null }
  const view = show({ ...result, coverage: null })
  expect(view.find('details').exists()).toBe(false)
  await view.setProps({ result: vcf })
  expect(view.findAll('dd')).toHaveLength(2)
  expect(view.get('strong').text()).toBe('50%')
  await view.setProps({ result: { ...vcf, right: left, wgs: null } })
  expect(view.find('details').exists()).toBe(false)
  expect(view.get('strong').text()).toBe('50%')
  await view.setProps({ result: { ...vcf, comparable: 0 } })
  expect(view.get('strong').text()).toBe('0%')
  await view.setProps({ result: { ...vcf, comparable: 0, left: { ...left, eligible: 0 } } })
  expect(view.get('strong').text()).toBe('—')
  expect(view.html()).not.toMatch(/NaN|Infinity/)
  view.unmount()
})

it('rejects contradictory totals, invalid ranges, duplicate or unrelated chromosomes before display', () => {
  expect(() => summarize(result.coverage)).not.toThrow()
  expect(() => summarize()).not.toThrow()
  expect(() => summarize(null)).not.toThrow()
  for (const rows of [
    [], [chr1], [chr1, chr7, chr7], [chr1, { ...chr7, chrom: 23 }],
    [chr1, { ...chr7, targets: 5 }], [chr1, { ...chr7, eligible: 1 }],
    [chr1, { ...chr7, uncovered: 2 }], [chr1, { ...chr7, uncovered: -3 }],
    [{ ...chr1, uncovered: 4 }, { ...chr7, uncovered: 0 }],
    [{ ...chr1, chrom: 2 }, chr7], [{ ...chr1, comparable: 9 }, chr7],
    [{ ...chr1, eligible: 10.5 }, { ...chr7, eligible: 0.5 }],
  ]) expect(() => summarize(rows)).toThrow()
  expect(() => chipSummary({ ...result, alignment: null }, left, undefined, true, new Date(0))).toThrow()
})

it('counts only restored chromosome summaries represented in the report', () => {
  const summary = (resumed: number, coverage: ChipResult['coverage']) =>
    chipSummary({ ...result, resumed, coverage }, left, undefined, false, new Date(0), 'bam')
  expect(() => summary(2, result.coverage)).not.toThrow()
  expect(() => summary(0, result.coverage)).not.toThrow()
  expect(() => summary(1, undefined)).toThrow()
  for (const n of [-1, 1.5, 3, NaN]) expect(() => summary(n, result.coverage)).toThrow()
})
