<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, shallowRef, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import {
  Aperture,
  Undo2,
  Redo2,
  FolderOpen,
  Save,
  Check,
  Dna,
  Download,
  Film,
  Fingerprint,
  Waypoints,
  Orbit,
  Pause,
  Play,
  RectangleHorizontal,
  RectangleVertical,
  Shuffle,
  Sparkles,
  UsersRound,
  X,
} from 'lucide-vue-next'
import { drawArt, type ArtOptions, type ArtTheme } from './art'
import {
  artBand,
  artSize,
  cycleMs,
  downloadArt,
  renderArtwork,
  type ArtMetric,
  type ArtSize,
} from './artExport'

import { design, saveDesign, openDesign, frameTime, type Draft } from './artDraft'
const emit = defineEmits<{ leave: [draft: Draft] }>()
const props = defineProps<{ draft?: Draft; stats?: { coverage: number | null; density: number | null } }>()
const { locale } = useI18n()
const l = (zh: string, en: string) => (locale.value === 'en' ? en : zh)
const themes = [
  ['helix', Dna, '双螺旋', 'Helix'],
  ['galaxy', Waypoints, '星系', 'Galaxy'],
  ['ring', Orbit, '光环', 'Orbit'],
  ['minimal', Aperture, '极简', 'Minimal'],
  ['family', UsersRound, '家庭', 'Family'],
  ['stars', Sparkles, '星空', 'Stars'],
] as const
const palettes = [
  ['aurora', '#39e7ff', '#b77aff', '极光', 'Aurora'],
  ['sunset', '#ffb465', '#ff508e', '日落', 'Sunset'],
  ['jade', '#3ff3bc', '#c8f06b', '翡翠', 'Jade'],
  ['ice', '#c3f7ff', '#688fff', '冰川', 'Ice'],
] as const
const metrics = [
  ['coverage', '平均深度', 'Mean depth'],
  ['density', '每 Mb 记录数', 'Records per Mb'],
] as const
const theme = ref<ArtTheme>('helix')
const palette = ref<ArtOptions['palette']>('aurora')
const seed = ref(9045)
const density = ref(1)
const members = ref(3)
const portrait = ref(false)
const resolution = ref<'4K' | '8K'>('4K')
const preview = ref<HTMLCanvasElement>()
const ready = ref(true)
const running = ref(false)
const exporting = ref<ArtSize>()
const progress = ref(0)
const failure = ref<ArtSize>()
const chosen = shallowRef<{ metric: ArtMetric; band: number }>()
const selectedTheme = computed(() => themes.find(([key]) => key === theme.value)!)
const dimensions = computed(() => artSize(resolution.value, portrait.value))
const loop = computed(() => artSize('motion', portrait.value))
const settings = computed<ArtOptions>(() => ({
  theme: theme.value,
  palette: palette.value,
  seed: seed.value,
  members: members.value,
  density: chosen.value?.band ?? density.value,
}))
const band = (metric: ArtMetric) => artBand(metric, props.stats?.[metric])
function choose(metric: ArtMetric) {
  const value = band(metric)
  chosen.value = value == null || chosen.value?.metric === metric ? undefined : { metric, band: value }
}
function remix() {
  seed.value = (Math.floor(Math.random() * 0x7ffffffe) + seed.value + 1) % 0x7fffffff
}

let phase = 0
const filePicker = ref<HTMLInputElement>()
const draftError = ref(false),
  reading = ref(false)
const locked = computed(() => !!exporting.value || reading.value)
const undo = shallowRef<Draft[]>([]),
  redo = shallowRef<Draft[]>([])
const playhead = ref(0)
const manual = computed(() => ({
  theme: theme.value,
  palette: palette.value,
  seed: seed.value,
  density: density.value,
  members: members.value,
  portrait: portrait.value,
  resolution: resolution.value,
}))
function snapshot(state = manual.value) {
  return design({ ...state, version: 1, phase })
}
let applying = false
function apply(d: Draft) {
  slideEnd()
  applying = true
  chosen.value = undefined
  theme.value = d.theme
  palette.value = d.palette
  seed.value = d.seed
  density.value = d.density
  members.value = d.members
  portrait.value = d.portrait
  resolution.value = d.resolution
  phase = d.phase
  playhead.value = frameTime(phase)
  running.value = false
  applying = false
  draftError.value = false
  paint()
}
function remember(d: Draft) {
  undo.value = [...undo.value.slice(-39), d]
  redo.value = []
}
let sliding = false
function slideEnd() {
  sliding = false
}
watch(
  manual,
  (next, previous) => {
    if (applying) return
    const ranges = next.members !== previous.members || next.density !== previous.density
    if (!ranges || !sliding) remember(snapshot(previous))
    sliding = ranges
    draftError.value = false
  },
  { flush: 'sync' },
)
function travel(back: boolean) {
  const from = back ? undo : redo,
    to = back ? redo : undo
  const d = from.value[from.value.length - 1]
  if (!d || locked.value) return
  from.value = from.value.slice(0, -1)
  to.value = [...to.value, snapshot()]
  apply(d)
}
function seek(e: Event) {
  running.value = false
  playhead.value = (e.target as HTMLInputElement).valueAsNumber
  phase = playhead.value / cycleMs
  paint()
}
let alive = true
async function readFile(e: Event) {
  const field = e.target as HTMLInputElement
  const file = field.files?.[0]
  field.value = ''
  if (!file || locked.value) return
  reading.value = true
  running.value = false
  try {
    const d = await openDesign(file)
    if (!alive) return
    remember(snapshot())
    apply(d)
  } catch {
    draftError.value = true
  } finally {
    reading.value = false
  }
}
function saveDraft() {
  if (chosen.value || locked.value) return
  running.value = false
  saveDesign(snapshot())
}

let frame = 0
let last = 0
let observer: IntersectionObserver | undefined
let visible = true
let reduced: MediaQueryList | undefined
let job: AbortController | undefined
function paint() {
  const canvas = preview.value
  if (!canvas) return
  const dims = loop.value
  // A restored still must start with a clean canvas, independent of the
  // previously rendered animation. Keep the backing buffer during playback.
  if (!running.value || canvas.width !== dims.width || canvas.height !== dims.height) {
    canvas.width = dims.width
    if (canvas.height !== dims.height) canvas.height = dims.height
  }
  try {
    // Keep preview rendering on one canvas path across readbacks and remounts.
    const ctx = canvas.getContext('2d', { alpha: false, willReadFrequently: true })
    if (!ctx) throw Error('No canvas')
    drawArt(ctx, canvas.width, canvas.height, settings.value, phase)
    ready.value = true
  } catch {
    ready.value = false
    running.value = false
  }
}
function tick(now: number) {
  if (!last || now - last >= 1000 / 30) {
    if (last) phase = (phase + Math.min(now - last, 100) / cycleMs) % 1
    playhead.value = frameTime(phase)
    last = now
    paint()
  }
  if (running.value) frame = requestAnimationFrame(tick)
}
function syncPlayback() {
  cancelAnimationFrame(frame)
  last = 0
  if (running.value && visible && !document.hidden && !exporting.value) frame = requestAnimationFrame(tick)
}
function preferStill() {
  if (reduced?.matches) running.value = false
}
function cancel() {
  job?.abort()
}
watch([running, exporting], syncPlayback)
watch([settings, portrait, resolution], () => {
  failure.value = undefined
  cancel()
  paint()
})
// Never silently carry a previous selection into another sample or region.
watch(
  () => [props.stats, props.stats?.coverage, props.stats?.density],
  () => {
    if (chosen.value) {
      cancel()
      chosen.value = undefined
    }
  },
)
onMounted(() => {
  reduced = window.matchMedia?.('(prefers-reduced-motion: reduce)')
  reduced?.addEventListener('change', preferStill)
  if (props.draft) apply(props.draft)
  else running.value = !reduced?.matches
  document.addEventListener('visibilitychange', syncPlayback)
  if (preview.value && typeof IntersectionObserver !== 'undefined') {
    observer = new IntersectionObserver(([entry]) => {
      visible = entry.isIntersecting
      syncPlayback()
    })
    observer.observe(preview.value)
  }
  paint()
})
onBeforeUnmount(() => {
  alive = false
  emit('leave', snapshot())
  cancel()
  observer?.disconnect()
  reduced?.removeEventListener('change', preferStill)
  document.removeEventListener('visibilitychange', syncPlayback)
  cancelAnimationFrame(frame)
})
async function save(size: ArtSize) {
  if (locked.value || !ready.value) return
  const controller = new AbortController()
  job = controller
  exporting.value = size
  progress.value = 0
  failure.value = undefined
  const snapshot = { ...settings.value }
  const start = phase
  const vertical = portrait.value
  try {
    await new Promise((resolve) => window.setTimeout(resolve, 40))
    const blob = await renderArtwork(snapshot, start, size, vertical, controller.signal, (n) => {
      progress.value = n
    })
    if (!controller.signal.aborted) downloadArt(blob, size, vertical)
  } catch {
    if (!controller.signal.aborted) failure.value = size
  } finally {
    exporting.value = undefined
    job = undefined
  }
}
</script>

<template>
  <section id="art-studio" :aria-label="l('艺术画创作', 'Art studio')">
    <div class="studio-grid">
      <div class="showcase">
        <div class="stage card">
          <div class="mat" :class="{ vertical: portrait }">
            <canvas
              id="art-preview"
              ref="preview"
              role="img"
              :aria-label="l(selectedTheme[2] + '艺术画预览', selectedTheme[3] + ' artwork preview')"
            />
            <p v-if="!ready" role="alert">
              {{ l('当前浏览器无法绘制预览。', 'Preview unavailable in this browser.') }}
            </p>
          </div>
          <div class="transport">
            <button id="art-pause" class="btn" :disabled="locked || !ready" @click="running = !running">
              <component :is="running ? Pause : Play" :size="15" fill="currentColor" aria-hidden="true" />
              {{ running ? l('暂停', 'Pause') : l('播放', 'Play') }}
            </button>
            <span class="caption">{{ l('8 秒循环', '8 s loop') }}</span>
            <button id="art-remix" class="btn" :disabled="locked" @click="remix">
              <Shuffle :size="16" aria-hidden="true" />{{ l('换构图', 'Remix') }}
            </button>
          </div>
          <div class="scrub">
            <input
              id="art-time"
              type="range"
              :min="0"
              :max="cycleMs - 1"
              :value="playhead"
              @input="seek"
              :aria-label="l('定位并暂停画面', 'Seek and pause')"
              :disabled="locked || !ready"
            />
            <span>{{ (playhead / 1000).toFixed(2) }} / 8 s</span>
          </div>
          <div class="drafts">
            <button id="art-undo" class="btn sm" :disabled="locked || !undo.length" @click="travel(true)">
              <Undo2 :size="15" />{{ l('撤销', 'Undo') }}
            </button>
            <button id="art-redo" class="btn sm" :disabled="locked || !redo.length" @click="travel(false)">
              <Redo2 :size="15" />{{ l('重做', 'Redo') }}
            </button>
            <input
              hidden
              type="file"
              accept=".json,application/json"
              id="art-open-file"
              ref="filePicker"
              @change="readFile"
            />
            <button class="btn sm" id="art-open" :disabled="locked" @click="filePicker?.click()">
              <FolderOpen :size="15" />{{ l('打开草稿', 'Open draft') }}
            </button>
            <button class="btn sm" id="art-save" :disabled="locked || !!chosen" @click="saveDraft">
              <Save :size="15" />{{ l('保存草稿', 'Save draft') }}
            </button>
          </div>
          <p v-if="draftError" role="alert" class="hint">
            {{
              l(
                '无法读取，请使用本软件导出的 v1 JSON 草稿（不超过 2 KiB）。原画面已保留。',
                'Use a valid GenomeDock v1 JSON draft up to 2 KiB. The existing composition was kept.',
              )
            }}
          </p>
          <p v-else class="hint">
            {{
              chosen
                ? l(
                    '当前使用本地统计。恢复手动后可保存草稿，撤销和重做也会恢复手动。',
                    'Local statistics active. Return to manual to save. Undo and redo restore manual settings.',
                  )
                : l(
                    '拖动时间条定格。草稿只保存手动画面设置，下载后可重新打开。',
                    'Scrub to freeze a frame. Drafts only store manual artwork settings.',
                  )
            }}
          </p>
        </div>
        <div class="card inspiration">
          <div class="ins-head">
            <Fingerprint :size="20" aria-hidden="true" />
            <h3>{{ l('用本地统计调节疏密', 'Set density from local statistics') }}</h3>
            <span>{{ chosen ? l('已选档位', 'Preset applied') : l('未启用', 'Off') }}</span>
          </div>
          <p>
            {{
              l(
                '默认仅用合成参数。点选后仅将当前染色体的统计量映射为五档疏密之一。作品不含统计原值、样本名或位点。',
                'Synthetic by default. Choose a metric to set one of five density levels. No raw values, sample names or loci are included in the artwork.',
              )
            }}
          </p>
          <div class="local-options">
            <button
              v-for="[key, zh, en] in metrics"
              :key="key"
              class="btn"
              :data-metric="key"
              :aria-pressed="chosen?.metric === key"
              :disabled="locked || band(key) == null"
              @click="choose(key)"
            >
              <Check v-if="chosen?.metric === key" :size="15" aria-hidden="true" />{{ l(zh, en) }}
            </button>
            <button v-if="chosen" class="btn ghost" :disabled="locked" @click="chosen = undefined">
              <X :size="15" aria-hidden="true" />{{ l('恢复手动', 'Manual') }}
            </button>
          </div>
          <p v-if="metrics.every(([key]) => band(key) == null)" class="note">
            {{
              l(
                '选中有覆盖深度或 VCF 记录密度的染色体后可用。',
                'Select a chromosome with depth or VCF record density to enable this option.',
              )
            }}
          </p>
        </div>
      </div>

      <div class="card controls">
        <fieldset :disabled="locked">
          <legend>{{ l('画面主题', 'Theme') }}</legend>
          <div class="theme-grid">
            <button
              v-for="[key, icon, zh, en] in themes"
              :key="key"
              class="btn"
              :data-theme-id="key"
              :aria-pressed="theme === key"
              @click="theme = key"
            >
              <component :is="icon" :size="18" aria-hidden="true" />{{ l(zh, en) }}
            </button>
          </div>
          <div v-if="theme === 'family'" class="family">
            <label for="art-members"
              >{{ l('家庭成员数量', 'Family size') }}<b>{{ members }}</b></label
            >
            <input
              id="art-members"
              @change="slideEnd"
              @blur="slideEnd"
              v-model.number="members"
              type="range"
              min="2"
              max="6"
              step="1"
            />
          </div>
        </fieldset>
        <fieldset :disabled="locked">
          <legend>{{ l('色彩', 'Palette') }}</legend>
          <div class="palette-grid">
            <button
              v-for="[key, from, to, zh, en] in palettes"
              :key="key"
              class="swatch"
              :data-palette="key"
              :aria-pressed="palette === key"
              @click="palette = key"
            >
              <span :style="{ background: 'linear-gradient(110deg,' + from + ',' + to + ')' }">
                <Check v-if="palette === key" :size="16" :stroke-width="3" aria-hidden="true" />
              </span>
              {{ l(zh, en) }}
            </button>
          </div>
        </fieldset>
        <fieldset :disabled="locked">
          <legend>{{ l('画幅', 'Orientation') }}</legend>
          <div class="formats">
            <button id="art-landscape" class="btn" :aria-pressed="!portrait" @click="portrait = false">
              <RectangleHorizontal :size="17" aria-hidden="true" />{{ l('横屏', 'Wide') }} 16:9
            </button>
            <button id="art-portrait" class="btn" :aria-pressed="portrait" @click="portrait = true">
              <RectangleVertical :size="17" aria-hidden="true" />{{ l('竖屏', 'Tall') }} 9:16
            </button>
          </div>
        </fieldset>
        <div class="density">
          <label for="art-density">
            {{ l('粒子密度', 'Particle density') }}
            <b>{{
              chosen ? l('档位 ', 'Level ') + (chosen.band * 4 - 1) + '/5' : Math.round(density * 100) + '%'
            }}</b>
          </label>
          <input
            id="art-density"
            @change="slideEnd"
            @blur="slideEnd"
            type="range"
            min="0.5"
            max="1.5"
            step="0.05"
            :value="settings.density"
            :disabled="locked || !!chosen"
            @input="density = Number(($event.target as HTMLInputElement).value)"
          />
        </div>
        <div class="exports">
          <div class="save-still">
            <select
              id="art-resolution"
              v-model="resolution"
              class="select"
              :aria-label="l('静态图分辨率', 'PNG resolution')"
              :disabled="locked"
            >
              <option>4K</option>
              <option>8K</option>
            </select>
            <button
              id="art-export-png"
              class="btn primary"
              :disabled="!ready || locked"
              @click="save(resolution)"
            >
              <Download :size="16" aria-hidden="true" />{{ l('保存', 'Save') }} PNG
            </button>
          </div>
          <small
            >{{ dimensions.width }} × {{ dimensions.height }} px · {{ l('当前一帧', 'Current frame') }}</small
          >
          <button
            id="art-export-motion"
            class="btn block"
            :disabled="!ready || locked"
            @click="save('motion')"
          >
            <Film :size="16" aria-hidden="true" />{{ l('保存动态壁纸', 'Save animated wallpaper') }}
          </button>
          <small
            >{{ loop.width }} × {{ loop.height }} px · {{ l('8 秒循环 WebP', '8 s looping WebP') }}</small
          >
          <p v-if="resolution === '8K'" class="note">
            {{
              l(
                '8K 需要较多内存。设备资源有限时建议选 4K。',
                '8K requires more memory. Choose 4K on smaller devices.',
              )
            }}
          </p>
          <div v-if="exporting" class="progress-row">
            <span role="status">{{
              exporting === 'motion'
                ? l('生成中 ', 'Rendering ') + progress + '%'
                : l('正在生成图片…', 'Rendering…')
            }}</span>
            <button class="btn sm" id="art-cancel" @click="cancel">{{ l('取消', 'Cancel') }}</button>
          </div>
          <p v-else-if="failure" role="alert">
            {{
              failure === 'motion'
                ? l(
                    '无法编码动态 WebP。请试用支持 WebP 导出的浏览器。',
                    'Encoding failed. Try a browser that can export WebP.',
                  )
                : l('生成失败。请释放内存后尝试 4K。', 'Export failed. Free some memory and try 4K.')
            }}
          </p>
          <p v-else class="note">
            {{
              l(
                '离线生成。动态壁纸需用支持动态 WebP 的应用打开。',
                'Created offline. Open the loop in an app that supports animated WebP.',
              )
            }}
          </p>
        </div>
      </div>
    </div>
  </section>
</template>

<style scoped>
#art-studio {
  container-type: inline-size;
  min-width: 0;
}
.drafts,
.scrub {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 0 14px 12px;
}
.drafts {
  flex-wrap: wrap;
  border-top: 1px solid var(--border);
  padding-top: 12px;
}
#art-open {
  margin-left: auto;
}
.scrub input {
  flex: 1;
  accent-color: var(--primary);
  min-width: 0;
  margin: 0;
}
.scrub span {
  color: var(--text-2);
  font: 12px var(--mono);
  white-space: nowrap;
}
.stage .hint {
  margin: 0;
  padding: 0 14px 14px;
  font-size: 12px;
}
@container (max-width:500px) {
  .drafts {
    display: grid;
    grid-template-columns: 1fr 1fr;
  }
  #art-open {
    margin: 0;
  }
}
.studio-grid {
  display: grid;
  grid-template-columns: minmax(0, 1fr) clamp(312px, 31%, 370px);
  align-items: start;
  gap: 16px;
}
.showcase {
  min-width: 0;
  display: grid;
  gap: 14px;
}
.stage {
  padding: 0;
  overflow: hidden;
}
.mat {
  position: relative;
  display: grid;
  place-items: center;
  background: #070e1e;
}
.mat canvas {
  display: block;
  width: 100%;
  height: auto;
  aspect-ratio: 16/9;
}
.mat.vertical {
  padding: 12px;
  background: radial-gradient(ellipse at center, #233753, #091427);
}
.mat.vertical canvas {
  width: min(100%, 29vh, 300px);
  aspect-ratio: 9/16;
  box-shadow: 0 10px 30px #0006;
}
.mat p {
  position: absolute;
  color: white;
  padding: 20px;
}
.transport,
.ins-head,
.local-options,
.progress-row {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 9px;
}
.transport {
  padding: 12px 14px;
}
#art-remix {
  margin-left: auto;
}
.caption,
.note,
small {
  font-size: 12px;
  color: var(--text-2);
}
.ins-head svg,
.ins-head span,
b {
  color: var(--primary);
}
.ins-head h3 {
  font-size: 15px;
}
.ins-head span {
  font-size: 12px;
  margin-left: auto;
  padding: 2px 9px;
  background: var(--primary-soft);
  border-radius: 99px;
}
p {
  margin: 8px 0 12px;
  color: var(--text-2);
  font-size: 13px;
}
.note,
p[role='alert'] {
  margin: 9px 0 0;
}
p[role='alert'] {
  color: var(--danger);
}
.controls {
  display: grid;
  gap: 17px;
}
fieldset {
  border: 0;
  padding: 0;
  margin: 0;
  min-width: 0;
}
legend,
label {
  font-weight: 600;
  margin-bottom: 8px;
  padding: 0;
}
label,
.progress-row {
  display: flex;
  justify-content: space-between;
}
.theme-grid,
.formats,
.palette-grid,
.save-still {
  display: grid;
  gap: 7px;
  grid-template-columns: repeat(2, minmax(0, 1fr));
}
.theme-grid {
  grid-template-columns: repeat(3, minmax(0, 1fr));
}
.theme-grid .btn {
  height: 56px;
  flex-direction: column;
  gap: 3px;
}
.btn,
.select {
  font-size: 13px;
  padding: 0 10px;
}
.btn[aria-pressed='true'] {
  border-color: var(--primary);
  color: var(--primary);
  background: var(--primary-soft);
}
.palette-grid {
  grid-template-columns: repeat(4, minmax(0, 1fr));
}
.swatch {
  background: none;
  border: none;
  padding: 3px;
  border-radius: 8px;
  cursor: pointer;
  color: var(--text-2);
  font: inherit;
  font-size: 12px;
}
.swatch span {
  display: grid;
  place-items: center;
  color: #121c30;
  border-radius: 7px;
  height: 25px;
  margin-bottom: 6px;
  box-shadow: inset 0 0 0 1px #17243a13;
}
.swatch[aria-pressed='true'] {
  color: var(--primary);
  font-weight: 650;
}
.swatch[aria-pressed='true'] span {
  outline: 2px solid var(--primary);
  outline-offset: 2px;
}
.swatch:disabled {
  cursor: not-allowed;
  opacity: 0.6;
}
.swatch:focus-visible,
input:focus-visible {
  outline: 2px solid var(--primary);
  outline-offset: 2px;
}
.family {
  margin-top: 14px;
}
input[type='range'] {
  display: block;
  width: 100%;
  accent-color: var(--primary);
  margin: 0;
}
.exports {
  padding-top: 16px;
  border-top: 1px solid var(--border);
}
.save-still {
  grid-template-columns: 80px minmax(0, 1fr);
}
.exports small {
  display: block;
  text-align: center;
  margin-top: 4px;
}
#art-export-motion,
.progress-row {
  margin-top: 12px;
}
.progress-row {
  color: var(--primary);
  font-size: 13px;
}
@container (max-width: 800px) {
  .studio-grid {
    grid-template-columns: minmax(0, 1fr);
    gap: 12px;
  }
  .showcase {
    display: contents;
  }
  .inspiration {
    order: 2;
  }
  .controls {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }
  .exports {
    grid-column: 1/-1;
  }
}
@container (max-width: 590px) {
  .controls {
    grid-template-columns: minmax(0, 1fr);
  }
  .controls,
  .inspiration {
    padding: 14px;
  }
}
@container (max-width: 340px) {
  .caption {
    display: none;
  }
  .controls,
  .inspiration {
    padding: 11px;
  }
  .btn {
    padding-inline: 7px;
  }
  .formats .btn {
    font-size: 12px;
  }
  .theme-grid {
    gap: 4px;
  }
}
</style>
