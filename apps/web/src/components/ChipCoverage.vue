<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'
import { ChartNoAxesColumn } from 'lucide-vue-next'
import type { ChipResult } from './chipReport'

const props = defineProps<{ result: ChipResult }>()
const { locale } = useI18n()
const l = (zh: string, en: string) => locale.value === 'en' ? en : zh
const fmt = (n: number) => n.toLocaleString(l('zh-CN', 'en-US'))
function rate(n: number, total: number) {
  if (!total) return '—'
  const p = n * 100 / total
  if (n > 0 && p < 0.1) return '<0.1%'
  if (n < total && p > 99.9) return '>99.9%'
  return p.toFixed(1).replace(/\.0$/, '') + '%'
}
const width = (n: number, total: number) => ({ width: (total ? n * 100 / total : 0) + '%' })
const targets = computed(() => props.result.left.eligible)
const coverage = computed(() => [...(props.result.coverage ?? [])].sort((a, b) => a.chrom - b.chrom))
const stages = computed(() => {
  const { alignment, wgs, comparable } = props.result
  const items = [{ label: l('芯片 A 实测候选', 'Direct chip A targets'), n: targets.value }]
  if (alignment && wgs) items.push({ label: l('读段有效分型', 'Usable calls from reads'), n: wgs.eligible })
  items.push({ label: l('双方可比', 'Comparable in both'), n: comparable })
  return items
})
const segments = computed(() => {
  const { alignment, wgs, comparable } = props.result
  const items = [{ kind: 'shared', label: l('可比', 'Comparable'), n: comparable }]
  if (alignment && wgs) {
    items.push(
      { kind: 'unpaired', label: l('有效但未配对', 'Usable, unpaired'), n: wgs.unpaired },
      { kind: 'quality', label: l('质量或过滤未通过', 'Quality or filter issues'), n: wgs.low_quality + wgs.filtered },
      { kind: 'unsupported', label: l('不支持', 'Unsupported'), n: wgs.unsupported },
      { kind: 'missing', label: l('有记录但缺失分型', 'Record without a call'), n: wgs.missing - alignment.uncovered },
      { kind: 'absent', label: l('未返回记录', 'No record returned'), n: alignment.uncovered },
    )
  } else {
    items.push({ kind: 'absent', label: l('其余候选位点', 'Other targets'), n: targets.value - comparable })
  }
  return items
})
</script>

<template>
  <figure class="coverage">
    <figcaption>
      <span><ChartNoAxesColumn :size="18" aria-hidden="true"/>{{ l('候选位点可比率', 'Comparable share of targets') }}</span>
      <strong>{{ rate(result.comparable, targets) }}</strong>
    </figcaption>
    <dl class="flow">
      <div v-for="stage in stages" :key="stage.label">
        <dt>{{ stage.label }}</dt><dd>{{ fmt(stage.n) }}</dd>
      </div>
    </dl>
    <div class="strip" aria-hidden="true">
      <i v-for="s in segments" :key="s.kind" :class="s.kind" :style="width(s.n, targets)" />
    </div>
    <ul class="legend">
      <li v-for="s in segments" :key="s.kind"><i :class="s.kind" aria-hidden="true" />{{ s.label }} <b>{{ fmt(s.n) }}</b></li>
    </ul>
    <p>{{ l('可比率为双方可比位点数除以芯片 A 实测候选位点数，不能用来推断平均测序深度或亲子概率。',
      'This is the percentage of direct chip A targets that can be compared. It cannot indicate average sequencing depth or the probability of parentage.') }}</p>
    <p v-if="result.resumed" class="restored">{{ l(
      `已从本地检查点恢复 ${result.resumed} 条染色体的统计，共 ${coverage.length} 条。`,
      `Restored chromosome summaries from a local checkpoint (${result.resumed} of ${coverage.length}).`,
    ) }}</p>
    <details v-if="coverage.length">
      <summary>{{ l('各染色体的候选位点', 'Targets by chromosome') }} · {{ coverage.length }}</summary>
      <ul class="chromosomes">
        <li v-for="c in coverage" :key="c.chrom">
          <div class="heading">
            <b>{{ l('染色体 ', 'Chr ') }}{{ c.chrom }}</b>
            <span>{{ fmt(c.comparable) }} / {{ fmt(c.targets) }} {{ l('可比', 'comparable') }}</span>
            <b>{{ rate(c.comparable, c.targets) }}</b>
          </div>
          <div class="strip" aria-hidden="true">
            <i class="shared" :style="width(c.comparable, c.targets)"/>
            <i class="unpaired" :style="width(c.eligible - c.comparable, c.targets)"/>
            <i class="other" :style="width(c.targets - c.eligible - c.uncovered, c.targets)"/>
            <i class="absent" :style="width(c.uncovered, c.targets)"/>
          </div>
          <div class="breakdown">
            <span>{{ l('有效分型', 'Usable calls') }} {{ fmt(c.eligible) }}</span>
            <span>{{ l('记录未通过', 'Unusable records') }} {{ fmt(c.targets - c.eligible - c.uncovered) }}</span>
            <span>{{ l('未返回记录', 'No record') }} {{ fmt(c.uncovered) }}</span>
          </div>
        </li>
      </ul>
    </details>
  </figure>
</template>

<style scoped>
.coverage { container-type: inline-size; margin: 0; min-width: 0; padding: 14px 16px; border: 1px solid var(--border); border-radius: var(--radius); background: var(--card-2); font-variant-numeric: tabular-nums; overflow-wrap: anywhere; }
figcaption, figcaption span, .heading, .breakdown, .legend, .legend li { display: flex; align-items: center; gap: 6px; }
figcaption, .heading { justify-content: space-between; flex-wrap: wrap; }
figcaption { font-weight: 650; font-size: 15px; }
figcaption svg, strong, .heading b:last-child { color: var(--primary); }
strong { font-size: 23px; font-weight: 650; }
.flow { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(100%, 120px), 1fr)); gap: 10px; margin: 10px 0; }
.flow div { border-inline-start: 2px solid var(--border-strong); padding-inline-start: 10px; }
.flow div:last-child { border-color: var(--primary); }
dt, p, .legend, .breakdown { color: var(--text-2); font-size: 12.5px; }
dd { font-size: 17px; margin: 0; font-weight: 600; }
.strip { display: flex; height: 12px; border-radius: 8px; overflow: hidden; background: var(--border); }
.shared { background: var(--primary); }
.unpaired { background: var(--violet); }
.quality { background: var(--warning); }
.unsupported { background: var(--series-2); }
.missing, .other { background: var(--text-3); }
.absent { background: repeating-linear-gradient(120deg, var(--border-strong) 0 3px, var(--border) 3px 6px); }
ul { margin: 0; padding: 0; list-style: none; }
.legend { flex-wrap: wrap; gap: 5px 16px; margin-top: 10px; }
.legend i { width: 10px; height: 10px; flex: none; border-radius: 3px; }
.legend b { color: var(--text); font-weight: 600; }
p { margin: 8px 0 0; }
.restored { color: var(--success); }
details { margin-top: 12px; border-top: 1px solid var(--border); }
summary { cursor: pointer; color: var(--primary); font-weight: 600; padding-top: 10px; }
.chromosomes { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(100%, 320px), 1fr)); gap: 14px 24px; margin-top: 14px; }
.heading { font-size: 13px; }
.heading span { color: var(--text-2); margin-inline-start: auto; }
.chromosomes .strip { height: 7px; margin: 5px 0; }
.breakdown { flex-wrap: wrap; gap: 2px 12px; }
@container (max-width: 420px) {
  .flow { grid-template-columns: 1fr; gap: 5px; }
  .flow div { display: flex; align-items: center; justify-content: space-between; gap: 8px; }
  dd { font-size: 15px; }
}
@media (forced-colors: active) { .shared { background: Highlight; forced-color-adjust: none; } .strip { outline: 1px solid CanvasText; } }
</style>
