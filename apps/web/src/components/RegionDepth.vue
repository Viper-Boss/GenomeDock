<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { computed, nextTick, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { ChevronLeft, ChevronRight, Telescope } from 'lucide-vue-next'
import { percentage, type DepthWindow, type RegionScan } from './qcCharts'

const props = defineProps<{ scan: RegionScan; threshold: number; sequence: string }>()
const emit = defineEmits<{ open: [range: [number, number]] }>()
const { locale } = useI18n()
const l = (zh: string, en: string) => locale.value === 'en' ? en : zh
const num = (n: number) => n.toLocaleString(locale.value, { maximumFractionDigits: 2 })
const depth = (n: number) => (n > 0 && n < 0.01 ? '<' + num(0.01) : num(n)) + '×'
const missing = (t: DepthWindow) => percentage(t.uncovered, t.end - t.start + 1, locale.value)
const interval = (t: DepthWindow) => num(t.start) + '–' + num(t.end)
const label = (t: DepthWindow) => interval(t) + ' · ' + depth(t.depth) + ' · ' +
  l('未覆盖 ', 'Uncovered ') + num(t.uncovered) + ' bp (' + missing(t) + ')'
const showMissing = ref(false)
const selected = ref(0)
const chart = ref<HTMLElement>()
const windows = computed(() => props.scan.windows)
const active = computed(() => windows.value[selected.value])
const valid = computed(() => Number.isFinite(props.threshold) && props.threshold >= 0 && props.threshold <= 10000)
const low = (t: DepthWindow) => valid.value && t.depth < props.threshold
const below = computed(() => windows.value.filter(low).length)
const height = (t: DepthWindow) => showMissing.value
  ? t.uncovered / (t.end - t.start + 1) * 100
  : props.scan.peak ? t.depth / props.scan.peak * 100 : 0
watch(() => props.scan, () => { selected.value = 0 }, { flush: 'sync' })
function move(n: number) {
  selected.value = Math.max(0, Math.min(n, windows.value.length - 1))
  nextTick(() => chart.value?.querySelector<HTMLButtonElement>('[aria-pressed="true"]')?.focus())
}
function nextLow() {
  for (let i = 1; i <= windows.value.length; i++) {
    const n = (selected.value + i) % windows.value.length
    if (low(windows.value[n])) return move(n)
  }
}
</script>

<template>
  <section class="track" data-test="qc-region">
    <div class="row wrap small">
      <b>{{ l('本段', 'Scan') }} · {{ num(scan.bases) }} bp</b>
      <span>{{ l('平均深度', 'Mean depth') }} {{ depth(scan.mean) }}</span>
      <span>{{ l('未覆盖', 'Uncovered') }} {{ num(scan.uncovered) }} bp · {{ percentage(scan.uncovered, scan.bases, locale) }}</span>
    </div>
    <div class="row wrap">
      <button class="btn sm" type="button" :aria-pressed="!showMissing" @click="showMissing = false">
        {{ l('平均深度', 'Mean depth') }}
      </button>
      <button class="btn sm" type="button" :aria-pressed="showMissing" @click="showMissing = true">
        {{ l('未覆盖比例', 'Uncovered share') }}
      </button>
      <span class="spacer" />
      <button v-if="valid" class="btn sm" type="button" data-test="qc-next-low" :disabled="!below" @click="nextLow">
        {{ l('下一个低于 ', 'Next below ') + num(threshold) }}× · {{ below }}/{{ windows.length }}
      </button>
    </div>
    <div class="muted small">{{ showMissing ? '0–100%' : '0–' + depth(scan.peak) }} · {{
      l('每柱一个窗口，按位置排列。按 ← → 切换。', 'One column per window in position order. Use ← → to select.')
    }}</div>
    <div ref="chart" class="columns" role="group" :aria-label="l('扫描窗口', 'Scanned windows')">
      <button v-for="(t, i) in windows" :key="t.start" type="button" :aria-pressed="selected === i"
        :aria-label="label(t) + (low(t) ? l(' · 低于所选深度', ' · Below selected depth') : '')"
        :title="label(t)" :tabindex="selected === i ? 0 : -1"
        :class="{ low: low(t) }" @click="selected = i"
        @keydown.left.prevent="move(i - 1)" @keydown.right.prevent="move(i + 1)"
        @keydown.home.prevent="move(0)" @keydown.end.prevent="move(windows.length - 1)">
        <i :style="{ height: height(t) + '%' }" />
      </button>
    </div>
    <div class="axis small muted" aria-hidden="true">
      <span>{{ num(windows[0].start) }}</span><span>{{ num(windows[windows.length - 1].end) }} bp</span>
    </div>
    <div class="readout">
      <div class="small" role="status">
        <b>{{ sequence }} · {{ selected + 1 }}/{{ windows.length }}</b>
        <span v-if="low(active)" class="tag">{{ l('低于所选深度', 'Below selected depth') }}</span>
        <div>{{ label(active) }}</div>
      </div>
      <div class="row wrap">
        <button class="btn icon-only" type="button" :disabled="!selected" @click="selected--"
          :aria-label="l('上一个窗口', 'Previous window')"><ChevronLeft :size="16" /></button>
        <button class="btn icon-only" type="button" :disabled="selected + 1 >= windows.length" @click="selected++"
          :aria-label="l('下一个窗口', 'Next window')"><ChevronRight :size="16" /></button>
        <button class="btn sm primary" type="button" data-test="qc-open-window" @click="emit('open', [active.start, active.end])">
          <Telescope :size="15" />{{ l('浏览所选区间', 'Browse selected window') }}
        </button>
      </div>
    </div>
    <small class="muted">{{ l(
      '未覆盖碱基可能分散在窗口内。柱宽相同，末窗可较短。本段均值按实际长度加权。',
      'Uncovered bases can be scattered. Columns have equal width even for a shorter final window. The scan mean is length-weighted.',
    ) }}</small>
  </section>
</template>

<style scoped>
.track { min-width: 0; display: grid; grid-template-columns: minmax(0, 1fr); gap: 9px; font-variant-numeric: tabular-nums; }
.btn[aria-pressed=true] { border-color: var(--primary); color: var(--primary); background: var(--primary-soft); }
.columns {
  display: flex; align-items: stretch; height: 112px; border-bottom: 1px solid var(--border-strong);
  background: repeating-linear-gradient(to top, transparent 0, transparent 27px, var(--border) 27px, var(--border) 28px);
}
.columns button {
  display: flex; align-items: flex-end; justify-content: center; flex: 1 1 0; min-width: 0;
  position: relative; border: none; background: transparent; padding: 0; cursor: pointer;
}
.columns button:hover, .columns button[aria-pressed=true] { background: var(--primary-soft); }
.columns button[aria-pressed=true] { box-shadow: inset 0 0 0 1px var(--primary); }
.columns button[aria-pressed=true]::before {
  content: ''; position: absolute; top: -7px; border: 5px solid transparent;
  border-bottom: 0; border-top-color: var(--text);
}
.columns button:focus-visible { z-index: 1; }
.columns i { width: 76%; max-width: 56px; border-radius: 4px 4px 0 0; background: var(--primary); }
.columns .low i { background: var(--warning); }
.columns .low::after { content: ''; width: 75%; height: 3px; position: absolute; bottom: -4px; background: var(--warning); }
.axis, .readout { display: flex; justify-content: space-between; gap: 8px; align-items: center; flex-wrap: wrap; }
.readout { border-radius: 10px; padding: 10px; background: var(--card); border: 1px solid var(--border); }
.readout .icon-only { min-width: 40px; min-height: 40px; }
.readout .tag { margin-inline-start: 6px; color: var(--warning); background: var(--warning-soft); }
</style>
