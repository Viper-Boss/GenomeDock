<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, useId } from 'vue'
import { useI18n } from 'vue-i18n'
import { clamp, home, renderScene, type SceneItem, type SceneMode } from './chromosomeProjection'

const props = defineProps<{ items: SceneItem[]; selected: string; mode: SceneMode }>()
const emit = defineEmits<{ select: [id: string] }>()
const { locale } = useI18n()
const uid = useId()
const root = ref<HTMLDivElement>()
const box = ref({ width: 900, height: 490 })
const camera = ref(home())
const scene = computed(() =>
  renderScene(props.items, props.selected, props.mode, camera.value, box.value.width, box.value.height),
)
const selectedIndex = computed(() =>
  Math.max(
    0,
    props.items.findIndex((item) => item.id === props.selected),
  ),
)
const picking = ref(false)
let observer: ResizeObserver | undefined
onMounted(() => {
  if (!root.value || !window.ResizeObserver) return
  observer = new ResizeObserver(([{ contentRect }]) => {
    if (contentRect.width && contentRect.height) box.value = contentRect
  })
  observer.observe(root.value)
})
onBeforeUnmount(() => observer?.disconnect())

function reset() {
  camera.value = home()
}
function zoom(factor: number) {
  if (Number.isFinite(factor) && factor > 0) camera.value.scale = clamp(camera.value.scale * factor, 0.75, 3)
}
function svg() {
  return scene.value.svg
}
const uri = (xml: string) => 'data:image/svg+xml;charset=utf-8,' + encodeURIComponent(xml)
async function png(): Promise<Blob> {
  const image = new Image()
  image.src = uri(svg())
  await image.decode()
  const canvas = document.createElement('canvas')
  canvas.width = image.naturalWidth
  canvas.height = image.naturalHeight
  const ctx = canvas.getContext('2d')
  if (!ctx) throw Error('Canvas unavailable')
  ctx.drawImage(image, 0, 0)
  return new Promise((resolve, reject) =>
    canvas.toBlob((v) => (v ? resolve(v) : reject(Error('PNG unavailable'))), 'image/png'),
  )
}
defineExpose({ reset, zoom, svg, png })

const pointers = new Map<number, PointerEvent>()
let start: PointerEvent | undefined
let distance = 0
let dragged = false
function gap() {
  const [a, b] = pointers.values()
  return Math.hypot(a.clientX - b.clientX, a.clientY - b.clientY)
}
function down(e: PointerEvent) {
  if (e.button !== 0 || pointers.size >= 2) return
  root.value?.setPointerCapture?.(e.pointerId)
  pointers.set(e.pointerId, e)
  if (pointers.size === 1) {
    start = e
    dragged = false
  } else {
    distance = gap()
    dragged = true
  }
}
function move(e: PointerEvent) {
  const prev = pointers.get(e.pointerId)
  if (!prev || !start) return
  if (!dragged && Math.hypot(e.clientX - start.clientX, e.clientY - start.clientY) < 4) return
  pointers.set(e.pointerId, e)
  picking.value = dragged = true
  if (pointers.size > 1) {
    const current = gap()
    if (distance > 1) zoom(current / distance)
    distance = current
  } else {
    camera.value.yaw += (e.clientX - prev.clientX) * 0.012
    camera.value.pitch = clamp(camera.value.pitch + (prev.clientY - e.clientY) * 0.009, -0.87, 0.87)
  }
}
function end(e: PointerEvent) {
  if (!pointers.delete(e.pointerId)) return
  if (pointers.size) return
  start = undefined
  picking.value = false
  if (dragged || e.type !== 'pointerup') return
  const r = root.value?.getBoundingClientRect()
  if (!r?.width || !r.height) return
  const { width, height, cellW, cellH, cells } = scene.value
  const x = ((e.clientX - r.left) * width) / r.width
  const y = ((e.clientY - r.top) * height) / r.height
  const index = cells.findIndex((c) => Math.abs(x - c.x) <= cellW / 2 && Math.abs(y - c.y) <= cellH / 2)
  if (index !== -1) emit('select', props.items[index].id)
}
function key(e: KeyboardEvent) {
  const steps: Record<string, number> = {
    ArrowRight: 1,
    ArrowLeft: -1,
    ArrowDown: scene.value.columns,
    ArrowUp: -scene.value.columns,
  }
  if (e.key === 'Home' || e.key === '0') reset()
  else if (e.key === '+' || e.key === '=') zoom(1.2)
  else if (e.key === '-') zoom(1 / 1.2)
  else if (['Enter', ' '].includes(e.key) || Object.prototype.hasOwnProperty.call(steps, e.key)) {
    const n = props.items.length
    if (n) emit('select', props.items[(selectedIndex.value + (steps[e.key] || 0) + n) % n].id)
  } else return
  e.preventDefault()
}
</script>

<template>
  <div
    ref="root"
    class="chromosome-scene"
    :class="{ dragging: picking }"
    tabindex="0"
    role="listbox"
    :aria-label="
      locale === 'en'
        ? '3D chromosomes. Arrow keys to select, + or − to zoom, Home to reset.'
        : '三维染色体，方向键选择，加减键缩放，Home 复位'
    "
    :aria-activedescendant="items.length ? uid + '-' + selectedIndex : undefined"
    @keydown="key"
    @pointerdown="down"
    @pointermove="move"
    @pointerup="end"
    @pointercancel="end"
    @lostpointercapture="end"
    @wheel.prevent="zoom(Math.exp(-clamp($event.deltaY * ($event.deltaMode ? 16 : 1), -180, 180) * 0.0015))"
  >
    <img :src="uri(scene.svg)" alt="" draggable="false" />
    <div
      v-for="(cell, i) of scene.cells"
      :id="uid + '-' + i"
      :key="i"
      class="chromosome-hit"
      role="option"
      :aria-label="(locale === 'en' ? 'Chromosome ' : '染色体 ') + cell.label"
      :aria-selected="selected === items[i].id"
      :style="{
        left: (100 * cell.x) / scene.width + '%',
        top: (100 * cell.y) / scene.height + '%',
        width: (96 * scene.cellW) / scene.width + '%',
        height: (96 * scene.cellH) / scene.height + '%',
      }"
      @click="!$event.detail && emit('select', items[i].id)"
    ></div>
  </div>
</template>

<style scoped>
.chromosome-scene {
  width: 100%;
  height: 100%;
  position: relative;
  overflow: hidden;
  isolation: isolate;
  background: #050b20;
  user-select: none;
  touch-action: none;
  cursor: grab;
}
.chromosome-scene:focus-visible {
  outline: 2px solid #71f3ff;
  outline-offset: -2px;
}
.chromosome-scene img {
  width: 100%;
  height: 100%;
  pointer-events: none;
  display: block;
}
.chromosome-hit {
  position: absolute;
  transform: translate(-50%, -50%);
  border-radius: 14px;
}
@media (hover: hover) {
  .chromosome-scene:not(.dragging) .chromosome-hit:hover {
    background: #aeeeff0e;
    box-shadow: inset 0 0 0 1px #b1e8ff38;
    cursor: pointer;
  }
}
.dragging {
  cursor: grabbing;
}
</style>
