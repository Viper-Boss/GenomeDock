<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onDeactivated, onMounted, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { Download, FolderOpen, ScanLine, Play, Pause, Trash2, X, ShieldCheck, RefreshCw } from 'lucide-vue-next'
import { api, ApiError } from '../api/client'
import PathPicker from './PathPicker.vue'
import ChipMarkers from './ChipMarkers.vue'
import VcfFilter from './VcfFilter.vue'
import { FilterMismatch } from './callNotes'
import ChipCoverage from './ChipCoverage.vue'
import ChipScanProgress from './ChipScanProgress.vue'
import { useChipScan, type Paused } from './useChipScan'
import { formats, chipSummary, sourceName, verifyPreview, type ChipResult, type Chip, type Preview } from './chipReport'

import { registered, verifiedReferences, type Choice, type AlignmentFormat } from './kinshipFiles'

const props = defineProps<{ choices: Choice[]; references: Choice[]; loading: boolean; listError: string }>()
defineEmits<{ reload: [] }>()
const { locale } = useI18n()
const en = computed(() => locale.value === 'en')
const l = (zh: string, english: string) => en.value ? english : zh
const fmt = (n: number) => n.toLocaleString(en.value ? 'en-US' : 'zh-CN')
const emptyChip = () => ({
  path: '', format: 'wegene' as Chip['format'], assembly: '' as Chip['assembly'] | '', measured: false, forward: false,
})
const pair = ref<'wgs' | 'alignment' | 'chip'>('wgs')
const bothChips = computed(() => pair.value === 'chip')
const fromReads = computed(() => pair.value === 'alignment')
const reads = ref<(Choice & { format: AlignmentFormat })[]>([])
const readRefs = ref<Choice[]>([])
const loadingReads = ref(false), readsError = ref('')
const fetching = computed(() => fromReads.value ? loadingReads.value : props.loading)
const listFailure = computed(() => fromReads.value ? readsError.value : props.listError)
const referencesForMode = computed(() => fromReads.value ? readRefs.value : props.references)
const sources = ref([emptyChip(), emptyChip()])
const chips = computed(() => bothChips.value ? sources.value : sources.value.slice(0, 1))
const sequencing = ref(''), reference = ref('')
const allowUnfiltered = ref(false)
const selectedReads = computed(() => reads.value.find(c => c.id === sequencing.value))
const picker = ref<number>()
const verified = ref<Preview[]>([])
const consentA = ref(false), consentB = ref(false), distinct = ref(false)
const minors = ref<'' | 'none' | 'child'>(''), guardian = ref(false), purpose = ref(false)
const minor = computed(() => minors.value === 'none' ? 'none' : 'authorized')
const error = ref(''), saving = ref(false), pdfError = ref(false)
const task = ref<'' | 'preview' | 'compare'>('')
const scan = useChipScan(l)
const { checkpoint, running, paused, progress, pausing, cancelling, mayPause, deleting, stale, issue, message, confirm } = scan
const busy = computed(() => !!task.value || saving.value || deleting.value)
const done = ref<{ data: ChipResult; date: Date; format?: AlignmentFormat }>()
const report = computed(() => done.value && chipSummary(done.value.data, verified.value[0], verified.value[1], en.value, done.value.date, done.value.format, allowUnfiltered.value))
const feedback = ref<HTMLElement>()
const previewed = computed(() => !!verified.value.length)
const incompatible = computed(() => bothChips.value && sources.value.every(s => s.assembly) &&
  sources.value[0].assembly !== sources.value[1].assembly)
const repeated = computed(() => bothChips.value && !!sources.value[0].path && sources.value[0].path === sources.value[1].path)
const canPreview = computed(() => !busy.value && !repeated.value && !incompatible.value && consentA.value &&
  (minors.value === 'none' || (minors.value === 'child' && guardian.value)) && purpose.value &&
  chips.value.every(s => s.path && s.assembly && s.forward) && (!bothChips.value || consentB.value))
const eligible = computed(() => verified.value.length === chips.value.length && verified.value.every(s => s.eligible > 0))
const canRun = computed(() => canPreview.value && eligible.value && consentB.value && distinct.value &&
  (bothChips.value || (!fetching.value && !listFailure.value &&
    (fromReads.value ? !!selectedReads.value : props.choices.some(c => c.id === sequencing.value)) &&
    referencesForMode.value.some(r => r.id === reference.value))))
const guidance = computed(() => {
  if (repeated.value) return l('请为两人选择不同的文件。', 'Choose distinct files for two people.')
  if (incompatible.value) return l('版本不同。请使用同一参考版本的原始文件，不要改标签。', 'Builds differ. Use matching exports. Do not relabel the build.')
  if (chips.value.some(s => !s.path || !s.assembly || !s.forward))
    return l('先选择芯片文件，核实参考版本和正链方向。', 'Select each chip file and verify its build and forward strand.')
  if (task.value === 'preview') return l('正在读取芯片分型…', 'Reading chip calls…')
  if (paused.value) return l('继续时会重新校验输入。', 'Inputs will be checked again before resuming.')
  if (task.value === 'compare' && checkpoint.value && (progress.value?.phase === 'checking' || progress.value?.phase === 'starting'))
    return l('正在检查输入，开始扫描后可暂停。', 'Checking inputs. Pause becomes available when scanning starts.')
  if (task.value === 'compare') return fromReads.value
    ? l('正在扫描比对文件并核对芯片位点，最长 2 小时…', 'Scanning aligned reads at chip sites. Time limit 2 hours…')
    : l('正在核对共有位点…', 'Comparing overlapping sites…')
  if (!previewed.value) return bothChips.value
    ? l('确认两份文件的授权后先预检芯片。', 'Confirm permission to review both chips.')
    : l('确认授权后先预检芯片。可以单独预检 A，再选择 WGS 文件。', 'Confirm permission to review chip data. You can review A before selecting a WGS file.')
  if (!eligible.value) return l('没有可用于比较的实测位点。请取得实测文件，或含明确逐行来源标记的导出。', 'No eligible direct calls. Obtain a directly measured export or one with a source label for each record.')
  if (!bothChips.value && (!sequencing.value || !reference.value)) return l('下一步选择 WGS 文件与已验证参考。', 'Next choose the WGS file and verified reference.')
  if (!canRun.value) return l('请核对双方授权和样本来源。', 'Check both permissions and sample provenance.')
  if (checkpoint.value) return l('将校验输入并自动查找可恢复的断点。', 'Inputs will be checked for a matching checkpoint.')
  if (fromReads.value) return l('将扫描本地 BAM / CRAM，可能耗时较长，最长 2 小时。可随时停止。', 'This scans the local BAM / CRAM and may take up to 2 hours. You can stop at any time.')
  return l('可开始比较。大文件可能需要几分钟，最长等待 10 分钟。', 'Ready to compare. Large files may take several minutes. The time limit is 10 minutes.')
})

let controller: AbortController | undefined
let generation = 0
function invalidate() {
  scan.reset()
  ++generation
  controller?.abort()
  controller = undefined
  done.value = undefined
  task.value = ''
  saving.value = false
  pdfError.value = false
  error.value = ''
}
function resetPreview() {
  checkpoint.value = false
  invalidate()
  verified.value = []
}
function revoke() {
  allowUnfiltered.value = false
  resetPreview()
  consentA.value = consentB.value = distinct.value = purpose.value = guardian.value = false
  minors.value = ''
}
let listing: AbortController | undefined
function closeReads() {
  listing?.abort()
  listing = undefined
  loadingReads.value = false
  readsError.value = ''
  reads.value = []
  readRefs.value = []
}
async function loadReads() {
  closeReads()
  sequencing.value = reference.value = ''
  const request = new AbortController()
  listing = request
  loadingReads.value = true
  try {
    const [bam, cram, refs] = await Promise.all([
      registered('bam', request.signal), registered('cram', request.signal), verifiedReferences(request.signal),
    ])
    if (request.signal.aborted) return
    reads.value = [...bam, ...cram]
    readRefs.value = refs
  } catch {
    if (!request.signal.aborted) readsError.value = l('未能读取比对文件和参考，请刷新。', 'Unable to list alignments and references. Try refreshing.')
  } finally {
    if (listing === request) {
      request.abort()
      loadingReads.value = false
      listing = undefined
    }
  }
}
function clear() {
  picker.value = undefined
  sources.value = [emptyChip(), emptyChip()]
  sequencing.value = reference.value = ''
  pair.value = 'wgs'
  revoke()
}
defineExpose({ clear, busy })
onMounted(() => window.addEventListener('pagehide', clear))
onDeactivated(clear)
onBeforeUnmount(() => {
  window.removeEventListener('pagehide', clear)
  clear()
})
watch(pair, () => {
  picker.value = undefined
  sequencing.value = reference.value = ''
  sources.value[1] = emptyChip()
  revoke()
  if (fromReads.value) void loadReads()
  else closeReads()
}, { flush: 'sync' })
for (const idx of [0, 1]) {
  watch(() => [sources.value[idx].format, sources.value[idx].assembly, sources.value[idx].path],
    () => {
      sources.value[idx].forward = false
      sources.value[idx].measured = false
    }, { flush: 'sync' })
}
watch(sources, revoke, { deep: true, flush: 'sync' })
// Selecting WGS after a single-chip review never reuses B's consent.
watch([sequencing, reference], () => {
  allowUnfiltered.value = false
  checkpoint.value = false
  invalidate()
  consentB.value = distinct.value = false
}, { flush: 'sync' })
watch(allowUnfiltered, () => {
  invalidate()
  consentB.value = distinct.value = false
}, { flush: 'sync' })
watch(minors, () => { guardian.value = false }, { flush: 'sync' })
watch([minors, guardian, consentA, purpose], resetPreview, { flush: 'sync' })
watch(consentB, () => {
  checkpoint.value = false
  if (bothChips.value) resetPreview()
  else invalidate()
}, { flush: 'sync' })
watch(distinct, () => {
  checkpoint.value = false
  invalidate()
}, { flush: 'sync' })
function stop() {
  if (running.value) void scan.cancel(invalidate)
  else invalidate()
}

function pick(paths: string[]) {
  if (picker.value !== undefined && paths.length === 1) {
    sources.value[picker.value] = { ...emptyChip(), format: sources.value[picker.value].format, path: paths[0] }
  }
  picker.value = undefined
}
function input(i: number): Chip {
  const s = chips.value[i]
  if (!s.assembly || !s.forward || !s.path) throw new Error()
  return { ...s, assembly: s.assembly, forward: true }
}
function checkedChip(i: number) {
  return { ...input(i), token: verified.value[i].token }
}

const markerInput = computed(() => verified.value[0]?.eligible ? checkedChip(0) : undefined)
async function execute(action: 'compare' | 'preview') {
  if (action === 'preview' ? !canPreview.value : !canRun.value) return
  invalidate()
  const ticket = generation
  controller = new AbortController()
  const signal = controller.signal
  task.value = action
  try {
    if (action === 'preview') {
      verified.value = []
      const summaries: Preview[] = []
      for (const i of chips.value.keys()) {
        const chip = input(i)
        const result = await api.post<Preview>('/api/v1/kinship/chip/preview', {
          chip, consent: i === 0 ? consentA.value : consentB.value, minor: minor.value, research_only: purpose.value,
        }, signal)
        if (signal.aborted) return
        summaries.push(verifyPreview(result, chip))
      }
      verified.value = summaries
    } else {
      const format = fromReads.value ? selectedReads.value?.format : undefined
      const data = await api.post<ChipResult | Paused>('/api/v1/kinship/chip/compare', {
        left: checkedChip(0),
        ...(bothChips.value ? { right: checkedChip(1) }
          : fromReads.value ? { alignment_id: sequencing.value, reference_id: reference.value, ...scan.start() }
          : { vcf_id: sequencing.value, reference_id: reference.value, allow_unfiltered: allowUnfiltered.value }),
        consent_left: consentA.value, consent_right: consentB.value, distinct: distinct.value,
        minor: minor.value, research_only: purpose.value,
      }, signal)
      if (signal.aborted || cancelling.value || !scan.accept(data)) return
      const date = new Date()
      chipSummary(data, verified.value[0], verified.value[1], en.value, date, format, allowUnfiltered.value)
      done.value = { data, date, format }
    }
  } catch (e) {
    if (signal.aborted || cancelling.value) return
    verified.value = []
    checkpoint.value = false
    error.value = e instanceof FilterMismatch
      ? l('无法核实 VCF 过滤策略，请检查本地服务版本后重试。', 'Could not verify VCF filtering. Check the local service version and retry.')
      : e instanceof ApiError ? l(e.body.message_zh, e.body.message_en) :
      l('无法读取或核对结果，请检查文件和本地服务后重新预检。', 'Could not verify the result. Check the files and local service, then repeat the review.')
  } finally {
    if (ticket === generation && !cancelling.value) {
      scan.detach()
      task.value = ''
      controller = undefined
      await nextTick()
      if (ticket === generation) feedback.value?.focus()
    }
  }
}

async function download() {
  if (busy.value || !report.value) return
  const ticket = generation
  const summary = report.value
  saving.value = true
  pdfError.value = false
  try {
    const { pdf } = await import('./KinshipPdf')
    if (ticket !== generation) return
    // Small chromosome bins can disclose individual calls. Only include
    // the global comparison in saved copies.
    const blob = await pdf({ ...summary, chromRows: [], cols: [] })
    if (ticket !== generation) return
    const link = document.createElement('a')
    link.download = 'GenomeDock-Chip-IBS.pdf'
    link.href = URL.createObjectURL(blob)
    try { link.click() } finally { setTimeout(() => URL.revokeObjectURL(link.href), 1000) }
  } catch {
    if (ticket === generation) pdfError.value = true
  } finally {
    if (ticket === generation) saving.value = false
  }
}
</script>
<template>
  <section class="chip-session stack">
    <div class="card stack">
      <header class="row wrap">
        <h2 class="row"><span class="num">1</span>{{ l('选择两份数据', 'Select data sources') }}</h2>
        <span class="spacer" />
        <label class="pair row">
          {{ l('比对方式', 'Compare') }}
          <select class="select" id="chip-pair" v-model="pair" autocomplete="off">
            <option value="wgs">{{ l('芯片 + 全基因组 VCF', 'Chip + WGS VCF') }}</option>
            <option value="alignment">{{ l('芯片 + BAM / CRAM', 'Chip + BAM / CRAM') }}</option>
            <option value="chip">{{ l('芯片 + 芯片', 'Chip + chip') }}</option>
          </select>
        </label>
      </header>
      <div class="source-grid">
        <section class="source stack" v-for="(s, i) in chips" :key="i">
          <h3>{{ i ? 'B' : 'A' }} · {{ l('芯片原始数据', 'Raw chip data') }}</h3>
          <div class="columns">
            <label>{{ l('导出格式', 'Export format') }}
              <select class="select" v-model="s.format" :id="i ? 'chip-b-format' : 'chip-a-format'" autocomplete="off">
                <option v-for="(name, id) in formats" :key="id" :value="id">{{ id === 'wegene' ? l('微基因 · 基础版等', 'WeGene · Basic and others') : name }}</option>
              </select>
            </label>
            <label>{{ l('文件对应的参考', 'Build in export') }}
              <select class="select" v-model="s.assembly" :id="i ? 'chip-b-assembly' : 'chip-a-assembly'" autocomplete="off">
                <option value="">{{ l('请核对导出说明', 'Check export notes') }}</option>
                <option>GRCh37</option>
                <option>GRCh38</option>
              </select>
            </label>
          </div>
          <button type="button" class="btn file" :id="i ? 'chip-b-pick' : 'chip-a-pick'" @click="picker = i">
            <FolderOpen :size="19" />
            <span>{{ s.path ? s.path.split(/[\\/]/).pop() : l('选择芯片文件', 'Choose chip file') }}</span>
          </button>
          <small class="muted">{{ l('请选择原始分型，最多 150 万行。支持 UTF-8 的 TXT / TSV、GZ 或单文件 ZIP。不要选择扩展数据或解读报告。', 'Select raw calls with up to 1.5 million rows. Use UTF-8 TXT / TSV, optionally gzipped or in a single-file ZIP. Avoid expanded exports and reports.') }}</small>
          <label class="check"><input type="checkbox" :id="i ? 'chip-b-forward' : 'chip-a-forward'" v-model="s.forward" :disabled="!s.path || !s.assembly" />
            {{ l('已核对版本和正链方向，不确定时先向检测方确认。', 'I checked the build and forward strand. If unsure, ask the provider first.') }}
          </label>
          <label class="check"><input type="checkbox" :id="i ? 'chip-b-measured' : 'chip-a-measured'" v-model="s.measured" :disabled="!s.path || !s.assembly" />
            {{ l('可选 · 检测方确认文件只含实测分型。', 'Optional · The provider confirms all calls are directly measured.') }}
          </label>
          <small class="muted">{{ l('含推算位点或来源不明请留空。预检将查找逐行来源，无法区分时不比对。', 'Leave unchecked for mixed or unknown data. Review looks for per-row labels and blocks comparison if sources cannot be separated.') }}</small>
        </section>
        <section v-if="!bothChips" class="source stack">
          <header class="row wrap">
            <h3>{{ l('B · 全基因组测序', 'B · Whole-genome sequencing') }}</h3>
            <span class="spacer" />
            <button class="btn sm" :disabled="fetching || busy" @click="fromReads ? loadReads() : $emit('reload')">
              <RefreshCw :size="14"/>{{ l('刷新', 'Refresh') }}
            </button>
          </header>
          <label v-if="fromReads">{{ l('已登记的单样本 BAM / CRAM', 'Registered single-sample BAM / CRAM') }}
            <select class="select" id="chip-alignment" v-model="sequencing" :disabled="fetching" autocomplete="off">
              <option value="">{{ l('选择已比对的测序文件', 'Select an alignment') }}</option>
              <option v-for="f in reads" :key="f.id" :value="f.id">{{ f.format.toUpperCase() }} · {{ f.name }}</option>
            </select>
          </label>
          <label v-else>{{ l('已登记的单样本 VCF', 'Registered single-sample VCF') }}
            <select class="select" id="chip-vcf" v-model="sequencing" :disabled="fetching" autocomplete="off">
              <option value="">{{ l('选择 .vcf.gz 文件', 'Select a .vcf.gz file') }}</option>
              <option v-for="f in choices" :key="f.id" :value="f.id">{{ f.name }}</option>
            </select>
          </label>
          <label>{{ l('已验证的参考基因组', 'Verified reference genome') }}
            <select class="select" id="chip-reference" v-model="reference" :disabled="fetching" autocomplete="off">
              <option value="">{{ l('选择两份数据共用的参考版本', 'Match the build of both inputs') }}</option>
              <option v-for="r in referencesForMode" :key="r.id" :value="r.id">{{ r.name }}</option>
            </select>
          </label>
          <small role="alert" v-if="listFailure">{{ listFailure }}</small>
          <small class="muted" role="status" v-else-if="fromReads && !fetching && (!reads.length || !readRefs.length)">
            {{ l('请先登记可访问的 BAM / CRAM，并导入和验证同版本参考。', 'Register an accessible BAM / CRAM and verify a matching reference first.') }}
          </small>
          <div class="row wrap small">
            <router-link to="/files">{{ l('登记文件', 'Register files') }} →</router-link>
            <router-link to="/references">{{ l('导入参考', 'Import reference') }} →</router-link>
          </div>
          <template v-if="fromReads">
            <small class="muted">{{ l('直接扫描芯片位点，无需 VCF。文件需按坐标排序、已建索引，所有读组使用同一样本名（SM）。参考序列的名称、长度和校验值（M5）须一致。', 'Scan chip positions directly, without a VCF. Use a coordinate-sorted, indexed file with one sample (SM) across read groups. Sequence names, lengths and checksums (M5) must match the reference.') }}</small>
            <small class="tip">{{ l('平均 30× 不保证每个位点都有足够读段。只比较质量合格的分型，未覆盖或证据不足的位点保留为未知。扫描上限 2 小时。', 'An average of 30× does not ensure coverage at each site. Only quality-passing calls are compared. Missing or insufficient evidence stays unknown. Scan limit 2 hours.') }}</small>
          </template>
          <template v-else>
            <small class="muted">{{ l('请选择有索引、含 GT、GQ、DP 的 BGZF VCF，常染色体长度和 MD5 须与参考匹配。不支持 gVCF。只有 BAM / CRAM 时，请切换上方比对方式。', 'Use an indexed BGZF VCF with GT, GQ, DP and matching autosome lengths and MD5s. No gVCF. For aligned reads, switch to BAM / CRAM above.') }}</small>
            <small class="tip">{{ l('仅选实测、未经填充的 VCF，优先保留纯合参考记录。只列变异会使结果偏向变异位点，未记录的分型均按未知处理。', 'Use non-imputed calls only. Prefer VCFs retaining homozygous reference calls. Variant-only VCFs bias the comparison. Absent calls stay unknown.') }}</small>
            <VcfFilter id="chip-unfiltered" v-model="allowUnfiltered" :disabled="busy || !sequencing || !reference || !sources[0].path" />
          </template>
        </section>
      </div>
    </div>

    <article class="card stack">
      <h2 class="row"><span class="num">2</span>{{ l('确认授权与用途', 'Confirm permissions and purpose') }}</h2>
      <div class="source-grid">
        <div class="stack">
          <label class="check"><input type="checkbox" id="chip-consent-a" v-model="consentA" />
            {{ l('已取得 A 的知情同意或合法授权，可读取并研究这份数据。', 'I have informed consent or lawful permission to review A’s data.') }}
          </label>
          <label class="check"><input type="checkbox" id="chip-consent-b" v-model="consentB" />
            {{ bothChips
              ? l('已取得 B 的知情同意或合法授权，可用于本次比对。', 'I have informed consent or lawful permission to compare B’s data.')
              : fromReads
              ? l('已取得 B 的知情同意或合法授权，并核实这份 BAM / CRAM 只含 B 本人的实测读段。', 'I have permission to compare B and verified that this BAM / CRAM contains only B’s sequenced reads.')
              : l('已取得 B 的知情同意或合法授权，并核实 B 是实测、未经填充的单样本 WGS VCF。', 'I have permission to compare B and verified a single-sample WGS VCF with directly measured, non-imputed calls.') }}
          </label>
          <label class="check"><input type="checkbox" id="chip-distinct" v-model="distinct" />
            {{ l('已核实两份数据来自不同的人，双方都已同意比较。', 'I verified that the data come from different people and comparison is authorized for both.') }}
          </label>
        </div>
        <fieldset class="stack">
          <legend class="muted">{{ l('本次涉及的人员', 'People involved') }}</legend>
          <div class="row wrap">
            <label class="check"><input type="radio" id="chip-adult" value="none" v-model="minors" name="chip-minor" />{{ l('均为成年人', 'Adults only') }}</label>
            <label class="check"><input type="radio" id="chip-child" value="child" v-model="minors" name="chip-minor" />{{ l('有未成年人', 'Includes a minor') }}</label>
          </div>
          <label v-if="minors === 'child'" class="check"><input type="checkbox" id="chip-guardian" v-model="guardian" />
            {{ l('已取得合法监护授权，并尊重未成年人的意愿、隐私与最佳利益。', 'I have lawful guardian authorization and respect the minor’s wishes, privacy and best interests.') }}
          </label>
          <label class="check"><input type="checkbox" id="chip-purpose" v-model="purpose" />
            {{ l('仅供研究，不用于确认、排除亲子关系或司法鉴定。', 'Research only. I will not use these counts to establish or exclude parentage or as legal evidence.') }}
          </label>
        </fieldset>
      </div>
      <div v-if="fromReads" class="checkpoint">
        <label class="check">
          <input type="checkbox" id="chip-checkpoint" v-model="checkpoint" :disabled="!canRun || !!paused || !!confirm"/>
          <span>{{ l('可选 · 双方授权在本机或 NAS 保存和恢复断点', 'Optional · Both people authorize local checkpoints and resume on this device or NAS') }}</span>
        </label>
        <small class="muted">{{ l('预检并完成授权后可启用。需额外读取和校验大文件。仅保存敏感的分染色体统计，不含路径或原始分型。离开、清空或更换输入会中止等待，已保存的断点仍保留；完成或主动取消时清理本次断点。', 'Available after review and consent. Extra reads verify large files. Only sensitive chromosome summaries are saved, without paths or raw calls. Leaving, clearing or changing inputs stops waiting but keeps checkpoints. Completing or cancelling removes this scan’s checkpoint.') }}</small>
        <button v-if="!busy && !confirm" id="chip-purge" class="btn sm" @click="confirm = 'purge'">
          <Trash2 :size="14" />{{ l('清理全部断点…', 'Clear all checkpoints…') }}
        </button>
      </div>
      <ChipScanProgress v-if="running || paused" :progress="progress" :paused="paused" :stale="stale" :pausing="pausing" :cancelling="cancelling" />
      <div class="controls row wrap">
        <button v-if="!paused" id="chip-preview" class="btn" :disabled="!canPreview || !!confirm" @click="execute('preview')">
          <ScanLine :size="17" />{{ previewed ? l('重新预检', 'Review again') : l('预检芯片', 'Review chip data') }}
        </button>
        <button id="chip-run" class="btn primary" :disabled="!canRun || !!confirm" @click="execute('compare')">
          <Play :size="16" />{{ paused ? l('继续扫描', 'Resume scan') : l('比较共有位点', 'Compare shared sites') }}
        </button>
        <button id="chip-pause" v-if="running && checkpoint" class="btn" :disabled="!mayPause" @click="scan.pause"><Pause :size="16" />{{ l('暂停', 'Pause') }}</button>
        <button id="chip-stop" class="btn" v-if="busy && !deleting" :disabled="cancelling" @click="stop"><X :size="16"/>{{ running ? l('取消扫描', 'Cancel scan') : l('停止等待', 'Stop waiting') }}</button>
        <button id="chip-discard" class="btn" v-if="paused && !busy && !confirm" @click="confirm = 'discard'"><Trash2 :size="16" />{{ l('删除本次断点…', 'Delete this checkpoint…') }}</button>
        <small role="status" class="muted">{{ guidance }}</small>
      </div>
      <div v-if="confirm" class="tip stack" role="group" aria-labelledby="chip-confirm-note">
        <div id="chip-confirm-note">{{ confirm === 'purge'
          ? l('确认有权删除本机或同一 NAS 服务上所有未完成的芯片比对断点？这可能影响其他使用者，删除不可恢复。', 'Are you authorized to permanently delete all unfinished chip comparison checkpoints on this device or shared NAS service? This may affect other users.')
          : l('删除本次断点后，已扫描的染色体需要重新计算。', 'Deleting this checkpoint means completed chromosomes must be scanned again.') }}</div>
        <div class="row wrap">
          <button id="chip-keep" class="btn" @click="confirm = ''">{{ l('保留', 'Keep') }}</button>
          <button id="chip-delete" class="btn" :disabled="busy" @click="scan.remove">{{ confirm === 'purge' ? l('已获授权，全部删除', 'Authorized, delete all') : l('确认删除', 'Delete checkpoint') }}</button>
        </div>
      </div>
      <small v-if="issue" role="alert" class="tip">{{ issue }}</small>
      <small v-if="message" role="status">{{ message }}</small>
      <small v-if="busy && !running && !deleting" class="muted">{{ l('停止等待会丢弃本次结果，本地计算可能短暂继续。', 'Stopping discards this response. Local processing may continue briefly.') }}</small>
    </article>

    <div class="stack feedback" ref="feedback" tabindex="-1">
      <div class="notice warn" role="alert" v-if="error">{{ error }}</div>
      <article v-if="report" id="chip-report" class="card stack">
        <header class="row wrap">
          <h2>{{ report.title }}</h2>
          <span class="tag">{{ report.assembly }}</span>
          <span class="spacer"/>
          <button id="chip-pdf" class="btn" :disabled="busy" @click="download"><Download :size="16" />{{ l('导出 PDF', 'Export PDF') }}</button>
        </header>
        <small class="muted">{{ report.date }} · {{ report.scope }}</small>
        <div class="metrics">
          <div v-for="[label, value] in report.counts" :key="label"><span>{{ label }}</span><strong>{{ value }}</strong></div>
        </div>
        <div class="tip" role="status"><b v-if="report.warning">{{ report.warning }}</b>{{ report.limits }}</div>
        <p>{{ report.method }}</p>
        <VcfFilter v-if="report.filtering" :summary="report.filtering" />
        <ChipCoverage v-if="done" :result="done.data" />
        <div class="scroll" tabindex="0">
          <table class="table num-table">
            <thead><tr><th scope="col" v-for="label in report.labels" :key="label">{{ label }}</th></tr></thead>
            <tbody><tr v-for="[label, ...values] in report.rows" :key="label">
              <th scope="row">{{ label }}</th><td v-for="(n, i) in values" :key="i">{{ n }}</td>
            </tr></tbody>
          </table>
        </div>
        <details v-if="report.chromRows.length">
          <summary>{{ l('按染色体查看可比位点', 'Comparable sites by chromosome') }}</summary>
          <div class="scroll" tabindex="0">
            <table class="table num-table">
              <thead><tr><th scope="col" v-for="label in report.cols" :key="label">{{ label }}</th></tr></thead>
              <tbody><tr v-for="[chrom, ...values] in report.chromRows" :key="chrom">
                <th scope="row">{{ chrom }}</th><td v-for="(n, i) in values" :key="i">{{ n }}</td>
              </tr></tbody>
            </table>
          </div>
        </details>
        <small v-for="note in report.notes" :key="note">{{ note }}</small>
        <small role="alert" v-if="pdfError">{{ l('导出失败，请重试。', 'Export failed. Please retry.') }}</small>
        <small class="muted">{{ l('PDF 仅含汇总，无文件名或个人位点。请妥善保管，清空本页不会删除已保存的副本。', 'The PDF contains summaries only, without filenames or personal markers. Protect saved copies. Clearing does not delete them.') }}</small>
      </article>
      <section class="card stack" v-if="previewed" id="chip-checked">
        <h2 class="row wrap"><ShieldCheck :size="19" />{{ l('芯片预检', 'Chip review') }}
          <span class="tag">{{ verified[0].assembly }}</span>
        </h2>
        <div class="source-grid">
          <div v-for="(s,i) in verified" :key="i" class="source stack">
            <h3>{{ i ? 'B' : 'A' }} · {{ formats[s.format] }}</h3>
            <span>{{ sourceName(s, en) }} · {{ s.assembly_in_header ? l('文件头标明版本', 'Build in header') : l('版本由用户指定', 'User-specified build') }}</span>
            <div class="metrics">
              <div><span>{{ l('读取记录','Records') }}</span><strong>{{ fmt(s.records) }}</strong></div>
              <div><span>{{ l('实测候选','Eligible calls') }}</span><strong>{{ fmt(s.eligible) }}</strong></div>
            </div>
            <dl>
              <div><dt>{{ l('推算','Imputed') }}</dt><dd>{{ fmt(s.imputed) }}</dd></div>
              <div><dt>{{ l('来源不明','Unknown origin') }}</dt><dd>{{ fmt(s.unconfirmed) }}</dd></div>
              <div><dt>{{ l('缺失','Missing') }}</dt><dd>{{ fmt(s.missing) }}</dd></div>
              <div><dt>{{ l('重复行','Duplicate rows') }}</dt><dd>{{ fmt(s.duplicates) }}</dd></div>
              <div><dt>{{ l('不支持','Unsupported') }}</dt><dd>{{ fmt(s.unsupported) }}</dd></div>
            </dl>
          </div>
        </div>
        <div v-if="!eligible" class="tip" role="alert">{{ guidance }}</div>
        <small class="muted">{{ l('预检仅在本次会话使用，不能核实样本身份或实测声明。', 'The review lasts for this session only. It cannot verify identity or declarations about direct calls.') }}</small>
      </section>
    </div>
    <ChipMarkers v-if="markerInput" :chip="markerInput" :minor="minor" />
    <PathPicker v-if="picker !== undefined" :multiple="false" :filter-ext="['txt','tsv','gz','zip']"
      :allowed-suffixes="['txt','tsv','txt.gz','tsv.gz','zip']" allow-local-paths
      :title="l('选择本机或 NAS 上的芯片原始文件', 'Choose a raw chip file on this device or NAS')"
      @pick="pick" @close="picker = undefined"/>
  </section>
</template>
<style scoped>
.chip-session { min-width: 0; }
h2 { font-size: 17px; }
h3 { font-size: 15px; }
.num { display: grid; place-items: center; border-radius: 50%; width: 28px; height: 28px; color: var(--primary); background: var(--primary-soft); }
.source-grid, .columns, .metrics, dl { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(100%, 345px), 1fr)); gap: 14px; }
.columns { grid-template-columns: repeat(auto-fit, minmax(min(100%, 160px), 1fr)); }
.source { min-width: 0; background: var(--card-2); border-radius: var(--radius-sm); border: 1px solid var(--border); padding: 14px; }
.source label:not(.check) { display: grid; gap: 4px; }
.btn { white-space: normal; min-height: 36px; height: auto; max-width: 100%; }
label, select, .controls, .feedback { min-width: 0; }
.pair { flex-wrap: wrap; }
.pair select { width: auto; max-width: 100%; }
.source select { width: 100%; text-overflow: ellipsis; }
.file { min-height: 48px; border: 1px dashed var(--primary); background: var(--primary-soft); color: var(--primary); }
.file span { overflow-wrap: anywhere; }
.file svg { flex-shrink: 0; }
.tip { color: var(--warning); background: var(--warning-soft); padding: 10px 12px; border-radius: var(--radius-sm); }
.check { cursor: pointer; display: flex; align-items: flex-start; gap: 8px; }
input { accent-color: var(--primary); margin: 4px 0 0; flex-shrink: 0; }
fieldset { min-width: 0; border: 0; padding: 0; margin: 0; }
legend { padding: 0 0 6px; }
.controls { border-top: 1px solid var(--border); padding-top: 12px; }
.checkpoint { display: grid; gap: 6px; border-top: 1px solid var(--border); padding-top: 12px; }
.checkpoint .btn { justify-self: start; }
.feedback { scroll-margin-top: 90px; }
.feedback:empty { display: none; }
.feedback:focus-visible { outline: 2px solid var(--primary); border-radius: var(--radius); }
.scroll { overflow: auto; }
.num-table { font-variant-numeric: tabular-nums; }
th, td { white-space: nowrap; }
.metrics { grid-template-columns: repeat(auto-fit, minmax(min(100%, 145px), 1fr)); gap: 8px; }
.metrics div { padding: 12px; color: var(--text-2); border: 1px solid var(--border); background: var(--card); border-radius: var(--radius-sm); font-size: 13px; }
.metrics strong { display: block; font-size: 21px; font-variant-numeric: tabular-nums; color: var(--text); }
.metrics div:first-child { background: var(--primary-soft); border-color: transparent; }
.metrics div:first-child strong { color: var(--primary); }
dl { grid-template-columns: repeat(auto-fit, minmax(min(100%, 140px), 1fr)); gap: 6px 18px; margin: 0; }
dl div { display: flex; gap: 6px; justify-content: space-between; border-bottom: 1px solid var(--border); padding-bottom: 4px; }
dt { color: var(--text-2); }
dd { margin: 0; font-variant-numeric: tabular-nums; }
summary { color: var(--primary); cursor: pointer; }
.tip b { display: block; }
@media (max-width: 500px) {
  .controls .btn, .pair, .pair select { width: 100%; }
  .num-table th { white-space: normal; overflow-wrap: anywhere; min-width: 50px; }
  .num-table th, .num-table td { padding: 8px 4px; }
}
</style>
