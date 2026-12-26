<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { computed, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { arcPath, layout, minimumArc, point, position } from './GenomeRing'
import type { Coverage } from './genomeSummary'
const props = defineProps<{
  rows: Coverage[]
  active: Coverage
  start: number
  ready: boolean
  density?: Record<string, number>
}>()
const emit = defineEmits<{ pick: [name: string, start: number]; open: [name: string, range: [number, number]] }>()
const { locale } = useI18n()
const l = (a: string, b: string) => (locale.value === 'en' ? b : a)
const format = (n: number) => n.toLocaleString(locale.value, { maximumFractionDigits: 2 })
const svg = ref<SVGSVGElement>()
const arcs = computed(() => layout(props.rows.map((row) => row.end)))
const selected = computed(() => props.rows.findIndex((row) => row.name === props.active.name))
const valid = computed(
  () => Number.isSafeInteger(props.start) && props.start >= 1 && props.start <= props.active.end,
)
const end = computed(() => Math.min(props.start + 19999, props.active.end))
const pointer = computed(() => {
  const arc = arcs.value[selected.value]
  const angle = arc.start + (arc.span * (props.start - 1)) / Math.max(props.active.end - 1, 1)
  return point(angle, 206)
})
const tracks = computed(() => {
  const list = [
    { label: l('平均深度', 'Mean depth'), values: props.rows.map((row) => row.mean_depth), unit: '×', hue: 210 },
    { label: l('覆盖广度', 'Breadth'), values: props.rows.map((row) => row.coverage_pct), unit: '%', hue: 168 },
  ]
  const density = props.density
  if (density) {
    list.push({
      label: l('记录密度', 'VCF density'),
      values: props.rows.map((row) =>
        typeof density[row.name] === 'number' ? (density[row.name] * 1e6) / row.end : NaN,
      ),
      unit: ' / Mb',
      hue: 258,
    })
  }
  return list.map((track) => {
    const max = track.unit === '%' ? 100 : Math.max(0, ...track.values.filter(Number.isFinite))
    const color = (n: number) => `hsl(${track.hue} 68% ${88 - (max ? n / max : 0) * 51}%)`
    return {
      ...track,
      color,
      max,
      display: (i: number) => (Number.isFinite(track.values[i]) ? format(track.values[i]) + track.unit : '—'),
    }
  })
})
const label = (i: number) => {
  const name = props.rows[i].name
  return [name, format(props.rows[i].end) + ' bp', ...tracks.value.map((t) => t.label + ' ' + t.display(i))].join(
    ' · ',
  )
}
function short(name: string, i: number) {
  return /^(chr)?([1-9]|1[0-9]|2[0-2]|X|Y|M|MT)$/.test(name) ? name.replace(/^chr/, '') : '#' + (i + 1)
}
function pick(i: number, event?: MouseEvent) {
  const row = props.rows[i]
  const rect = svg.value?.getBoundingClientRect()
  const start =
    event?.detail && rect?.width && rect.height
      ? position(
          arcs.value[i],
          row.end,
          event.clientX - rect.left - rect.width / 2,
          event.clientY - rect.top - rect.height / 2,
        )
      : 1
  emit('pick', row.name, start)
}
function key(i: number, e: KeyboardEvent) {
  if (e.key === 'Enter' || e.key === ' ') {
    e.preventDefault()
    pick(i)
    return
  }
  const step = ['ArrowRight', 'ArrowDown'].includes(e.key) ? 1 : ['ArrowLeft', 'ArrowUp'].includes(e.key) ? -1 : 0
  if (!step) return
  e.preventDefault()
  const next = (i + step + props.rows.length) % props.rows.length
  svg.value?.querySelectorAll<SVGGElement>('.ring-segment')[next]?.focus()
  pick(next)
}
</script>
<template>
  <div v-if="arcs.length" class="genome-ring">
    <svg
      ref="svg"
      viewBox="-250 -250 500 500"
      role="group"
      :aria-label="l('全基因组环形图', 'Circular genome map')"
    >
      <circle r="198" fill="var(--card-2)" />
      <circle r="108" fill="var(--card)" stroke="var(--border)" />
      <g
        v-for="(arc, i) in arcs"
        :key="rows[i].name"
        class="ring-segment"
        role="button"
        :tabindex="i === selected ? 0 : -1"
        :data-chr="rows[i].name"
        :aria-pressed="i === selected"
        :aria-label="label(i)"
        @keydown="key(i, $event)"
        @click="pick(i, $event)"
      >
        <title>{{ label(i) }}</title>
        <path class="highlight" :d="arcPath(arc, 202)" stroke-width="5" />
        <path
          v-for="(track, j) in tracks"
          :key="track.hue"
          :d="arcPath(arc, 181 - 27 * j)"
          :stroke="Number.isFinite(track.values[i]) ? track.color(track.values[i]) : 'var(--border-strong)'"
          :stroke-dasharray="Number.isFinite(track.values[i]) ? undefined : '4 4'"
          stroke-width="23"
        />
        <path :d="arcPath(arc, 158)" stroke="transparent" stroke-width="88" />
        <text
          :x="point(arc.start + arc.span / 2, 226)[0]"
          :y="point(arc.start + arc.span / 2, 226)[1]"
          class="arc-label"
          :font-size="short(rows[i].name, i).length > 2 ? 13 : 18"
        >
          {{ short(rows[i].name, i) }}
        </text>
      </g>
      <circle
        v-if="valid"
        :cx="pointer[0]"
        :cy="pointer[1]"
        r="6"
        fill="var(--primary)"
        stroke="var(--card)"
        stroke-width="2"
        pointer-events="none"
      />
      <g aria-hidden="true">
        <text y="-42" font-size="16">{{ l('当前序列', 'Selected') }}</text>
        <text font-size="32" font-weight="700">
          {{ active.name.length > 8 ? short(active.name, selected) : active.name }}
        </text>
        <text y="41" font-size="17">{{ format(active.end) }} bp</text>
      </g>
    </svg>
    <div class="stack panel">
      <div class="row wrap">
        <b>{{ active.name }}</b
        ><span class="spacer" /><span class="muted small">{{ l('外圈 → 内圈', 'Outer → inner') }}</span>
      </div>
      <div v-for="track in tracks" :key="track.hue" class="track">
        <div class="row">
          <b>{{ track.label }}</b
          ><span class="spacer" /><strong>{{ track.display(selected) }}</strong>
        </div>
        <div class="row muted small" v-if="track.values.some(Number.isFinite)">
          0
          <span
            class="scale"
            :style="{
              background: 'linear-gradient(to right,' + track.color(0) + ',' + track.color(track.max) + ')',
            }"
          />
          {{ format(track.max) }}{{ track.unit }}
        </div>
      </div>
      <small class="muted"
        >{{
          l(
            '颜色越深数值越高。每条弧显示整条序列的统计，按长度分配角度，短序列至少占 ',
            'Darker means higher. Arcs summarise entire sequences and scale by length, with a minimum of ',
          )
        }}{{ minimumArc }}°{{ l('。', '.') }}
        <template v-if="density">{{
          l('虚线或 — 表示无可用统计。', ' Dashes indicate unavailable statistics.')
        }}</template>
      </small>
      <label class="stack"
        >{{ l('浏览起点', 'Start position') }} · {{ valid ? format(start) + ' bp' : '—' }}
        <input
          class="ring-position"
          type="range"
          min="1"
          :max="active.end"
          :value="valid ? start : 1"
          @input="emit('pick', active.name, Number(($event.target as HTMLInputElement).value))"
        />
      </label>
      <button class="btn ring-open" :disabled="!ready || !valid" @click="emit('open', active.name, [start, end])">
        {{ l('浏览区间', 'Browse interval') }} {{ valid ? format(start) + '–' + format(end) : '' }}
      </button>
      <small class="muted">{{
        l(
          '点弧线选起点，或用方向键切换染色体、滑块微调位置。也可在下方输入精确坐标再扫描。',
          'Click an arc to set a start. Use arrows to switch chromosomes and the slider to adjust the start, or enter an exact position below to scan.',
        )
      }}</small>
    </div>
  </div>
</template>
<style scoped>
.genome-ring {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-evenly;
  gap: 16px;
}
svg {
  width: 100%;
  max-width: 500px;
  flex: 1 1 370px;
  min-width: 0;
  aspect-ratio: 1;
}
svg text {
  text-anchor: middle;
  dominant-baseline: central;
  fill: var(--text);
}
svg path {
  fill: none;
}
.ring-segment {
  cursor: pointer;
}
.arc-label {
  font-weight: 600;
}
.highlight {
  stroke: var(--border);
}
.ring-segment[aria-pressed='true'] .highlight,
.ring-segment:hover .highlight {
  stroke: var(--primary);
}
.ring-segment[aria-pressed='true'] text {
  fill: var(--primary);
}
.ring-segment:focus-visible {
  outline: none;
}
.ring-segment:focus-visible .highlight {
  stroke: var(--text);
  stroke-width: 7;
}
.panel {
  flex: 1 1 265px;
  max-width: 390px;
  min-width: 0;
  overflow-wrap: anywhere;
}
.track {
  display: grid;
  gap: 4px;
}
.scale {
  height: 7px;
  flex: 1;
  border-radius: 5px;
}
.ring-position {
  accent-color: var(--primary);
  margin: 0;
  width: 100%;
}
.ring-open {
  white-space: normal;
  height: auto;
  padding: 9px;
}
</style>
