<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { ArrowUpDown, ChartNoAxesCombined, Download } from 'lucide-vue-next'
import { compare, comparisonCSV, type Metric, type QC } from './qcCompare'

const props = defineProps<{
  current: QC
  baseline: QC
  selected: string
  currentLabel: string
  baselineLabel: string
}>()
const emit = defineEmits<{ pick: [id: string] }>()
const { locale } = useI18n()
const l = (zh: string, en: string) => (locale.value === 'en' ? en : zh)
const metric = ref<Metric>('depth'),
  rank = ref(true),
  consent = ref(false)
const result = computed(() => compare(props.current.rows, props.baseline.rows, metric.value))
const rows = computed(() => {
  const data = result.value?.pairs ?? []
  const score = (v: number | null) => (v === null ? -1 : Math.abs(v))
  return rank.value ? [...data].sort((a, b) => score(b.delta) - score(a.delta)) : data
})
const unit = computed(() => (metric.value === 'depth' ? '×' : '%'))
const diffUnit = computed(() => (metric.value === 'depth' ? '×' : l(' 个百分点', ' pp')))
function fmt(n: number | null, signed = false) {
  if (n === null) return '—'
  if (n !== 0 && Math.abs(n) < 0.001) return (n < 0 ? '−' : signed ? '+' : '') + '<0.001'
  return n.toLocaleString(locale.value, {
    maximumFractionDigits: 3,
    signDisplay: signed ? 'exceptZero' : 'auto',
  })
}
watch([metric, rank, () => props.current, () => props.baseline], () => {
  consent.value = false
})
function save() {
  if (!consent.value || !result.value) return
  consent.value = false
  const csv = comparisonCSV(rows.value, metric.value)
  const link = document.createElement('a')
  const url = URL.createObjectURL(new Blob([csv], { type: 'text/csv;charset=utf-8' }))
  link.href = url
  link.download = 'GenomeDock-QC-' + metric.value + '.csv'
  link.click()
  setTimeout(() => URL.revokeObjectURL(url), 30000)
}
</script>
<template>
  <section id="qc-comparison" class="card stack comparison">
    <header class="row wrap">
      <h3><ChartNoAxesCombined :size="19" />{{ l('两次质控对比', 'Compare QC reports') }}</h3>
      <div class="row wrap">
        <button
          v-for="m in ['depth', 'breadth'] as const"
          :key="m"
          :id="'compare-' + m"
          class="btn sm"
          :aria-pressed="metric === m"
          :class="{ primary: metric === m }"
          @click="metric = m"
        >
          {{ m === 'depth' ? l('平均深度', 'Depth') : l('覆盖比例', 'Breadth') }}
        </button>
        <button id="compare-order" :aria-pressed="rank" class="btn sm" @click="rank = !rank">
          <ArrowUpDown :size="14" />{{
            rank ? l('按差异大小', 'Largest change') : l('按染色体', 'Chromosome order')
          }}
        </button>
      </div>
    </header>
    <p class="small muted">
      {{
        l(
          '差值为当前报告减去对照。仅按双方可比较序列的长度加权，缺失值不参与计算。参考一致无法证明样本相同。',
          'Change is current minus baseline. Averages are length-weighted across pairs with both values. A matching reference does not establish sample identity.',
        )
      }}
    </p>
    <p v-if="!current.tool || !baseline.tool || current.tool !== baseline.tool" class="notice small">
      {{
        l(
          '工具版本不同或未知，差异可能受处理方法影响。',
          'Tool versions differ or are unknown. Processing may affect the result.',
        )
      }}
    </p>
    <template v-if="result">
      <div class="summary" aria-live="polite">
        <div>
          {{ l('当前', 'Current') }} <b>{{ fmt(result.a) }}{{ unit }}</b
          ><small>{{ currentLabel }}</small>
        </div>
        <div>
          {{ l('对照', 'Baseline') }} <b>{{ fmt(result.b) }}{{ unit }}</b
          ><small>{{ baselineLabel }}</small>
        </div>
        <div>
          {{ l('加权差值', 'Weighted change') }} <b>{{ fmt(result.delta, true) }}{{ diffUnit }}</b>
        </div>
        <div>
          {{ l('可比序列', 'Comparable') }} <b>{{ result.count }} / {{ rows.length }}</b>
        </div>
      </div>
      <div class="scroller" tabindex="0" role="region" :aria-label="l('逐染色体差异', 'Chromosome changes')">
        <table>
          <thead>
            <tr>
              <th>{{ l('染色体', 'Sequence') }}</th>
              <th>{{ l('当前', 'Current') }} {{ unit }}</th>
              <th>{{ l('对照', 'Baseline') }} {{ unit }}</th>
              <th>{{ l('差值', 'Change') }} {{ diffUnit }}</th>
              <th class="graph">−　/　+</th>
            </tr>
          </thead>
          <tbody>
            <tr v-for="r in rows" :key="r.id" :class="{ active: r.id === selected }">
              <td>
                <button
                  class="btn sm"
                  :disabled="!current.rows.some((c) => c.id === r.id)"
                  @click="emit('pick', r.id)"
                >
                  {{ r.id }}
                </button>
              </td>
              <td>{{ fmt(r.a) }}</td>
              <td>{{ fmt(r.b) }}</td>
              <td>{{ fmt(r.delta, true) }}</td>
              <td class="graph">
                <div v-if="r.delta !== null" class="axis" aria-hidden="true">
                  <i
                    :class="{ neg: r.delta < 0 }"
                    :style="{ width: (Math.abs(r.delta) * 50) / (result.max || 1) + '%' }"
                  />
                </div>
              </td>
            </tr>
          </tbody>
        </table>
      </div>
      <footer class="row wrap">
        <label class="small"
          ><input id="compare-allow" type="checkbox" v-model="consent" />
          {{
            l(
              'CSV 含两份报告的逐条统计，仅保存在可信设备。',
              'The CSV contains both sets of measurements. Save only on a trusted device.',
            )
          }}</label
        >
        <button id="compare-csv" class="btn sm" :disabled="!consent" @click="save">
          <Download :size="15" />{{ l('导出当前指标', 'Export metric') }} · CSV
        </button>
      </footer>
    </template>
    <div v-else role="status" class="notice">
      {{
        l(
          '无法对比该指标。请检查序列名称、长度和测量值。',
          'No comparison available. Check sequence names, lengths and measurements.',
        )
      }}
    </div>
  </section>
</template>
<style scoped>
.comparison {
  container-type: inline-size;
  min-width: 0;
  scroll-margin-top: 80px;
}
header,
footer {
  justify-content: space-between;
}
h3 {
  display: flex;
  align-items: center;
  gap: 8px;
}
h3 svg {
  color: var(--primary);
}
p {
  margin: 0;
}
.summary {
  display: grid;
  grid-template-columns: repeat(4, 1fr);
  gap: 8px;
}
.summary div {
  border-radius: 12px;
  background: var(--card-2);
  padding: 14px;
  color: var(--text-2);
  font-size: 13px;
  overflow-wrap: anywhere;
}
.summary small {
  display: block;
  font-size: 12px;
  margin-top: 4px;
}
.summary b {
  display: block;
  margin-top: 5px;
  font-size: 19px;
  color: var(--text);
}
.summary div:nth-child(3) {
  background: var(--primary-soft);
}
.summary div:nth-child(3) b {
  color: var(--primary);
}
.scroller {
  max-height: 340px;
  overflow: auto;
}
table {
  width: 100%;
  font-variant-numeric: tabular-nums;
  border-collapse: collapse;
}
th,
td {
  text-align: right;
  padding: 7px;
  white-space: nowrap;
  border-bottom: 1px solid var(--border);
}
th {
  position: sticky;
  top: 0;
  z-index: 1;
  background: var(--card);
  font-size: 12px;
  color: var(--text-2);
}
td:first-child,
th:first-child {
  text-align: left;
}
.graph {
  text-align: center;
  width: 35%;
}
.axis {
  position: relative;
  height: 16px;
  background: linear-gradient(
    90deg,
    transparent calc(50% - 1px),
    var(--border) 50%,
    var(--border) calc(50% + 1px),
    transparent calc(50% + 1px)
  );
}
.axis i {
  position: absolute;
  left: 50%;
  top: 3px;
  height: 10px;
  background: #16857f;
  border-radius: 0 5px 5px 0;
}
.axis i.neg {
  left: auto;
  right: 50%;
  background: #cb7336;
  border-radius: 5px 0 0 5px;
}
.active {
  background: var(--primary-soft);
}
@container (max-width:600px) {
  .summary {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }
  .graph {
    display: none;
  }
  th,
  td {
    padding: 6px 3px;
    font-size: 12px;
  }
  .summary div {
    padding: 10px;
  }
  .summary b {
    font-size: 16px;
  }
}
</style>
