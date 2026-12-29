// SPDX-License-Identifier: AGPL-3.0-only
// Candidates passed other checks. Only compatibility mode can admit them.
export type Calls = { reference: number; unfiltered: number; unfiltered_candidates: number }
export type FilterCounts = {
  mode: 'strict' | 'compatibility'
  pair_candidates: number
  pair_used: number
  trio_candidates: number
  trio_used: number
}
type Input = { eligible: number; filtered: number }
const valid = (n: number) => Number.isSafeInteger(n) && n >= 0
export class FilterMismatch extends Error {}

// Never report strict results from an older backend that admitted "." by
// default. Pair and trio denominators differ, even in the same report.
export function filterSummary(
  filter: FilterCounts | undefined, inputs: Input[], calls: Calls[] | undefined,
  comparable: number, trio: number, allow: boolean, model: boolean, en: boolean,
) {
  if (!filter || filter.mode !== (allow ? 'compatibility' : 'strict') || (allow && model) ||
      !Array.isArray(calls) || calls.length !== inputs.length ||
      !calls.every((c, i) => {
        const { eligible, filtered } = inputs[i]
        return valid(c?.reference) && c.reference <= eligible &&
          valid(c.unfiltered_candidates) && c.unfiltered_candidates <= (allow ? eligible : filtered) &&
          c.unfiltered === (allow ? c.unfiltered_candidates : 0)
      })) throw new FilterMismatch()
  const { pair_candidates: pc, pair_used: pu, trio_candidates: tc, trio_used: tu } = filter
  const pairAvailable = calls.slice(0, 2).reduce((sum, c) => sum + c.unfiltered_candidates, 0)
  if (![pc, pu, tc, tu, comparable, trio].every(valid) || pu > comparable || tu > trio ||
      pu !== (allow ? pc : 0) || tu !== (allow ? tc : 0) || pc > pairAvailable ||
      (inputs.length === 3 ? tc > pc + calls[2].unfiltered_candidates : tc > 0) ||
      inputs.some((s, i) => s.eligible + (allow ? 0 : calls[i].unfiltered_candidates) <
        Math.max(i === 2 ? 0 : comparable + pc - pu, trio + tc - tu))) throw new FilterMismatch()
  const l = (zh: string, english: string) => en ? english : zh
  const fmt = (n: number) => n.toLocaleString('en-US')
  const names = inputs.length === 1 ? ['B'] : ['A', 'B', 'C']
  const line = (label: string, candidates: number, used: number, total: number) => {
    const ratio = total ? 100 * used / total : 0
    const share = !total ? '—' : (ratio > 0 && ratio < 0.1 ? '<0.1'
      : ratio > 99.9 && ratio < 100 ? '>99.9' : String(Number(ratio.toFixed(1)))) + '%'
    return label + l(' · 未过滤候选位点 ', ' · Unfiltered candidate sites ') + fmt(candidates) +
      l(' · 实际使用 ', ' · Used ') + fmt(used) + ' / ' + fmt(total) + ' (' + share + ')'
  }
  const candidates = calls.some(c => c.unfiltered_candidates > 0)
  return {
    title: allow ? l('兼容模式 · PASS 和 FILTER=.', 'Compatibility · PASS and FILTER=.')
      : l('严格模式 · 仅 FILTER=PASS', 'Strict · FILTER=PASS only'),
    lines: [
      l('未过滤且符合其他条件的记录', 'Otherwise eligible FILTER=. records') + ' · ' +
        calls.map((c, i) => names[i] + ' ' + fmt(c.unfiltered_candidates)).join(' · '),
      line('A + B', pc, pu, comparable),
      ...(inputs.length === 3 ? [line('A + B + C', tc, tu, trio)] : []),
    ],
    hint: allow ? l('未过滤位点未获 PASS，结果需谨慎解读。', 'Unfiltered sites lack PASS. Interpret with caution.')
      : candidates && model ? l('模型已排除 FILTER=. 记录。仅在关闭模型后可选择兼容模式。', 'Models exclude FILTER=. records. Turn off the model to use compatibility mode.')
      : candidates ? l('已排除 FILTER=. 记录。核实来源后，可勾选兼容模式重新比较。',
        'FILTER=. records excluded. Review their source before rerunning in compatibility mode.')
      : model ? l('亲权指数模型仅使用 PASS。', 'Index models require PASS.') : '',
  }
}

// A file that lists only variants has no 0/0 calls, apart from a few strays.
// Opposite homozygotes (0/0 against 1/1) are then missing, so a zero IBS0
// count says nothing about the samples.
export function variantOnly(calls: Calls | null | undefined, eligible: number) {
  return !!calls && eligible > 0 && calls.reference * 100 < eligible
}
