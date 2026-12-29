<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { computed, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { bins } from './qcExport'
import { cutoffs, observedCounts, percentage } from './qcCharts'

const props = defineProps<{ histogram: number[] | null; sameReads: boolean }>()
const { locale } = useI18n()
const l = (zh: string, en: string) => locale.value === 'en' ? en : zh
const num = (n: number) => n.toLocaleString(locale.value)
const chart = computed(() => observedCounts(props.histogram))
const selected = ref(2)
const above = computed(() => chart.value?.counts.slice(selected.value).reduce((sum, n) => sum + n, 0))
</script>

<template>
  <section class="observed" data-test="qc-observed">
    <h3>{{ l('已观测位点的深度分布', 'Depth at observed positions') }}</h3>
    <template v-if="chart && above != null">
      <div v-if="chart.total" class="summary" role="status">
        <div class="row wrap">
          <span>≥{{ cutoffs[selected] }}×</span>
          <b>{{ percentage(above, chart.total, locale) }}</b>
          <span class="spacer" />
          <small>{{ num(above) }} / {{ num(chart.total) }} bp</small>
        </div>
        <div class="scale" aria-hidden="true"><i :style="{ width: (above / chart.total * 100) + '%' }" /></div>
      </div>
      <p class="muted small" v-else>{{ l('报告中的观测数为零，无法计算占比。', 'No observed positions to calculate a share.') }}</p>
      <div role="group" :aria-label="l('选择深度下限', 'Select minimum depth')">
        <button v-for="(count, i) in chart.counts" :key="i" type="button"
          :aria-pressed="selected === i" :disabled="!chart.total"
          :aria-label="bins[i] + '× · ' + num(count) + ' bp · ' + l('查看至少 ', 'Show at least ') + cutoffs[i] + '×'"
          :class="{ included: i >= selected }" @click="selected = i">
          <span>{{ bins[i] }}×</span>
          <span class="scale"><i :style="{ width: (chart.peak ? count / chart.peak * 100 : 0) + '%' }" /></span>
          <b>{{ num(count) }}</b>
        </button>
      </div>
    </template>
    <p v-else class="muted small">{{ l('没有可用的深度分布。', 'No depth distribution available.') }}</p>
    <p class="muted small">{{ l(
      '点一行，查看达到该档下限的观测位置占比。每条表示该档的碱基数。samtools stats 不计未覆盖的位置。',
      'Select a row to see the share at or above its lower bound. Each bar counts bases in one bin. Uncovered positions are excluded by samtools stats.',
    ) }}</p>
    <p v-if="chart" :class="['small', sameReads ? 'muted' : 'notice warn']" data-test="depth-scope">{{ sameReads ? l(
      '与平均深度使用相同的读段，不含重复、质控失败和次要比对。',
      'Uses the same reads as the mean depth. Duplicates, QC failures and secondary alignments are excluded.',
    ) : l(
      '这份结果来自旧版，分布可能计入了已标记的重复读段，比平均深度偏高。重新运行质控即可统一。',
      'An older result. This distribution may include marked duplicate reads and read higher than the mean depth. Run QC again to align them.',
    ) }}</p>
  </section>
</template>

<style scoped>
.observed { min-width: 0; overflow-wrap: anywhere; font-variant-numeric: tabular-nums; }
h3 { font-size: 14px; margin: 8px 0; }
.summary { display: grid; gap: 7px; background: var(--primary-soft); padding: 10px; border-radius: 10px; margin-bottom: 6px; }
.summary b { font-size: 20px; color: var(--primary); }
.scale { display: block; height: 8px; border-radius: 8px; background: var(--border); overflow: hidden; }
.scale i { display: block; height: 100%; border-radius: inherit; background: var(--primary); }
button {
  display: grid; align-items: center; grid-template-columns: 52px minmax(8px, 1fr) minmax(0, auto);
  width: 100%; gap: 7px; min-height: 33px; font-size: 13px; padding: 4px 6px;
  border: 1px solid transparent; border-radius: 8px; text-align: start; color: inherit; background: transparent;
}
button:not(:disabled) { cursor: pointer; }
button:hover:not(:disabled), button[aria-pressed=true]:not(:disabled) { border-color: var(--primary); background: var(--primary-soft); }
button:not(.included) i { background: var(--text-2); }
</style>
