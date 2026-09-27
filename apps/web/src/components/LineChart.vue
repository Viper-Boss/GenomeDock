<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<!-- Lightweight responsive SVG line/area chart with crosshair tooltip.
     One y-axis only; thin 2px lines; recessive grid; legend for >= 2 series. -->
<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref } from 'vue'

export interface Series {
  name: string
  color: string // CSS color / var()
  values: (number | null)[]
}

const props = withDefaults(
  defineProps<{
    series: Series[]
    labels: string[]
    height?: number
    yMax?: number
    yFormat?: (v: number) => string
    area?: boolean
    legend?: boolean
    emptyText?: string
  }>(),
  { height: 160, area: true, legend: true, yFormat: (v: number) => String(Math.round(v)), emptyText: '—' },
)

const el = ref<HTMLDivElement>()
const width = ref(400)
const hover = ref<number | null>(null)
let ro: ResizeObserver | null = null

onMounted(() => {
  if (!el.value) return
  width.value = el.value.clientWidth || 400
  ro = new ResizeObserver((e) => (width.value = Math.max(120, e[0].contentRect.width)))
  ro.observe(el.value)
})
onBeforeUnmount(() => ro?.disconnect())

const pad = { l: 56, r: 10, t: 10, b: 22 }
const n = computed(() => props.labels.length)
const hasData = computed(() => n.value > 1 && props.series.some((s) => s.values.some((v) => v !== null)))

const maxY = computed(() => {
  if (props.yMax !== undefined) return props.yMax
  let m = 0
  for (const s of props.series) for (const v of s.values) if (v !== null && v > m) m = v
  if (m <= 0) return 1
  // round up to a "nice" number
  const p = Math.pow(10, Math.floor(Math.log10(m)))
  for (const k of [1, 2, 2.5, 5, 10]) if (m <= k * p) return k * p
  return m
})

const plotW = computed(() => width.value - pad.l - pad.r)
const plotH = computed(() => props.height - pad.t - pad.b)
const x = (i: number) => pad.l + (n.value <= 1 ? 0 : (i / (n.value - 1)) * plotW.value)
const y = (v: number) => pad.t + plotH.value - (Math.min(v, maxY.value) / maxY.value) * plotH.value

function path(values: (number | null)[]) {
  let d = ''
  let pen = false
  values.forEach((v, i) => {
    if (v === null) {
      pen = false
      return
    }
    d += `${pen ? 'L' : 'M'}${x(i).toFixed(1)},${y(v).toFixed(1)}`
    pen = true
  })
  return d
}
function areaPath(values: (number | null)[]) {
  const pts = values.map((v, i) => (v === null ? null : [x(i), y(v)] as const)).filter(Boolean) as (readonly [number, number])[]
  if (pts.length < 2) return ''
  const base = pad.t + plotH.value
  return `M${pts[0][0]},${base}` + pts.map((p) => `L${p[0].toFixed(1)},${p[1].toFixed(1)}`).join('') + `L${pts[pts.length - 1][0]},${base}Z`
}

const ticks = computed(() => [0, 0.25, 0.5, 0.75, 1].map((f) => f * maxY.value))
const xTicks = computed(() => {
  if (n.value < 2) return []
  const count = Math.min(6, Math.max(2, Math.floor(plotW.value / 90)))
  return Array.from({ length: count }, (_, k) => Math.round((k / (count - 1)) * (n.value - 1)))
})

function onMove(ev: PointerEvent) {
  const r = (ev.currentTarget as SVGElement).getBoundingClientRect()
  const px = ev.clientX - r.left
  if (px < pad.l - 4 || px > width.value - pad.r + 4 || n.value < 2) {
    hover.value = null
    return
  }
  hover.value = Math.max(0, Math.min(n.value - 1, Math.round(((px - pad.l) / plotW.value) * (n.value - 1))))
}
const tipLeft = computed(() => (hover.value === null ? 0 : Math.min(x(hover.value) + 12, width.value - 170)))
</script>

<template>
  <div class="lc" ref="el">
    <div v-if="legend && series.length > 1" class="legend">
      <span v-for="s in series" :key="s.name"><i :style="{ background: s.color }"></i>{{ s.name }}</span>
    </div>
    <div class="plot" :style="{ height: height + 'px' }">
      <svg v-if="hasData" :width="width" :height="height" @pointermove="onMove" @pointerleave="hover = null" role="img">
        <g class="grid">
          <line v-for="t in ticks" :key="t" :x1="pad.l" :x2="width - pad.r" :y1="y(t)" :y2="y(t)" />
        </g>
        <g class="ylab">
          <text v-for="t in ticks" :key="'l' + t" :x="pad.l - 8" :y="y(t) + 4" text-anchor="end">{{ yFormat(t) }}</text>
        </g>
        <g class="xlab">
          <text v-for="i in xTicks" :key="'x' + i" :x="x(i)" :y="height - 5" text-anchor="middle">{{ labels[i] }}</text>
        </g>
        <template v-for="s in series" :key="s.name">
          <path v-if="area" :d="areaPath(s.values)" :fill="s.color" fill-opacity="0.12" />
          <path :d="path(s.values)" fill="none" :stroke="s.color" stroke-width="2" stroke-linejoin="round" stroke-linecap="round" />
        </template>
        <g v-if="hover !== null">
          <line class="cross" :x1="x(hover)" :x2="x(hover)" :y1="pad.t" :y2="pad.t + plotH" />
          <template v-for="s in series" :key="'d' + s.name">
            <circle v-if="s.values[hover] !== null" :cx="x(hover)" :cy="y(s.values[hover] as number)" r="4" :fill="s.color" stroke="var(--card)" stroke-width="2" />
          </template>
        </g>
      </svg>
      <div v-else class="nodata">{{ emptyText }}</div>
      <div v-if="hover !== null && hasData" class="tip" :style="{ left: tipLeft + 'px' }">
        <div class="tip-t">{{ labels[hover] }}</div>
        <div v-for="s in series" :key="'t' + s.name" class="tip-r">
          <i :style="{ background: s.color }"></i><span>{{ s.name }}</span><b class="num">{{ s.values[hover] === null ? '—' : yFormat(s.values[hover] as number) }}</b>
        </div>
      </div>
    </div>
  </div>
</template>

<style scoped>
.lc { width: 100%; min-width: 0; }
.legend { display: flex; gap: 14px; justify-content: flex-end; font-size: 12px; color: var(--text-2); margin-bottom: 4px; }
.legend i, .tip i { display: inline-block; width: 10px; height: 10px; border-radius: 3px; margin-right: 6px; vertical-align: -1px; }
.plot { position: relative; }
svg { display: block; touch-action: none; }
.grid line { stroke: var(--grid); stroke-width: 1; }
.ylab text, .xlab text { fill: var(--text-3); font-size: 11px; font-variant-numeric: tabular-nums; }
.cross { stroke: var(--text-3); stroke-dasharray: 3 3; }
.nodata { height: 100%; display: flex; align-items: center; justify-content: center; color: var(--text-3); font-size: 13px; border: 1px dashed var(--border); border-radius: 10px; }
.tip { position: absolute; top: 8px; min-width: 150px; background: var(--card); border: 1px solid var(--border); border-radius: 8px; box-shadow: var(--shadow-lg); padding: 8px 10px; font-size: 12px; pointer-events: none; z-index: 5; }
.tip-t { color: var(--text-2); margin-bottom: 4px; }
.tip-r { display: flex; align-items: center; gap: 4px; }
.tip-r span { flex: 1; color: var(--text-2); }
.tip-r b { color: var(--text); font-weight: 600; }
</style>
