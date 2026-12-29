<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { ref, computed, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import GenomeRing from './GenomeRing.vue'
import RegionDepth from './RegionDepth.vue'
import { regionScan, type RegionScan } from './qcCharts'
import { ringLimit } from './GenomeRing'
import type { Coverage } from './genomeSummary'
import type { FileRecord } from '../api/types'
import { api, errorText } from '../api/client'
const props = defineProps<{ rows: Coverage[]; file: string; reference: string; vcfs: FileRecord[] }>()
const emit = defineEmits<{ open: [chr: string, range: [number, number]] }>()
const { locale } = useI18n()
const l = (a: string, b: string) => (locale.value === 'en' ? b : a)
const format = (x: number) => x.toLocaleString(locale.value, { maximumFractionDigits: 2 })
const visible = ref(false),
  selected = ref(''),
  vcf = ref(''),
  metric = ref('depth'),
  start = ref(1),
  threshold = ref(10)
const all = ref(false),
  busy = ref(false),
  error = ref('')
const density = ref<Record<string, number>>()
const scan = ref<RegionScan>()
const rows = computed(() => {
  const main = props.rows.filter((x) => /^(chr)?([1-9]|1[0-9]|2[0-2]|X|Y|M|MT)$/.test(x.name))
  return all.value || !main.length ? props.rows : main
})
const ring = ref(false)
const canRing = computed(
  () => rows.value.length <= ringLimit && rows.value.every((r) => Number.isSafeInteger(r.end) && r.end > 0),
)
watch(
  canRing,
  (ok) => {
    if (!ok) ring.value = false
  },
  { flush: 'sync' },
)
function pick(chr: string, position: number) {
  selected.value = chr
  start.value = position
}
const page = ref(0)
const pageSize = 96
const shown = computed(() => rows.value.slice(page.value * pageSize, (page.value + 1) * pageSize))
watch(
  rows,
  () => {
    page.value = 0
  },
  { flush: 'sync' },
)
watch(page, () => {
  selected.value = shown.value[0]?.name ?? ''
})
const active = computed(() => rows.value.find((x) => x.name === selected.value) ?? rows.value[0])
const maxLength = computed(() => rows.value.reduce((m, r) => Math.max(m, r.end), 1))
const ready = computed(() => !!props.file && !!props.reference)
function value(r: Coverage) {
  if (metric.value === 'depth') return r.mean_depth
  if (metric.value === 'breadth') return r.coverage_pct
  const n = density.value?.[r.name]
  return typeof n === 'number' && r.end ? (n * 1e6) / r.end : null
}
const max = computed(() =>
  metric.value === 'breadth' ? 100 : rows.value.reduce((m, r) => Math.max(m, value(r) ?? 0), 0.0001),
)
const suffix = computed(() => (metric.value === 'depth' ? '×' : metric.value === 'breadth' ? '%' : ' / Mb'))
function tone(n: number | null) {
  if (n === null) return 'var(--border)'
  if (n === 0) return 'var(--bg)'
  const hue = metric.value === 'density' ? 259 : metric.value === 'depth' ? 205 : 166
  return 'hsl(' + hue + ' 69% ' + (86 - Math.min(1, n / max.value) * 48) + '%)'
}
let ticket = 0
function clear() {
  ticket++
  error.value = ''
  scan.value = undefined
  busy.value = false
}
watch(
  [() => props.rows, () => props.file, () => props.reference],
  () => {
    clear()
    selected.value = ''
    start.value = 1
    density.value = undefined
    vcf.value = ''
    metric.value = 'depth'
  },
  { flush: 'sync' },
)
watch(
  [selected, all],
  () => {
    start.value = 1
    clear()
  },
  { flush: 'sync' },
)
watch(start, clear, { flush: 'sync' })
watch(
  vcf,
  () => {
    clear()
    density.value = undefined
    metric.value = 'depth'
  },
  { flush: 'sync' },
)
async function request(mode: 'density' | 'tiles') {
  if (!ready.value || busy.value || !active.value) return
  if (mode === 'tiles') {
    if (!Number.isSafeInteger(start.value) || start.value < 1 || start.value > active.value.end) return
    scan.value = undefined
  }
  const n = ++ticket
  busy.value = true
  error.value = ''
  const payload = { file_id: props.file, reference_id: props.reference }
  try {
    if (mode === 'density') {
      const data = await api.post<Record<string, number>>('/api/v1/genes/density', {
        ...payload,
        vcf_id: vcf.value,
      })
      if (n === ticket) {
        density.value = data
        metric.value = 'density'
      }
    } else {
      const data = await api.post<unknown>('/api/v1/genes/tiles', {
        ...payload,
        chr: active.value.name,
        start: start.value,
      })
      if (n !== ticket) return
      const result = regionScan(data, start.value, active.value.end)
      if (result) scan.value = result
      else error.value = l('区间范围或数据不完整，请核对文件并重新扫描。', 'Incomplete or inconsistent windows. Check the file and scan again.')
    }
  } catch (e) {
    if (n === ticket) error.value = errorText(e, locale.value)
  } finally {
    if (n === ticket) busy.value = false
  }
}
</script>
<template>
  <section class="atlas stack" v-if="active">
    <div class="row wrap">
      <b>{{ l('全基因组染色体概览', 'Chromosome overview') }}</b
      ><span class="tag">{{ rows.length }} / {{ props.rows.length }}</span>
      <span class="spacer" />
      <button class="btn sm" @click="visible = !visible" :aria-expanded="visible">
        {{ visible ? l('收起概览', 'Collapse') : l('展开概览', 'Show overview') }}
      </button>
    </div>
    <template v-if="visible">
      <div class="row wrap">
        <button class="btn sm ring-toggle" :disabled="!canRing" :aria-pressed="ring" @click="ring = !ring">
          {{ ring ? l('条形图', 'Bar view') : l('环形图', 'Circular view') }}
        </button>
        <select v-if="!ring" class="select" :aria-label="l('图示指标', 'Map metric')" v-model="metric">
          <option value="depth">{{ l('平均深度', 'Mean depth') }}</option>
          <option value="breadth">{{ l('覆盖广度', 'Breadth') }}</option>
          <option v-if="density" value="density">{{ l('变异记录密度', 'VCF record density') }}</option>
        </select>
        <label class="small"><input type="checkbox" v-model="all" /> {{ l('全部序列', 'All sequences') }}</label>
        <span class="spacer" />
        <select v-model="vcf" class="select" :aria-label="l('密度图 VCF', 'Density VCF')">
          <option value="">{{ l('选择已建索引的 VCF', 'Choose indexed VCF') }}</option>
          <option v-for="v in vcfs" :key="v.id" :value="v.id">{{ v.display_name }}</option>
        </select>
        <button class="btn sm" :disabled="busy || !ready || !vcf" @click="request('density')">
          {{ l('读取变异密度', 'Load variant density') }}
        </button>
      </div>
      <small class="muted" v-if="!canRing"
        >{{ l('环形图最多展示 ', 'The circular view supports up to ') }}{{ ringLimit
        }}{{
          l(
            ' 条已知长度的序列。请取消“全部序列”或改用分页条形图。',
            ' sequences of known length. Clear “All sequences” or use the paginated bars.',
          )
        }}</small
      >
      <GenomeRing
        v-if="ring && canRing"
        :rows="rows"
        :active="active"
        :start="start"
        :ready="ready"
        :density="density"
        @pick="pick"
        @open="(name, range) => emit('open', name, range)"
      />
      <template v-else>
        <div class="legend small row wrap">
          <span>{{ l('长度按比例，颜色越深数值越高', 'Length to scale. Darker indicates higher values.') }}</span
          ><span class="spacer" />0 <i v-for="k in 5" :key="k" :style="{ background: tone((k * max) / 5) }" />{{
            format(max)
          }}{{ suffix }}
        </div>
        <div v-if="rows.length > pageSize" class="row wrap small">
          <button class="btn sm" :disabled="page === 0" @click="page--">{{ l('上一页', 'Previous page') }}</button>
          {{ page + 1 }} / {{ Math.ceil(rows.length / pageSize) }}
          <button class="btn sm" :disabled="(page + 1) * pageSize >= rows.length" @click="page++">
            {{ l('下一页', 'Next page') }}
          </button>
        </div>
        <div class="grid">
          <button
            v-for="r in shown"
            :key="r.name"
            class="strip"
            :class="{ chosen: r.name === active.name }"
            :aria-pressed="r.name === active.name"
            @click="selected = r.name"
            :title="r.name + ' · ' + format(r.end) + ' bp'"
          >
            <b>{{ r.name }}</b>
            <span class="rail"
              ><i :style="{ width: (100 * r.end) / maxLength + '%', background: tone(value(r)) }"
            /></span>
            <span>{{ value(r) === null ? '—' : format(value(r)!) + suffix }}</span>
          </button>
        </div>
      </template>
      <small v-if="ring ? density : metric === 'density'" class="muted">{{
        l(
          '每百万碱基的 VCF 索引记录数，含过滤记录，不代表个人携带数。未匹配或无统计显示 —。',
          'Index records per Mb including filtered entries. Not a genotype count. Dashes indicate unavailable or incompatible data.',
        )
      }}</small>
      <div class="region stack">
        <div class="row wrap">
          <b>{{ active.name }}</b
          ><small
            >{{ format(active.end) }} bp · {{ format(active.mean_depth) }}× ·
            {{ format(active.coverage_pct) }}%</small
          ><span class="spacer" /><small>{{ l('局部深度扫描', 'Local depth scan') }}</small>
        </div>
        <div class="row wrap">
          <label class="small"
            >{{ l('起点', 'Start') }}
            <input class="input" type="number" min="1" :max="active.end" v-model.number="start"
          /></label>
          <label class="small"
            >{{ l('低于', 'Below') }}
            <input
              class="input threshold"
              type="number"
              step="any"
              min="0"
              max="10000"
              v-model.number="threshold"
            />
            ×</label
          >
          <button
            class="btn sm"
            @click="request('tiles')"
            :disabled="!ready || busy || !Number.isInteger(start) || start < 1 || start > active.end"
          >
            {{ busy ? l('读取中…', 'Loading…') : l('扫描区间', 'Scan region') }}
          </button>
        </div>
        <small v-if="!ready" class="muted">{{
          l('请选择匹配参考并确认分析文件仍可用。', 'Select a matching reference and an available analysis file.')
        }}</small>
        <small class="muted">{{
          l(
            '按需重读当前文件，最多 1 Mb，每窗最多 20 kb。橙色标记平均深度低于自设值的窗口。选择后可浏览。',
            'Read up to 1 Mb of the current file in windows of up to 20 kb. Orange marks mean depth below your threshold. Select a window to browse.',
          )
        }}</small>
        <small v-if="!Number.isFinite(threshold) || threshold < 0 || threshold > 10000" role="alert">{{
          l('请输入 0–10,000 之间的深度。', 'Enter depth between 0 and 10,000.')
        }}</small>
        <RegionDepth v-if="scan" :scan="scan" :threshold="threshold" :sequence="active.name"
          @open="(range) => emit('open', active.name, range)" />
        <details v-if="scan">
          <summary class="small">{{ l('每个窗口的数值', 'All window values') }} · {{ scan.windows.length }}</summary>
          <div class="tiles">
            <button
              v-for="t in scan.windows"
              :key="t.start"
              @click="emit('open', active.name, [t.start, t.end])"
              :class="{ low: Number.isFinite(threshold) && t.depth < threshold && threshold <= 10000 }"
            >
              <b>{{ format(t.depth) }}×</b><span>{{ t.start }}–{{ t.end }}</span>
              <span>{{ l('未覆盖', 'Uncovered') }} {{ format(t.uncovered) }} bp</span>
            </button>
          </div>
        </details>
        <div class="row wrap" v-if="scan">
          <button class="btn sm" :disabled="start <= 1" @click="start = Math.max(1, start - 1000000)">
            {{ l('上一段', 'Previous') }}
          </button>
          <button class="btn sm" :disabled="start + 1000000 > active.end" @click="start += 1000000">
            {{ l('下一段', 'Next') }}
          </button>
        </div>
        <div class="notice" role="alert" v-if="error">{{ error }}</div>
      </div></template
    >
  </section>
</template>
<style scoped>
.atlas {
  gap: 12px;
  padding: 14px;
  border: 1px solid var(--border);
  border-radius: 14px;
  min-width: 0;
}
select {
  width: auto;
  max-width: 100%;
}
.legend {
  color: var(--text-2);
  gap: 5px;
}
.legend i {
  height: 9px;
  width: 20px;
  border-radius: 2px;
}
.grid,
.tiles {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(min(100%, 276px), 1fr));
  gap: 5px 12px;
  max-height: 420px;
  overflow: auto;
}
.strip,
.tiles button {
  border-radius: 9px;
  background: none;
  border: 1px solid transparent;
  color: inherit;
  font-size: 12px;
  padding: 8px;
  cursor: pointer;
  text-align: left;
}
.strip {
  display: grid;
  grid-template-columns: 52px 1fr auto;
  align-items: center;
  gap: 7px;
}
.strip b {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.strip:hover,
.strip.chosen,
.tiles button:hover {
  border-color: var(--primary);
  background: var(--bg);
}
.rail {
  display: flex;
  align-items: center;
}
.rail i {
  height: 15px;
  min-width: 3px;
  border-radius: 9px;
  box-shadow: inset 0 0 0 1px var(--border);
}
.region {
  background: var(--bg);
  border-radius: 10px;
  padding: 14px;
  gap: 10px;
  overflow-wrap: anywhere;
}
.region > * { min-width: 0; }
summary { cursor: pointer; padding-block: 6px; }
input.input {
  width: 130px;
  height: 32px;
}
input.threshold {
  width: 74px;
}
.tiles {
  grid-template-columns: repeat(auto-fit, minmax(min(100%, 156px), 1fr));
  max-height: 250px;
  gap: 8px;
}
.tiles button {
  display: grid;
  gap: 4px;
  border: 1px solid var(--border);
  border-left: 4px solid #119f8a;
}
.tiles .low {
  border-left-color: #e68b21;
}
.tiles b {
  font-size: 16px;
}
</style>
