<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { computed, defineAsyncComponent, onBeforeUnmount, onMounted, ref, shallowRef, watch } from 'vue'
import { useRoute } from 'vue-router'
import { useI18n } from 'vue-i18n'
import {
  Orbit,
  Sparkles,
  RotateCcw,
  Plus,
  Minus,
  Download,
  ArrowRight,
  ArrowLeft,
  Search,
  Star,
  ScanLine,
  Layers,
} from 'lucide-vue-next'
import { api, errorText, request } from '../api/client'
import type { WorkflowRecord, FileDetail, FileRecord } from '../api/types'
import { dateTime } from '../utils/format'
import { readQC, type QC } from '../components/studio/qcCompare'
import ComparePanel from '../components/studio/ComparePanel.vue'
import DepthStrip from '../components/studio/DepthStrip.vue'
import ChromosomeScene from '../components/studio/ChromosomeScene.vue'
import {
  example,
  exactMatch,
  validHit,
  bookmarks,
  model,
  perMb,
  windowAt,
  takeReport,
  type Gene,
  type Note,
  type Mode,
} from '../components/studio/atlas'
import type { Draft } from '../components/studio/artDraft'
const draft = shallowRef<Draft>()
const ArtStudio = defineAsyncComponent(() => import('../components/studio/ArtStudio.vue'))
const GenomeBrowser = defineAsyncComponent(() => import('../components/GenomeBrowser.vue'))
const route = useRoute(),
  art = computed(() => route.query.tab === 'art')
const { locale } = useI18n()
const l = (a: string, b: string) => (locale.value === 'en' ? b : a)
const fmt = (n: number | null) =>
  n === null ? '—' : n.toLocaleString(locale.value, { maximumFractionDigits: 2 })
const scene = ref<InstanceType<typeof ChromosomeScene>>()
const history = shallowRef<WorkflowRecord[]>([]),
  source = ref(''),
  rows = shallowRef(example)
const file = shallowRef<FileRecord>(),
  rid = ref(''),
  reference = ref(''),
  vcfs = shallowRef<FileRecord[]>([])
const libraries = shallowRef<{ id: string; reference_id: string; release: string }[]>([]),
  lib = ref('')
const profiles = shallowRef<{ id: string; alias: string; active: boolean }[]>([]),
  profile = ref('')
const term = ref(''),
  hits = shallowRef<Gene[]>(),
  more = ref(false),
  hit = shallowRef<Gene>(),
  favorites = shallowRef<Gene[]>([])
const vcf = ref(''),
  counts = shallowRef<Record<string, number>>(),
  mode = ref<Mode>('structure')
const selected = ref(example[0].id),
  active = computed(() => rows.value.find((r) => r.id === selected.value) ?? rows.value[0])
const picture = computed(() => model(rows.value, mode.value, counts.value, favorites.value, hit.value))
const stats = computed(() => ({ coverage: active.value.depth, density: perMb(counts.value, active.value) }))
const total = computed(() => rows.value.reduce((n, r) => n + r.length, 0))
const center = ref(Math.ceil(active.value.length / 2)),
  span = ref(1000),
  browsing = ref(false)
const bounds = computed(() => windowAt(active.value.length, center.value, span.value))
const busy = ref(false),
  error = ref(''),
  confirmed = ref(false)
const abort = new AbortController()
const get = <T,>(path: string) => request<T>('GET', '/api/v1/' + path, undefined, abort.signal)
const post = <T,>(path: string, data: unknown) => api.post<T>('/api/v1/' + path, data, abort.signal)
onBeforeUnmount(() => abort.abort())
async function run(fn: () => Promise<void>) {
  if (busy.value) return
  busy.value = true
  error.value = ''
  try {
    await fn()
  } catch (e) {
    error.value = errorText(e, locale.value)
  } finally {
    busy.value = false
  }
}
function select(id: string, g?: Gene) {
  selected.value = id
  hit.value = g
  center.value = g ? Math.ceil((g.lo + g.hi) / 2) : Math.ceil(active.value.length / 2)
  span.value = g ? ([100, 1000, 20000].find((n) => n >= g.hi - g.lo + 1) ?? 20000) : 1000
}
function changeLib() {
  hits.value = hit.value = undefined
  term.value = profile.value = ''
  favorites.value = []
}
const current = shallowRef<QC>(),
  baseline = shallowRef<QC>(),
  compareId = ref('')
const reportChoices = computed(() =>
  history.value.map((w, i) => ({
    id: w.id,
    label: l('质控', 'QC') + ' ' + (history.value.length - i) + ' · ' + dateTime(w.created_at, locale.value),
  })),
)
const gallery = ref<HTMLElement>()
const panel = ref<InstanceType<typeof ComparePanel>>()
function showComparison() {
  panel.value?.$el.scrollIntoView({ block: 'start' })
  panel.value?.$el.querySelector('button')?.focus({ preventScroll: true })
}
function highlight(id: string) {
  select(id)
  gallery.value?.scrollIntoView({ block: 'start' })
  scene.value?.$el.focus({ preventScroll: true })
}
async function readMatch(q: QC) {
  const detail = await get<FileDetail>('files/' + encodeURIComponent(q.fileId))
  if (detail.file.id !== q.fileId) return
  const match = exactMatch(detail, q.rows, q.expected)
  if (match) return { match, file: detail.file }
}
async function compareTo(id: string) {
  baseline.value = undefined
  compareId.value = ''
  const wf = history.value.find((w) => w.id === id)
  if (!wf || id === source.value || !rid.value || !current.value) return
  const q = await readQC(wf, get)
  const other = q && (await readMatch(q))
  if (!q || !other || other.match.reference_id !== rid.value) {
    error.value = l(
      '两份质控都需完整，并精确匹配同一个本地参考。已清空对照。',
      'Both reports must be complete and match the same local reference exactly. Baseline cleared.',
    )
    return
  }
  compareId.value = id
  baseline.value = q
}
function clear() {
  current.value = baseline.value = undefined
  compareId.value = ''
  source.value = vcf.value = rid.value = reference.value = lib.value = ''
  confirmed.value = false
  mode.value = 'structure'
  counts.value = file.value = undefined
  rows.value = example
  profiles.value = libraries.value = vcfs.value = []
  changeLib()
  select(example[0].id)
  scene.value?.reset()
}
async function load(id: string) {
  clear()
  const wf = history.value.find((w) => w.id === id)
  if (!wf) return
  const q = await readQC(wf, get)
  if (!q) {
    error.value = l(
      '质控不完整，或主染色体名称缺失、重复。已返回参考示例。',
      'Incomplete report or missing/ambiguous chromosomes. Showing the reference example.',
    )
    return
  }
  const data = q.rows
  current.value = q
  source.value = id
  rows.value = data
  select(data[0].id)
  mode.value = 'coverage'
  // Archived depth is useful even when an alignment has since been removed.
  const resolved = await readMatch(q)
  if (!resolved) return
  const { match, file: alignment } = resolved
  rid.value = match.reference_id
  file.value = alignment
  reference.value = match.reference_name
  const libs = await get<typeof libraries.value>('genes')
  libraries.value = libs.filter((r) => r.reference_id === rid.value)
  lib.value = libraries.value[0]?.id || ''
  const list: FileRecord[] = []
  for (let page = 1; page <= 100; page++) {
    const files = await get<{ items: FileRecord[]; total: number }>('files?page_size=200&page=' + page)
    list.push(...files.items)
    if (!files.items.length || list.length >= files.total) break
  }
  vcfs.value = list.filter((f) => f.format === 'vcf_gz' && f.exists && f.bgzf)
}
let initialized = false
function init() {
  if (art.value || initialized) return
  initialized = true
  const id = takeReport()
  run(async () => {
    history.value = (await get<WorkflowRecord[]>('workflows')).filter(
      (w) => w.template_id === 'genome_qc' && w.state === 'completed',
    )
    if (id) await load(id)
  })
}
onMounted(init)
watch(art, () => {
  browsing.value = false
  confirmed.value = false
  init()
})
watch(browsing, () => {
  confirmed.value = false
})
watch([mode, counts, favorites, hit, selected], () => {
  confirmed.value = false
})
function density() {
  counts.value = undefined
  mode.value = 'coverage'
  error.value = ''
  if (!vcf.value) return
  run(async () => {
    const result = await post<Record<string, number>>('genes/density', {
      file_id: file.value?.id,
      reference_id: rid.value,
      vcf_id: vcf.value,
    })
    if (!rows.value.some((r) => perMb(result, r) !== null)) {
      error.value = l('没有可核实的主染色体记录。', 'No verified primary sequences.')
      return
    }
    counts.value = result
    mode.value = 'density'
  })
}
function clearSearch() {
  hits.value = hit.value = undefined
}
function search() {
  if (!term.value.trim()) return
  hits.value = hit.value = undefined
  run(async () => {
    const result = await post<{ rows: Gene[]; more: boolean }>('genes/search', {
      id: lib.value,
      reference_id: rid.value,
      query: term.value.trim(),
    })
    hits.value = result.rows.filter((g) => validHit(g, rows.value))
    more.value = result.more
    if (hits.value.length === 1 && !more.value) select(hits.value[0].chr, hits.value[0])
  })
}
function listProfiles() {
  run(async () => {
    profiles.value = (await post<typeof profiles.value>('profiles', { action: 'list' })).filter(
      (p) => p.active,
    )
    if (!profiles.value.length) error.value = l('没有已授权的档案。', 'No authorized profiles.')
  })
}
function stars() {
  favorites.value = []
  hit.value = undefined
  error.value = ''
  if (!profile.value) return
  run(async () => {
    const data = await post<{ reference_id: string; notes: Note[] }>('profiles', {
      action: 'open',
      id: profile.value,
    })
    if (data.reference_id !== rid.value) {
      error.value = l('档案与质控的参考不一致。', 'Profile and QC references differ.')
      profile.value = ''
      return
    }
    favorites.value = bookmarks(data.notes, lib.value, rows.value)
  })
}
function save(format: 'svg' | 'png') {
  const view = scene.value
  if (!view || (source.value && !confirmed.value)) return
  run(async () => {
    const blob = format === 'png' ? await view.png() : new Blob([view.svg()], { type: 'image/svg+xml' })
    if (abort.signal.aborted || view !== scene.value) return
    const link = document.createElement('a')
    const url = URL.createObjectURL(blob)
    link.href = url
    link.download = 'GenomeDock-Chromosomes.' + format
    link.click()
    setTimeout(() => URL.revokeObjectURL(url), 5000)
    confirmed.value = false
  })
}
const spans = [20000, 1000, 100, 1]
const windowSizes = computed(() => (spans.includes(span.value) ? spans : [span.value, ...spans]))
function pick(t: { start: number; end: number }) {
  center.value = Math.ceil((t.start + t.end) / 2)
  span.value = t.end - t.start + 1
}
function position(e: Event) {
  const input = e.target as HTMLInputElement
  const n = input.valueAsNumber
  if (Number.isFinite(n)) center.value = Math.max(1, Math.min(active.value.length, Math.round(n)))
  input.value = String(center.value)
}
</script>

<template>
  <div class="page stack studio">
    <header class="page-head">
      <div>
        <h1><Orbit :size="25" /> {{ l('基因组影室', 'Genome studio') }}</h1>
        <p>
          {{
            art
              ? l(
                  '从合成图案开始，创作一幅只保存在本地的作品。',
                  'Design a wallpaper locally, starting from a synthetic pattern.',
                )
              : l('旋转染色体，探索每一条序列。', 'Turn the chromosomes and explore each sequence.')
          }}
        </p>
      </div>
      <nav class="switcher">
        <router-link replace to="/studio" :aria-current="!art ? 'page' : 'false'" :class="{ on: !art }"
          ><Layers :size="16" /> {{ l('3D 染色体', '3D chromosomes') }}</router-link
        >
        <router-link replace to="/studio?tab=art" :aria-current="art ? 'page' : 'false'" :class="{ on: art }"
          ><Sparkles :size="16" /> {{ l('DNA 艺术画', 'DNA art') }}</router-link
        >
      </nav>
    </header>
    <ArtStudio v-if="art" :stats="stats" :draft="draft" @leave="draft = $event" />
    <template v-else-if="browsing && file && rid">
      <div>
        <button class="btn" @click="browsing = false">
          <ArrowLeft :size="16" />{{ l('返回染色体全景', 'Back to overview') }}
        </button>
      </div>
      <GenomeBrowser
        :file="file"
        :reference="rid"
        :vcfs="vcfs"
        :initial="active.id"
        :bounds="bounds"
        :initial-vcf="stats.density === null ? '' : vcf"
        :initial-library="lib"
      />
    </template>
    <template v-else>
      <p v-if="error" role="alert" class="notice">{{ error }}</p>
      <section class="panels" :aria-busy="busy">
        <div ref="gallery" class="card gallery">
          <div class="bar">
            <div class="controls">
              <button
                class="btn sm"
                :class="{ primary: mode === 'structure' }"
                :aria-pressed="mode === 'structure'"
                @click="mode = 'structure'"
              >
                {{ l('结构', 'Structure') }}
              </button>
              <button
                v-if="source"
                class="btn sm"
                :class="{ primary: mode === 'coverage' }"
                :aria-pressed="mode === 'coverage'"
                @click="mode = 'coverage'"
              >
                {{ l('平均深度', 'Depth') }}
              </button>
              <button
                v-if="counts"
                class="btn sm"
                :class="{ primary: mode === 'density' }"
                :aria-pressed="mode === 'density'"
                @click="mode = 'density'"
              >
                {{ l('变异密度', 'Density') }}
              </button>
              <span v-if="!source" class="small muted"
                >GRCh38 · {{ rows.length }} {{ l('条主序列', 'sequences') }}</span
              >
            </div>
            <div class="controls">
              <button class="btn sm" :aria-label="l('缩小', 'Zoom out')" @click="scene?.zoom(1 / 1.2)">
                <Minus :size="16" />
              </button>
              <button class="btn sm" :aria-label="l('放大', 'Zoom in')" @click="scene?.zoom(1.2)">
                <Plus :size="16" />
              </button>
              <button class="btn sm" @click="scene?.reset()">
                <RotateCcw :size="15" />{{ l('复位', 'Reset') }}
              </button>
            </div>
          </div>
          <div class="viewer">
            <ChromosomeScene
              ref="scene"
              :items="picture.items"
              :selected="selected"
              :mode="mode"
              @select="select"
            />
          </div>
          <div v-if="mode !== 'structure' || favorites.length || hit" class="legend small">
            <template v-if="mode !== 'structure'">
              <template v-if="picture.max > 0"
                >0 <i class="scale" /> {{ fmt(picture.max) }}
                {{ mode === 'coverage' ? '×' : l('条 / Mb', 'records / Mb') }}</template
              >
              <span v-else>{{ l('有效值均为零或无数据', 'Zero or unavailable') }}</span>
              <span style="color: #78899f">●</span>{{ l('缺数据', 'Missing') }}
            </template>
            <span v-if="favorites.length" style="color: #ffd16a">● {{ l('收藏', 'Saved') }}</span>
            <span v-if="hit" style="color: #91fff3">● {{ hit.symbol }}</span>
          </div>
          <div class="bar small muted">
            {{
              l(
                '拖动旋转 · 双指或滚轮缩放 · 点选或按方向键切换',
                'Drag to turn · Pinch or scroll to zoom · Click or use arrow keys',
              )
            }}
          </div>
          <div class="exports">
            <p class="small muted">
              {{
                l(
                  '形状和配对仅作示意，不反映细胞核内位置、性别或拷贝数。',
                  'Schematic shapes and pairs. No nuclear position, sex or copy number inference.',
                )
              }}
            </p>
            <label v-if="source" class="small"
              ><input id="allow-scene" type="checkbox" v-model="confirmed" />
              {{
                l(
                  '图中可能包含我的统计和位置标记，确认导出。',
                  'Allow export of potentially personal colors and markers.',
                )
              }}</label
            >
            <div class="controls">
              <button
                v-for="format in ['png', 'svg'] as const"
                :key="format"
                :id="'scene-' + format"
                class="btn sm"
                :disabled="busy || (!!source && !confirmed)"
                @click="save(format)"
              >
                <Download :size="15" /> {{ format.toUpperCase() }}
              </button>
            </div>
          </div>
        </div>
        <aside class="stack side">
          <section class="card box">
            <label for="studio-run"><Layers :size="17" />{{ l('数据来源', 'Data source') }}</label>
            <select
              id="studio-run"
              class="select"
              :disabled="busy"
              :value="source"
              @change="run(() => load(($event.target as HTMLSelectElement).value))"
            >
              <option value="">{{ l('参考示例', 'Reference example') }} · GRCh38</option>
              <option v-for="w in reportChoices" :key="w.id" :value="w.id">{{ w.label }}</option>
            </select>
            <template v-if="rid && history.length > 1">
              <label for="studio-baseline">{{
                l('与另一份质控对比', 'Compare with another QC report')
              }}</label>
              <select
                id="studio-baseline"
                class="select"
                :disabled="busy"
                :value="compareId"
                @change="run(() => compareTo(($event.target as HTMLSelectElement).value))"
              >
                <option value="">{{ l('不对比', 'No comparison') }}</option>
                <option v-for="w in reportChoices.filter((x) => x.id !== source)" :key="w.id" :value="w.id">
                  {{ w.label }}
                </option>
              </select>
              <button v-if="baseline" class="btn sm" @click="showComparison">
                {{ l('查看下方差异表', 'View changes below') }} ↓
              </button>
            </template>
            <div v-if="busy" role="status" class="small muted">{{ l('正在处理…', 'Working…') }}</div>
            <template v-if="!source">
              <span class="small muted">{{
                l(
                  '仅展示参考长度。选择已完成的质控报告，查看自己的测序深度。',
                  'Reference lengths only. Pick a completed QC report to see sequencing depth.',
                )
              }}</span>
              <router-link class="jump" to="/explorer"
                >{{ l('去做全基因组质控', 'Run whole-genome QC') }}<ArrowRight :size="15"
              /></router-link>
            </template>
            <span v-else class="small muted">{{
              rid
                ? l('精确匹配 · ', 'Exact match · ') + reference
                : l(
                    '历史统计。打开局部视图需原文件与通过 MD5 核验的参考。',
                    'Archived statistics. Local browsing requires the file and an MD5-verified reference.',
                  )
            }}</span>
          </section>
          <section class="card box">
            <div class="controls between">
              <label for="studio-chr">{{ l('染色体', 'Chromosome') }}</label>
              <select
                id="studio-chr"
                class="select"
                :value="active.id"
                @change="select(($event.target as HTMLSelectElement).value)"
              >
                <option v-for="r in rows" :key="r.id" :value="r.id">{{ r.id }}</option>
              </select>
            </div>
            <div class="number" aria-live="polite">{{ fmt(active.length) }} <small>bp</small></div>
            <div class="track"><div :style="{ width: (100 * active.length) / total + '%' }" /></div>
            <span class="small muted"
              >{{ l('占所示序列总长', 'Share of displayed bases') }} ·
              {{ fmt((active.length * 100) / total) }}%</span
            >
            <dl v-if="source">
              <dt>{{ l('平均深度', 'Depth') }}</dt>
              <dd>{{ fmt(active.depth) }}{{ active.depth === null ? '' : '×' }}</dd>
              <dt>{{ l('覆盖比例', 'Breadth') }}</dt>
              <dd>{{ fmt(active.breadth) }}{{ active.breadth === null ? '' : '%' }}</dd>
              <template v-if="counts"
                ><dt>{{ l('记录 / Mb', 'Records / Mb') }}</dt>
                <dd>{{ fmt(stats.density) }}</dd></template
              >
            </dl>
            <template v-if="rid">
              <label for="studio-center"><ScanLine :size="17" />{{ l('定位到碱基', 'Locate a base') }}</label>
              <input
                type="range"
                min="1"
                :max="active.length"
                v-model.number="center"
                :aria-label="l('位置', 'Position')"
              />
              <div class="coords">
                <input
                  type="number"
                  class="input"
                  id="studio-center"
                  min="1"
                  :max="active.length"
                  :value="center"
                  @change="position"
                />
                <select class="select" v-model.number="span" :aria-label="l('窗口大小', 'Window size')">
                  <option v-for="n in windowSizes" :key="n" :value="n">
                    {{ n % 1000 === 0 ? n / 1000 + ' kb' : n + ' bp' }}
                  </option>
                </select>
              </div>
              <span class="small muted">{{ active.id }} · {{ fmt(bounds[0]) }} – {{ fmt(bounds[1]) }}</span>
              <DepthStrip
                v-if="file"
                :file="file.id"
                :reference="rid"
                :chr="active.id"
                :length="active.length"
                :center="center"
                @pick="pick"
              />
              <button class="btn primary" id="open-igv" :disabled="busy" @click="browsing = true">
                {{ l('在本地 IGV 中查看', 'Open in local IGV') }} <ArrowRight :size="16" />
              </button>
            </template>
          </section>
          <router-link class="card teaser" replace to="/studio?tab=art"
            ><Sparkles :size="19" />{{ l('制作 DNA 壁纸', 'Create a DNA wallpaper') }} <ArrowRight :size="17"
          /></router-link>
        </aside>
      </section>
      <ComparePanel
        v-if="current && baseline"
        ref="panel"
        :key="compareId"
        :selected="selected"
        :current="current"
        :baseline="baseline"
        :current-label="reportChoices.find((w) => w.id === source)?.label || ''"
        :baseline-label="reportChoices.find((w) => w.id === compareId)?.label || ''"
        @pick="highlight"
      />
      <section class="card overlays" v-if="rid">
        <div class="box">
          <label for="studio-vcf"
            ><Layers :size="17" />{{ l('变异记录密度', 'Variant record density') }}</label
          >
          <select class="select" id="studio-vcf" v-model="vcf" :disabled="busy" @change="density">
            <option value="">{{ l('不叠加 VCF', 'No VCF overlay') }}</option>
            <option v-for="v in vcfs" :key="v.id" :value="v.id">{{ v.display_name }}</option>
          </select>
          <span class="small muted">{{
            l(
              '请选择同一样本的已索引 VCF.gz。按整条染色体计算每 Mb 的全部记录，包含过滤记录，可涉及多样本，不代表个人携带数。',
              'Choose an indexed VCF.gz for this sample. Counts include filtered records and may span multiple samples. Not a personal variant count.',
            )
          }}</span>
        </div>
        <div class="box">
          <label for="studio-lib"><Search :size="17" />{{ l('基因定位', 'Find a gene') }}</label>
          <select
            class="select"
            id="studio-lib"
            v-model="lib"
            :disabled="busy || !libraries.length"
            @change="changeLib"
          >
            <option v-if="!libraries.length" value="">
              {{ l('缺少同参考注释库', 'No matching library') }}
            </option>
            <option v-for="v in libraries" :key="v.id" :value="v.id">{{ v.release }}</option>
          </select>
          <router-link v-if="!lib" class="jump" to="/explorer"
            >{{ l('在工作台准备注释库', 'Set up annotations in workspace') }} →</router-link
          >
          <form v-else class="search" @submit.prevent="search">
            <input
              id="studio-term"
              class="input"
              :disabled="busy"
              v-model="term"
              :placeholder="l('基因名或编号', 'Name or identifier')"
              :aria-label="l('基因名或编号', 'Gene name or identifier')"
              maxlength="128"
              @input="clearSearch"
            />
            <button class="btn" :disabled="busy || !term.trim()">{{ l('定位', 'Find') }}</button>
          </form>
          <span v-if="hits && !hits.length" class="small muted">{{
            l('当前主序列没有匹配结果', 'No match on displayed sequences')
          }}</span>
          <div class="results">
            <button v-for="g in hits" :key="g.gid + g.chr" class="btn sm" @click="select(g.chr, g)">
              {{ g.symbol }} · {{ g.chr }} {{ g.lo }}–{{ g.hi }}
            </button>
          </div>
          <span class="small" v-if="hits && more">{{
            l('仅显示部分结果，请细化搜索。', 'Partial results. Refine your search.')
          }}</span>
        </div>
        <div class="box">
          <label><Star :size="17" />{{ l('收藏的基因', 'Favorite genes') }}</label>
          <button
            v-if="!profiles.length"
            id="list-profiles"
            class="btn"
            :disabled="busy || !lib"
            @click="listProfiles"
          >
            {{ l('选择已授权档案', 'Choose authorized profile') }}
          </button>
          <select
            v-else
            class="select"
            :aria-label="l('档案', 'Profile')"
            id="studio-profile"
            :disabled="busy || !lib"
            v-model="profile"
            @change="stars"
          >
            <option value="">{{ l('不显示收藏', 'Hide favorites') }}</option>
            <option v-for="p in profiles" :key="p.id" :value="p.id">{{ p.alias }}</option>
          </select>
          <span class="small muted">{{
            l(
              '仅标出同一注释库的收藏位置，相近标记可能重叠。请自行确认样本一致。',
              'Favorites from this library only. Nearby markers may overlap. Check the sample identity yourself.',
            )
          }}</span>
          <span v-if="profile && !busy && !favorites.length" class="small">{{
            l('无匹配收藏', 'No matching favorites')
          }}</span>
          <div class="results">
            <button class="btn sm" v-for="g in favorites" :key="g.gid + g.chr" @click="select(g.chr, g)">
              ★ {{ g.symbol }} · {{ g.chr }}
            </button>
          </div>
        </div>
      </section>
    </template>
  </div>
</template>
<style scoped>
.studio {
  container-type: inline-size;
  min-width: 0;
}
.page-head {
  justify-content: space-between;
  align-items: center;
}
h1,
.switcher,
.switcher a,
.controls,
.bar,
.box label,
.teaser,
.jump,
.exports,
.legend,
.search {
  display: flex;
  align-items: center;
  gap: 8px;
}
h1 svg,
.box label svg,
.jump {
  color: var(--primary);
}
.switcher {
  padding: 4px;
  background: var(--card-2);
  border: 1px solid var(--border);
  border-radius: 14px;
  gap: 3px;
  flex-wrap: wrap;
}
.switcher a {
  color: var(--text-2);
  border-radius: 10px;
  font-size: 14px;
  padding: 9px 14px;
  font-weight: 600;
}
.switcher a.on {
  background: var(--card);
  color: var(--primary);
  box-shadow: var(--shadow);
}
.panels {
  display: grid;
  grid-template-columns: minmax(0, 1fr) clamp(290px, 29%, 346px);
  gap: 16px;
  align-items: start;
}
.gallery {
  scroll-margin-top: 80px;
  padding: 0;
  overflow: hidden;
  min-width: 0;
}
.bar,
.exports,
.legend {
  justify-content: space-between;
  padding: 14px 18px;
  flex-wrap: wrap;
}
.exports {
  border-top: 1px solid var(--border);
}
.exports p {
  margin: 0;
  flex: 1 1 235px;
}
.exports:has(label) p {
  flex-basis: 100%;
}
.exports label {
  flex: 1 1 240px;
}
.viewer {
  height: clamp(430px, 52vh, 600px);
  overflow: hidden;
}
.controls {
  flex-wrap: wrap;
  gap: 6px;
}
.between {
  justify-content: space-between;
}
.controls .btn {
  min-height: 34px;
}
.legend {
  background: #0c1631;
  color: #e1eaff;
  justify-content: center;
}
.scale {
  height: 7px;
  width: 108px;
  border-radius: 6px;
  background: linear-gradient(90deg, #2dd4bf, #538aff, #b47aff, #ffa45e);
}
.side,
.box,
.overlays,
.select,
.input {
  min-width: 0;
}
.box {
  padding: 18px;
  display: flex;
  flex-direction: column;
  gap: 12px;
  overflow-wrap: anywhere;
}
.box label,
.jump,
.teaser {
  font-weight: 600;
}
.jump {
  font-size: 14px;
}
.box .select,
.box .input {
  width: 100%;
  max-width: 100%;
}
#studio-chr {
  width: auto;
}
.number {
  font-size: clamp(23px, 2.1vw, 32px);
  font-weight: 680;
  letter-spacing: -0.03em;
  font-variant-numeric: tabular-nums;
}
.number small {
  font-weight: 500;
  color: var(--text-3);
  font-size: 16px;
}
.track {
  height: 7px;
  border-radius: 5px;
  background: var(--card-2);
}
.track div {
  min-width: 3px;
  height: 100%;
  background: linear-gradient(100deg, #399dff, #8c70fe);
  border-radius: 5px;
}
dl,
.coords {
  display: grid;
  grid-template-columns: 1fr auto;
  margin: 0;
  gap: 8px;
}
.coords {
  grid-template-columns: minmax(0, 1fr) 101px;
}
input[type='range'] {
  accent-color: var(--primary);
  width: 100%;
  margin: 0;
}
dt {
  color: var(--text-2);
}
dd {
  margin: 0;
  font-variant-numeric: tabular-nums;
  font-weight: 600;
  text-align: right;
}
.teaser {
  padding: 19px;
  color: var(--primary);
  background: linear-gradient(110deg, var(--primary-soft), var(--violet-soft));
}
.teaser svg:last-child {
  margin-left: auto;
}
.overlays {
  display: grid;
  grid-template-columns: repeat(3, minmax(0, 1fr));
  padding: 0;
}
.search .btn {
  flex-shrink: 0;
}
.results {
  display: flex;
  gap: 6px;
  flex-wrap: wrap;
  max-height: 170px;
  overflow: auto;
}
.results:empty {
  display: none;
}
.results button {
  max-width: 100%;
  white-space: normal;
  overflow-wrap: anywhere;
  height: auto;
}
@container (max-width:890px) {
  .panels,
  .overlays {
    grid-template-columns: minmax(0, 1fr);
  }
  .page-head {
    flex-wrap: wrap;
    gap: 14px;
  }
  .side {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    align-items: start;
  }
}
@container (max-width:570px) {
  .side {
    display: flex;
  }
  .bar,
  .exports,
  .box {
    padding: 12px;
  }
  .switcher a {
    font-size: 13px;
    padding: 8px;
    gap: 5px;
  }
  .viewer {
    height: 438px;
  }
}
</style>
