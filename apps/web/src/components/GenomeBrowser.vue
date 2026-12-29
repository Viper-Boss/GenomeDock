<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { ChevronLeft, ChevronRight, ZoomIn, ZoomOut } from 'lucide-vue-next'
import type { FileRecord } from '../api/types'
import { api, errorText } from '../api/client'
import GeneDetail from './GeneDetail.vue'
import GeneSearch from './GeneSearch.vue'
import ClinvarEvidence from './ClinvarEvidence.vue'
import LocalMarks from './LocalMarks.vue'
import { locus, markerTrack, sequenceLimits, validRegion, windowSize, type Mark, type Locus } from './browserMarks'
import library from 'igv/dist/igv.min.js?url'
import bootstrap from './igvFrame.js?url&no-inline'
const props = defineProps<{
  file: FileRecord
  reference: string
  vcfs: FileRecord[]
  initial: string
  bounds?: [number, number]
  initialVcf?: string
  initialLibrary?: string
}>()
const { locale } = useI18n()
const l = (a: string, b: string) => (locale.value === 'en' ? b : a)
const choices = computed(() => props.file.header?.sequences ?? [])
const limits = computed(() => sequenceLimits(choices.value))
const chromosome = ref(props.initial || choices.value[0]?.name || '')
const length = computed(() => choices.value.find((r) => r.name === chromosome.value)?.length ?? 0)
const start = ref(1),
  end = ref(Math.min(length.value, 1000)),
  vcf = ref(props.vcfs.find((v) => v.id === props.initialVcf)?.id ?? '')
const frame = ref<HTMLIFrameElement>()
const geneIndex = ref('')
const selectedGene = ref<{ id: string; reference_id: string; chr: string; gid: string }>()
watch(
  [geneIndex, () => props.reference],
  () => {
    selectedGene.value = undefined
  },
  { flush: 'sync' },
)
function selectGene(h: { chr: string; lo: number; hi: number; strand: string; gid: string }) {
  selectedGene.value = { id: geneIndex.value, reference_id: props.reference, chr: h.chr, gid: h.gid }
  return jump(h)
}
function locate(lo: number, hi: number, strand: string) {
  if (selectedGene.value) jump({ chr: selectedGene.value.chr, lo, hi, strand })
}
interface Slice {
  assembly: string | null
  genes: null | {
    features: { name: string; strand: string; exons: { start: number; end: number }[] }[]
    more: boolean
  }
  locus: string
  reads: number
  fasta: string
  bam: string
  variants: null | { features: { start: number; name: string }[]; omitted: number }
}
const slice = ref<Slice | null>(null)
const busy = ref(false),
  error = ref(''),
  painted = ref(false)
const region = computed(() => ({ chrom: chromosome.value, start: start.value, end: end.value }))
const ok = computed(() => !!props.reference && validRegion(region.value, limits.value) &&
  end.value - start.value < windowSize)
const marks = ref<Mark[]>([])
const session = ref(0)
const track = computed(() => slice.value ? markerTrack(marks.value, region.value) : [])
const trackKey = computed(() => JSON.stringify(track.value))
// Only two local build assets may execute. The frame cannot access the parent,
// local storage, external services, forms, popups or navigation of the app.
const doc =
  "<!doctype html><meta charset=\"utf-8\"><meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; script-src 'self'; connect-src 'none'; img-src data:; style-src 'unsafe-inline'; font-src data:; form-action 'none'; base-uri 'none'\"><style>body{margin:4px;background:white;font:13px sans-serif}</style><div id=\"igv\"></div><script src=\"" +
  library +
  '"><\/script><script src="' +
  bootstrap +
  '"><\/script>'
let gen = 0,
  timer: number | undefined
function reset() {
  gen++
  clearTimeout(timer)
  slice.value = null
  busy.value = false
  error.value = ''
  painted.value = false
}
watch(
  chromosome,
  () => {
    start.value = 1
    end.value = Math.min(length.value, 1000)
  },
  { flush: 'sync' },
)
async function jump(h: { chr: string; lo: number; hi: number; strand: string }) {
  reset()
  const seq = choices.value.find((x) => x.name === h.chr)
  if (!seq || seq.length < h.hi) {
    error.value = l('该序列不在文件中。', 'Sequence unavailable in file.')
    return
  }
  chromosome.value = h.chr
  const margin = Math.max(0, Math.min(100, Math.floor((20000 - (h.hi - h.lo + 1)) / 2)))
  start.value = h.strand === '-' ? Math.max(1, h.lo - margin, h.hi - 19999) : Math.max(1, h.lo - margin)
  end.value = Math.min(seq.length, h.hi + margin, start.value + 19999)
  await load()
}
watch([chromosome, start, end, vcf, geneIndex], reset, { flush: 'sync' })
watch([() => props.file.id, () => props.file.mtime, () => props.file.created_at, () => props.reference, limits], () => {
  reset()
  marks.value = []
  session.value++
  selectedGene.value = undefined
}, { flush: 'sync' })
function viewMark(r: Locus) {
  if (busy.value || !props.reference || !validRegion(r, limits.value) || r.end - r.start >= windowSize) return
  selectedGene.value = undefined
  chromosome.value = r.chrom
  start.value = r.start
  end.value = r.end
  void load()
}
// Repaint the sandbox from the existing snapshot only. No new region read
// or private labels are needed to change the local overlay.
function prepareFrame() {
  clearTimeout(timer)
  painted.value = false
  busy.value = true
  timer = window.setTimeout(fail, 15000)
}
watch(trackKey, () => {
  if (slice.value) prepareFrame()
}, { flush: 'sync' })
function fail() {
  reset()
  error.value = l('轨道渲染失败，请缩小范围重试。', 'Track rendering failed. Try a smaller interval.')
}
function receive(e: MessageEvent) {
  if (e.origin !== 'null' || !frame.value || e.source !== frame.value.contentWindow || !slice.value) return
  if (e.data === 'gd:ready')
    frame.value.contentWindow?.postMessage(
      { ...JSON.parse(JSON.stringify(slice.value)), type: 'gd:window', marks: track.value, en: locale.value === 'en' },
      '*',
    )
  if (e.data === 'gd:painted') {
    clearTimeout(timer)
    busy.value = false
    painted.value = true
  }
  if (e.data === 'gd:error') fail()
}
onMounted(() => {
  window.addEventListener('message', receive)
})
let firstLoad = true
function initialWindow() {
  if (!firstLoad) return
  firstLoad = false
  if (props.bounds) {
    start.value = props.bounds[0]
    end.value = props.bounds[1]
    void load()
  }
}
onUnmounted(() => {
  window.removeEventListener('message', receive)
  reset()
})
async function load() {
  if (!ok.value || busy.value) return
  firstLoad = false
  reset()
  const ticket = gen
  busy.value = true
  try {
    const result = await api.post<Slice>('/api/v1/files/' + props.file.id + '/window', {
      chrom: chromosome.value,
      start: start.value,
      end: end.value,
      reference_id: props.reference,
      gene_index: geneIndex.value || null,
      vcf_id: vcf.value || null,
    })
    if (ticket !== gen) return
    if (result?.locus !== locus(region.value)) return fail()
    prepareFrame()
    slice.value = result
  } catch (e) {
    if (ticket === gen) {
      busy.value = false
      error.value = errorText(e, locale.value)
    }
  }
}
async function shift(mult: number, pan = 0) {
  const w = end.value - start.value + 1
  const span = Math.min(length.value, 20000, Math.max(1, Math.round(w * mult)))
  const left = Math.max(1, Math.min(length.value - span + 1, Math.round(start.value + (w - span) / 2 + w * pan)))
  start.value = left
  end.value = left + span - 1
  await load()
}
</script>
<template>
  <section class="card stack browser">
    <div class="row wrap">
      <strong>{{ l('基因组浏览器', 'Genome browser') }}</strong
      ><span class="tag">IGV.js 3.8.10</span><span class="muted small">{{ file.display_name }}</span>
    </div>
    <GeneSearch
      v-model="geneIndex"
      :initial-library="initialLibrary"
      :reference="reference"
      @jump="selectGene"
      @ready="initialWindow"
    />
    <GeneDetail
      v-if="selectedGene"
      v-model="vcf"
      :gene="selectedGene"
      :file="file.id"
      :vcfs="vcfs"
      @close="selectedGene = undefined"
      @locate="locate"
    />
    <LocalMarks v-if="reference" :key="session" v-model="marks" :limits="limits"
      :current="painted ? region : undefined" :busy="busy" @browse="viewMark" />
    <div class="fields">
      <label
        >{{ l('染色体', 'Sequence')
        }}<select class="select" v-model="chromosome">
          <option v-for="r in choices" :key="r.name">{{ r.name }}</option>
        </select></label
      >
      <label
        >{{ l('起点', 'Start') }}<input class="input" type="number" v-model.number="start" min="1" :max="length"
      /></label>
      <label
        >{{ l('终点', 'End') }}<input class="input" type="number" v-model.number="end" :min="start" :max="length"
      /></label>
      <label
        >VCF
        <select class="select" v-model="vcf">
          <option value="">{{ l('不叠加变异', 'No variants') }}</option>
          <option v-for="v in vcfs" :key="v.id" :value="v.id">{{ v.display_name }}</option>
        </select></label
      >
      <button class="btn primary" :disabled="!ok || busy" @click="load">
        {{ busy ? l('读取中…', 'Loading…') : l('查看区间', 'View region') }}
      </button>
    </div>
    <div class="muted small">
      {{
        l(
          '从 1 开始，含两端，最多 20,000 bp。需已建索引及精确匹配的参考。可选带索引、长度和 MD5 的 BGZF VCF。',
          '1-based inclusive, up to 20,000 bp. Requires an index and exact reference. Optional indexed BGZF VCF needs contig length and MD5.',
        )
      }}
    </div>
    <div class="notice" v-if="!reference">
      {{ l('请先选择匹配的参考基因组。', 'Select a matching reference above.') }}
    </div>
    <div class="notice" v-else-if="!ok">
      {{ l('请检查区间，染色体长度为', 'Check bounds. Sequence length') }} {{ length.toLocaleString() }}
    </div>
    <div role="alert" v-if="error" class="notice">{{ error }}</div>
    <div v-if="slice" class="row wrap">
      <b>{{ slice.locus }}</b
      ><span class="tag">{{ slice.reads }} {{ l('条读段', 'reads') }}</span
      ><span class="spacer" />
      <button
        v-for="[k, Icon, f, p] in [
          [l('左移', 'Left'), ChevronLeft, 1, -0.5],
          [l('放大', 'Zoom in'), ZoomIn, 0.5, 0],
          [l('缩小', 'Zoom out'), ZoomOut, 2, 0],
          [l('右移', 'Right'), ChevronRight, 1, 0.5],
        ] as const"
        :key="k"
        class="btn sm"
        :aria-label="k"
        :disabled="busy"
        @click="shift(f, p)"
      >
        <component :is="Icon" :size="14" />
      </button>
    </div>
    <iframe
      v-if="slice"
      :key="trackKey"
      ref="frame"
      inert
      sandbox="allow-scripts"
      :style="{ height: ((slice.genes ? 494 : 380) + (track.length ? 74 : 0)) + 'px' }"
      title="IGV.js"
      :srcdoc="doc"
      referrerpolicy="no-referrer"
    />
    <div v-if="painted && marks.length" class="small muted" role="status" data-test="mark-summary">
      {{ l('本窗相交标记', 'Overlapping marks') }} · {{ track.length }} / {{ marks.length }}
      <span v-for="m in track" :key="m.name" class="tag">{{ m.name }}</span>
      {{ l('只显示窗口内部分，轨道重叠时可从上方列表选取。', 'Clipped to this window. Use the list above to select overlapping marks.') }}
    </div>
    <div v-if="painted && slice?.genes" class="small stack">
      <details>
        <summary>{{ l('转录本与外显子', 'Transcripts and exons') }} · {{ slice.genes.features.length }}</summary>
        <div class="transcripts">
          <div v-for="(t, i) in slice.genes.features" :key="i">
            <b>{{ t.name }} ({{ t.strand }})</b> · {{ t.exons.map((e) => e.start + 1 + '–' + e.end).join(', ') }}
          </div>
        </div>
      </details>
      <small>{{
        l(
          '轨道高度有限，展开上方列表可查看已加载的转录本。',
          'Track height is limited. Expand the list to see loaded transcripts.',
        )
      }}</small>
      <div v-if="slice.genes.more" class="notice">
        {{ l('部分转录本超出显示上限，已省略。', 'Some transcripts exceeded display limits and were omitted.') }}
      </div>
    </div>
    <div v-if="painted && slice?.variants" class="row wrap small">
      {{ l('变异', 'Variants') }} {{ slice.variants.features.length }} ·
      {{ l('未显示的复杂或跨界记录', 'Complex or boundary records omitted') }} {{ slice.variants.omitted }}
      <span v-for="(v, i) in slice.variants.features" :key="i" class="tag">{{ v.start + 1 }} {{ v.name }}</span>
    </div>
    <small v-if="painted" class="muted">{{
      l(
        '仅显示该区间的主比对，排除重复标记和未通过质控的读段。已去除原读名、配对信息和附加标签。高深度时可能抽样。请用上方按钮移动或缩放，窗口外没有加载数据。',
        'Primary alignments only. Duplicate and QC-failed reads excluded. Names, mate data and tags removed. Dense tracks may be sampled. Use the controls above to load another window.',
      )
    }}</small>
    <ClinvarEvidence
      :assembly="painted ? slice?.assembly : null"
      :chrom="chromosome"
      :start="start"
      :end="end"
      :variants="painted ? slice?.variants?.features : undefined"
    />
  </section>
</template>
<style scoped>
.transcripts {
  max-height: 170px;
  overflow: auto;
  line-height: 1.8;
}
summary {
  cursor: pointer;
}
.fields {
  display: grid;
  grid-template-columns: 1fr 1fr 1fr 1.5fr auto;
  gap: 10px;
  align-items: end;
}
label {
  display: grid;
  gap: 5px;
  font-size: 13px;
  min-width: 0;
}
select,
input {
  min-width: 0;
  width: 100%;
}
iframe {
  width: 100%;
  height: 380px;
  border: 1px solid var(--border);
  border-radius: 10px;
  background: white;
}
.browser {
  overflow-wrap: anywhere;
}
@media (max-width: 960px) {
  .fields {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }
}
</style>
