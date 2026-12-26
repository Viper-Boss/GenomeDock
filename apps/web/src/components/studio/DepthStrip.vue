<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { computed, onBeforeUnmount, ref, shallowRef, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { api, errorText } from '../../api/client'
import { color } from './chromosomeProjection'

interface Tile {
  start: number
  end: number
  depth: number
  uncovered: number
}
const props = defineProps<{ file: string; reference: string; chr: string; length: number; center: number }>()
const emit = defineEmits<{ pick: [t: Tile] }>()
const { locale } = useI18n()
const l = (a: string, b: string) => (locale.value === 'en' ? b : a)
const tiles = shallowRef<Tile[]>([])
const busy = ref(false),
  error = ref('')
const current = computed(() => tiles.value.find((t) => props.center >= t.start && props.center <= t.end))
const maximum = computed(() => Math.max(0, ...tiles.value.map((t) => t.depth)))
const fmt = (n: number) => n.toLocaleString(locale.value, { maximumFractionDigits: 2 })
function describe(t: Tile) {
  return (
    fmt(t.start) +
    '–' +
    fmt(t.end) +
    ' · ' +
    fmt(t.depth) +
    '× · ' +
    l('未覆盖 ', 'Uncovered ') +
    fmt(t.uncovered) +
    ' bp'
  )
}
let controller: AbortController | undefined
function reset() {
  controller?.abort()
  tiles.value = []
  busy.value = false
  error.value = ''
}
watch(() => [props.file, props.reference, props.chr, props.length], reset, { flush: 'sync' })
onBeforeUnmount(reset)
async function scan() {
  reset()
  const task = new AbortController()
  controller = task
  busy.value = true
  const start = Math.max(1, Math.min(props.length - 999999, props.center - 500000))
  try {
    const data = await api.post<Tile[]>(
      '/api/v1/genes/tiles',
      {
        file_id: props.file,
        reference_id: props.reference,
        chr: props.chr,
        start,
      },
      task.signal,
    )
    if (!task.signal.aborted) tiles.value = data
  } catch (e) {
    if (!task.signal.aborted) error.value = errorText(e, locale.value)
  } finally {
    if (!task.signal.aborted) busy.value = false
  }
}
</script>
<template>
  <div class="strip">
    <button id="scan-depth" class="btn sm" :disabled="busy" @click="scan">
      {{
        busy ? l('扫描中…', 'Scanning…') : l('扫描附近深度（最多 1 Mb）', 'Scan nearby depth (up to 1 Mb)')
      }}
    </button>
    <div v-if="error" role="alert" class="small notice">{{ error }}</div>
    <template v-if="tiles.length">
      <span class="small muted">{{
        l('点选色块定位 · 每格最多 20 kb', 'Select a bin · up to 20 kb each')
      }}</span>
      <div class="tiles">
        <button
          v-for="t in tiles"
          :key="t.start"
          class="tile"
          :aria-pressed="current === t"
          :title="describe(t)"
          :aria-label="describe(t)"
          :style="{ background: color('coverage', 0, t.depth / (maximum || 1)) }"
          @click="emit('pick', t)"
        />
      </div>
      <span class="small">{{
        current ? describe(current) : l('已移出扫描区，可重新扫描。', 'Outside the scan. Scan again.')
      }}</span>
      <span class="small muted">{{ l('本区间最高', 'Local maximum') }} · {{ fmt(maximum) }}×</span>
    </template>
  </div>
</template>
<style scoped>
.strip {
  display: grid;
  gap: 9px;
  min-width: 0;
}
.tiles {
  display: grid;
  grid-template-columns: repeat(10, minmax(0, 1fr));
  gap: 3px;
}
.tile {
  border: 0;
  padding: 0;
  height: 24px;
  cursor: pointer;
  border-radius: 4px;
}
.tile[aria-pressed='true'],
.tile:hover,
.tile:focus-visible {
  outline: 2px solid var(--text);
  outline-offset: 1px;
  z-index: 1;
}
</style>
