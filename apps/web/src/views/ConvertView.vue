<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { computed, defineAsyncComponent, onMounted, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRoute, useRouter } from 'vue-router'
import { ArrowLeftRight, CircleAlert, FileArchive, FolderArchive, FolderOpen, Play, ShieldCheck } from 'lucide-vue-next'
import ReadPack from '../components/ReadPack.vue'
import InstrumentPack from '../components/InstrumentPack.vue'
import PathPicker from '../components/PathPicker.vue'
import FormatTag from '../components/FormatTag.vue'
import { api, errorText, requestId } from '../api/client'
import { searchError, useFileSearch } from '../api/fileSearch'
import type { FileDetail, FileRecord, Job, JobKind, ReferenceRecord } from '../api/types'
import { useApp } from '../stores/app'
import { bytes } from '../utils/format'

const PortableCheck = defineAsyncComponent(() => import('../components/PortableCheck.vue'))
const { t, locale } = useI18n()
const route = useRoute()
const router = useRouter()
const app = useApp()

interface KindDef { kind: JobKind; inputs: string[]; ref: 'required' | 'cram' | 'none'; outputs: string }
const KINDS: KindDef[] = [
  { kind: 'cram_to_bam', inputs: ['cram'], ref: 'required', outputs: '.bam + .bai' },
  { kind: 'bam_to_cram', inputs: ['bam', 'sam'], ref: 'required', outputs: '.cram + .crai' },
  { kind: 'realign', inputs: ['bam','cram'], ref:'required', outputs: '.realigned.bam + .csi' },
  { kind: 'to_fastq', inputs: ['bam', 'cram', 'sam'], ref: 'cram', outputs: '_R1 / _R2 / _singleton / _other .fastq.gz' },
  { kind: 'bam_to_sam', inputs: ['bam', 'cram'], ref: 'cram', outputs: '.sam' },
  { kind: 'sam_to_bam', inputs: ['sam'], ref: 'none', outputs: '.bam (+ .bai)' },
  { kind: 'vcf_bgzip', inputs: ['vcf', 'vcf_gz'], ref: 'none', outputs: '.vcf.gz + .tbi' },
  { kind: 'index', inputs: ['bam', 'cram', 'vcf_gz', 'fasta', 'fasta_gz'], ref: 'none', outputs: '.bai / .csi / .crai / .tbi / .fai' },
]

const packing = computed(() => {
  const mode = route.query.kind
  return mode === 'reads_pack' || (Array.isArray(mode) && mode.includes('reads_pack'))
})
const instrument = computed(() => route.query.kind === 'instrument_zip')
const checking = computed(() => route.query.kind === 'pack_verify')
const converting = computed(() => !packing.value && !instrument.value && !checking.value)
function checkCreated(job: Job) {
  if (checking.value && job.kind === 'pack_verify' && /^[a-zA-Z0-9_-]{1,128}$/.test(job.id)) {
    void router.push({ path: '/jobs', query: { group: 'archive', id: job.id } })
  }
}
const packFile = computed(() => typeof route.query.file === 'string' ? route.query.file : '')
// Preserve the difference between a missing and a malformed parameter.
// A repeated, null or empty mate must never become a single-file prefill.
const readSelection = computed(() => {
  const { file, mate } = route.query
  if (Array.isArray(route.query.kind)) return { file: '', mate: '', key: 'invalid' }
  const param = (value: unknown) => value === undefined ? undefined : typeof value === 'string' ? value : ''
  return { file: param(file), mate: param(mate), key: JSON.stringify({ file, mate }) }
})
const kind = ref<JobKind>(KINDS.find(k => k.kind === route.query.kind)?.kind ?? 'cram_to_bam')
const def = computed(() => KINDS.find((k) => k.kind === kind.value) ?? KINDS[0])
const files = ref<FileRecord[]>([])
const filesTotal = ref(0)
const fileSearch = ref('')
const refs = ref<ReferenceRecord[]>([])
watch(()=>route.query.kind,v=>{if(typeof v==='string' && KINDS.some(k=>k.kind===v))kind.value=v as JobKind})
const fileId = ref<string>(converting.value ? packFile.value : '')
const referenceId = ref('')
const realign = computed(() => kind.value === 'realign')
const targetId = ref('')
const consent = ref(false)
const engineReady = computed(() => app.about?.engines.minimap2?.ok && app.about.engines.minimap2.version === '2.31-r1302')
const sourceId = computed(() => referenceId.value || file.value?.reference_id)
const target = computed(() => refs.value.find(r => r.id === targetId.value && r.id !== sourceId.value))
const outDir = ref('')
const outName = ref('')
const threads = ref(0)
const resumable = ref(false)
const keepShards = ref(false)
const checkpointBytes = computed(() => (file.value?.byte_size ?? 0) * (file.value?.format === 'cram' ? 4 : 2))
const canResume = computed(() => ['cram_to_bam','bam_to_cram'].includes(kind.value) && file.value?.sort_order === 'coordinate' && file.value.format !== 'sam')
const createIndex = ref(true)
const quickcheckAfter = ref(true)
const detail = ref<FileDetail | null>(null)
const busy = ref(false)
const error = ref('')
const picking = ref(false)
const beginSearch = useFileSearch(fileSearch)

async function loadFiles() {
  const { list, signal } = beginSearch()
  try {
    const f = await list({ page_size: 200 })
    if (signal.aborted) return
    files.value = f.items
    filesTotal.value = f.total
  } catch {
    if (!signal.aborted) app.toast(searchError(locale.value), 'err')
  }
}

async function loadConversion() {
  try {
    const [, r] = await Promise.all([loadFiles(), api.get<ReferenceRecord[]>('/api/v1/references')])
    refs.value = r.filter((x) => x.validation_status === 'verified')
  } catch (e) {
    app.fail(e)
  }
}
onMounted(() => { if (converting.value) loadConversion() })
watch(converting, active => { if (active) loadConversion() })

const eligible = computed(() => files.value.filter((f) => def.value.inputs.includes(f.format)))
const file = computed(() => files.value.find((f) => f.id === fileId.value))
const estimate = computed(() => {
  if (realign.value) return (file.value?.byte_size ?? 0) * (file.value?.format === 'cram' ? 15 : 7)
    + (refs.value.find(r => r.id === sourceId.value)?.total_bytes ?? 0) + (target.value?.total_bytes ?? 0) * (keepShards.value ? 5 : 1) + 128 * 1024 ** 2
  const factor: Record<string, number> = { cram_to_bam: 3, bam_to_cram: 0.8, to_fastq: file.value?.format === 'cram' ? 5 : 2 }
  return (file.value?.byte_size || 0) * (factor[kind.value] || 0)
})
const needsRef = computed(() => def.value.ref === 'required' || (def.value.ref === 'cram' && file.value?.format === 'cram'))
const match = computed(() => detail.value?.matches.find((m) => m.reference_id === (referenceId.value || file.value?.reference_id)))

watch([sourceId, fileId, kind], () => { targetId.value = ''; consent.value = false })
watch([targetId, keepShards, threads], () => { consent.value = false })
watch([fileId, kind], () => { keepShards.value = false })
watch(kind, () => {
  if (file.value && !def.value.inputs.includes(file.value.format)) fileId.value = ''
  error.value = ''
  router.replace({ query: { ...route.query, kind: kind.value } })
})
watch(fileId, async (id) => {
  referenceId.value = ''
  detail.value = null
  error.value = ''
  if (!id) return
  try {
    const info = await api.get<FileDetail>(`/api/v1/files/${id}`)
    if (id === fileId.value) detail.value = info
  } catch (e) {
    app.fail(e)
  }
}, { immediate: true })

const ready = computed(() => file.value && !busy.value && (!realign.value || (
  file.value.exists && target.value && match.value?.report.status === 'exact' && match.value.report.md5_verified && engineReady.value && consent.value
)))
const step = computed(() => (!file.value ? 1 : needsRef.value && (!sourceId.value || (realign.value && !target.value)) ? 2 : 3))

async function start() {
  if (!ready.value) return
  busy.value = true
  error.value = ''
  try {
    const j = await api.post<Job>('/api/v1/jobs', {
      kind: kind.value,
      file_id: fileId.value,
      reference_id: (realign.value ? sourceId.value : referenceId.value) || null,
      ...(realign.value ? { target_reference_id:targetId.value } : {}),
      output_dir: outDir.value.trim() || null,
      output_name: outName.value.trim() || null,
      threads: threads.value || null,
      resumable: realign.value ? keepShards.value : canResume.value && resumable.value,
      create_index: realign.value || createIndex.value,
      quickcheck_after: realign.value || quickcheckAfter.value,
      client_request_id: requestId(),
    })
    app.toast(t('convert.started'), 'ok')
    router.push(`/jobs?id=${j.id}`)
  } catch (e) {
    error.value = errorText(e, locale.value)
  } finally {
    busy.value = false
  }
}
</script>

<template>
  <div class="page">
    <div class="page-head">
      <div><h1>{{ t('convert.title') }}</h1><p v-if="converting">{{ t('convert.subtitle') }}</p></div>
      <span class="spacer" />
      <div class="convert-switch" role="group" :aria-label="t('convert.title')">
        <button class="btn" :aria-pressed="converting" @click="!converting && router.push({ path: '/convert', query: { kind } })">
          <ArrowLeftRight :size="16" />{{ locale === 'en' ? 'Convert & index' : '转换与索引' }}
        </button>
        <button class="btn pack-entry" :aria-pressed="packing" @click="!packing && router.push({ path: '/convert', query: { kind: 'reads_pack' } })">
          <FileArchive :size="16" />{{ locale === 'en' ? 'Pack FASTQ reads' : 'FASTQ 归档与压缩' }}
        </button>
        <button class="btn instrument-entry" :aria-pressed="instrument" @click="!instrument && router.push({ path: '/convert', query: { kind: 'instrument_zip' } })">
          <FolderArchive :size="16" />{{ locale === 'en' ? 'Instrument files' : '仪器目录归档' }}
        </button>
        <button class="btn check-entry" :aria-pressed="checking" @click="!checking && router.push({ path: '/convert', query: { kind: 'pack_verify' } })">
          <ShieldCheck :size="16" />{{ locale === 'en' ? 'Verify from list' : '用清单复查' }}
        </button>
      </div>
    </div>

    <PortableCheck v-if="checking" @created="checkCreated" />
    <KeepAlive :max="1">
      <ReadPack v-if="packing" :key="readSelection.key" :initial-file="readSelection.file" :initial-mate="readSelection.mate" />
    </KeepAlive>
    <InstrumentPack v-if="instrument" />
    <template v-if="converting">
    <div class="steps card">
      <div v-for="(s, i) in [t('convert.step1'), t('convert.step2'), t('convert.step3'), t('convert.step4')]" :key="i" class="step" :class="{ on: step >= i + 1 }">
        <span class="n">{{ i + 1 }}</span>{{ s }}
      </div>
    </div>

    <div class="kinds">
      <button v-for="k in KINDS" :key="k.kind" class="card kind" :class="{ active: kind === k.kind }" @click="kind = k.kind">
        <ArrowLeftRight :size="18" /><b>{{ t('kinds.' + k.kind) }}</b>
      </button>
    </div>

    <div class="cols">
      <section class="card stack">
        <div class="field">
          <label>{{ t('convert.input') }}</label>
          <form class="row" @submit.prevent="loadFiles">
            <input v-model="fileSearch" autocomplete="off" spellcheck="false" class="input" style="flex: 1" :placeholder="t('common.search')" :aria-label="t('common.search')" />
            <button class="btn sm" type="submit">{{ t('common.search') }}</button>
          </form>
          <select v-model="fileId" class="select">
            <option value="">{{ t('convert.chooseFile') }}</option>
            <option v-for="f in eligible" :key="f.id" :value="f.id">{{ f.display_name }} · {{ bytes(f.byte_size) }}</option>
          </select>
          <span v-if="filesTotal > files.length" class="hint">{{ t('vcf.listLimit') }}</span>
          <span v-if="!eligible.length" class="hint">{{ t('convert.needsFormat') }}: {{ def.inputs.join(', ') }} — <router-link to="/files?import=1">{{ t('files.import') }}</router-link></span>
        </div>

        <div v-if="needsRef" class="field">
          <label>{{ realign ? (locale === 'en' ? 'Original reference FASTA' : '原始参考 FASTA') : t('convert.reference') }}</label>
          <select v-model="referenceId" class="select">
            <option value="">{{ t('convert.refAuto') }}{{ file?.reference_id ? ` (${refs.find((r) => r.id === file?.reference_id)?.name ?? ''})` : ' — ' + t('common.none') }}</option>
            <option v-for="r in refs" :key="r.id" :value="r.id">{{ r.name }}</option>
          </select>
          <span class="hint">{{ t('convert.requiresRef') }}</span>
          <div v-if="match && match.report.status !== 'exact'" class="notice err small"><CircleAlert :size="16" />{{ t('convert.refMismatchTip') }}</div>
          <div v-else-if="match && !match.report.md5_verified" class="notice warn small">{{ t('refs.nameOnly') }} · {{ locale === 'en' ? 'Confirm the original reference before encoding.' : '请先核实测序方使用的原始参考版本。' }}</div>
          <div v-else-if="match" class="notice ok small">{{ t('refs.exact') }} · {{ match.report.md5_verified ? t('refs.md5Verified') : t('refs.nameOnly') }}</div>
        </div>

        <div v-if="realign" class="field realign">
          <label for="realign-target">{{ locale === 'en' ? 'Target reference FASTA' : '目标参考 FASTA' }} · {{ locale === 'en' ? 'Experimental' : '实验预览' }}</label>
          <select id="realign-target" v-model="targetId" class="select" :disabled="!sourceId || busy">
            <option value="">{{ locale === 'en' ? 'Choose a different verified reference' : '请选择另一份已校验的参考基因组' }}</option>
            <option v-for="r in refs.filter(r => r.id !== sourceId)" :key="r.id" :value="r.id">{{ r.name }} · {{ r.id.slice(0,8) }}</option>
          </select>
          <div v-if="!engineReady" class="notice err small">{{ locale === 'en' ? 'Requires local Minimap2 2.31-r1302.' : '需要本机安装 Minimap2 2.31-r1302。' }}</div>
          <div v-if="!match?.report.md5_verified" class="hint">{{ locale === 'en' ? 'Each source sequence requires an exact name, length and M5.' : '每条源序列都需名称、长度和 M5 一致，缺少 M5 无法开始。' }}</div>
          <div class="notice stack small">
            <b>{{ locale === 'en' ? 'Recover reads → Minimap2 → sorted BAM + CSI' : '恢复读段 → Minimap2 重新比对 → 排序 BAM 与 CSI 索引' }}</b>
            <span>{{ locale === 'en' ? 'For one sample of short DNA reads (30–1,000 bp), single-end or complete pairs. No chain required. Missing qualities, hard clips or orphan mates stop the job.' : '适用于单样本 DNA 短读段（30–1000 bp），单端或完整双端。无需映射文件。缺质量值、硬剪切或孤立端会停止任务。' }}</span>
            <span>{{ locale === 'en' ? 'Lost bases cannot be recovered. Read groups are combined. Original tags, duplicate flags and alignments are lost. Repeat QC. Whole genomes can take hours and require substantial memory and private temporary space.' : '无法恢复已丢失的碱基。会合并读组，丢弃原有标签、重复标记和旧比对，请重新质控。全基因组可能耗时数小时，需要大量内存和私密的临时空间。' }}</span>
          </div>
        </div>

        <div class="grid2">
          <div class="field">
            <label>{{ t('convert.outDir') }}</label>
            <div class="row">
              <input v-model="outDir" class="input" style="flex: 1" :placeholder="t('convert.outDirDefault')" />
              <button class="btn icon-only" @click="picking = true"><FolderOpen :size="16" /></button>
            </div>
          </div>
          <div class="field">
            <label>{{ t('convert.outName') }}</label>
            <input v-model="outName" class="input" :placeholder="t('convert.auto')" />
          </div>
          <div class="field">
            <label>{{ realign ? (locale === 'en' ? 'Worker limit' : '工作线程上限') : t('convert.threads') }}</label>
            <select v-model.number="threads" class="select">
              <option :value="0">{{ t('convert.auto') }}</option>
              <option v-for="n in [1, 2, 4, 6, 8, 12, 16]" :key="n" :value="n">{{ n }}</option>
            </select>
          </div>
          <div v-if="realign" class="field checks">
            <label class="row"><input v-model="keepShards" data-test="save-shards" type="checkbox" />{{ locale === 'en' ? 'Save verified batches for recovery' : '保留已校验分段，允许断点恢复' }}</label>
          </div>
          <div v-else class="field checks">
            <label class="row"><input v-model="createIndex" type="checkbox" />{{ t('convert.createIndex') }}</label>
            <label v-if="canResume" class="row"><input v-model="resumable" type="checkbox" />{{ locale === 'en' ? 'Keep checkpoints (preview)' : '保留转换断点（预览）' }}</label>
            <label v-if="!canResume || !resumable" class="row"><input v-model="quickcheckAfter" type="checkbox" />{{ t('convert.quickcheckAfter') }}</label>
          </div>
        </div>

        <div v-if="['cram_to_bam','bam_to_cram','bam_to_sam','sam_to_bam'].includes(kind)" class="notice small">
          {{ locale === 'en' ? 'BAM and CRAM inputs are checked before conversion. GenomeDock rereads both files to compare read counts, order and core fields before saving. This takes extra time even when the optional output quick check is off.' : '转换前检查 BAM / CRAM 输入。保存前会重新读取原件和结果，核对读段数、顺序和核心字段。即使关闭输出快速检查，也会执行这一步，大文件需要更多时间。' }}
        </div>
        <div v-if="realign" class="stack small">
          <span class="muted">{{ locale === 'en' ? 'One realignment runs at a time. Available RAM and CPU determine workers, batch size and sort buffers. Low memory can stop a job.' : '每次运行一个重新比对任务。根据可用内存和 CPU 调整线程、批量和排序缓存，内存不足时停止。' }}</span>
          <div v-if="keepShards" class="notice warn small" role="status">
            {{ locale === 'en' ? 'Additional private storage in app data' : '应用数据目录另需约' }} {{ bytes(checkpointBytes) }}。
            {{ locale === 'en' ? 'Partial BAMs contain personal reads. They remain after cancellation or failure. Resume in Jobs to extract reads again and reuse verified alignments. Removed on success or explicit discard.' : '分段 BAM 含个人读段，取消或失败后保留。可在任务中心继续，重新提取读段后复用已校验的比对结果。成功后自动清理，也可手动清除。' }}
          </div>
        </div>
        <div v-if="file && estimate" class="notice small">
          {{ realign ? (locale === 'en' ? 'Estimated space including temporary files' : '预计空间（含临时文件）') : (locale === 'en' ? 'Approximate output' : '预计输出') }} ≈ {{ bytes(estimate) }} ·
          <span v-if="realign && keepShards">{{ locale === 'en' ? 'Extra checkpoint space in app storage' : '应用数据目录另需断点空间' }} ≈ <b data-test="shard-space">{{ bytes(file.byte_size * (file.format === 'cram' ? 4 : 2)) }}</b> · {{ locale === 'en' ? 'Add both estimates if on the same volume. The unfinished batch restarts on retry.' : '同盘时请合计两项。重试时重新计算未完成的分段。' }}</span>
          <span v-else-if="realign">{{ locale === 'en' ? 'Allow additional headroom. Originals retained. Cancelled jobs restart from the beginning.' : '请额外留出余量。保留原件，取消后需从头运行。' }}</span>
          <span v-else-if="canResume && resumable">{{ locale === 'en' ? 'Allow another output-sized copy in app storage. Slower full checks. Cancel retains sensitive local segments. Resume or discard in Jobs.' : '应用数据目录还需约一份输出的空间。全量核验较慢。取消后保留含个人数据的本地分段，可在任务中心继续或清除。' }}</span>
          <span v-else>{{ locale === 'en' ? 'Allow extra temporary space. Original retained. Cancel and restart from the beginning.' : '另需临时空间。保留原件，取消后需从头运行。' }}</span>
        </div>
        <label v-if="realign" class="row small"><input v-model="consent" data-test="confirm-realign" type="checkbox" />{{ locale === 'en' ? 'I checked the references and have space to create a new BAM.' : '我已核对源和目标参考，并预留了新建 BAM 的空间。' }}</label>
        <div v-if="error" class="notice err"><CircleAlert :size="16" />{{ error }}</div>
        <div class="row">
          <span class="small muted" v-if="detail">{{ t('convert.freeSpace') }}: {{ bytes(detail.volume_available) }}</span>
          <span class="spacer" />
          <button class="btn primary" :disabled="!ready" @click="start"><Play :size="16" />{{ t('convert.start') }}</button>
        </div>
      </section>

      <aside class="card stack">
        <div class="card-title">{{ t('kinds.' + kind) }}</div>
        <p class="muted" style="margin: 0">{{ t('kindDesc.' + kind) }}</p>
        <dl class="kv">
          <dt>{{ t('convert.needsFormat') }}</dt><dd class="row wrap"><FormatTag v-for="f in def.inputs" :key="f" :format="f" /></dd>
          <dt>{{ t('convert.expected') }}</dt><dd class="small">{{ def.outputs }}</dd>
          <dt>{{ t('convert.reference') }}</dt><dd class="small">{{ def.ref === 'none' ? t('common.none') : def.ref === 'cram' ? 'CRAM: ' + t('convert.requiresRef') : t('convert.requiresRef') }}</dd>
        </dl>
        <div v-if="realign" class="notice small">{{ locale === 'en' ? 'Only reads in the source can be recovered. The new BAM includes unmapped reads. Check the mapped count in Jobs.' : '只能恢复文件中仍保留的读段。新 BAM 包含未比对读段，请在任务中心查看比对成功数。' }}</div>
        <div v-else class="notice small">{{ t('convert.notVcfCall') }}</div>
      </aside>
    </div>
    <PathPicker v-if="picking" mode="dir" @pick="(p) => (outDir = p[0] ?? outDir)" @close="picking = false" />
    </template>
  </div>
</template>

<style scoped>
.convert-switch { display: flex; max-width: 100%; flex-wrap: wrap; gap: 5px; border-radius: 12px; border: 1px solid var(--border); padding: 4px; background: var(--card); }
.convert-switch button { flex: 1 0 auto; border-color: transparent; color: var(--primary); }
.convert-switch button[aria-pressed="true"] { background: var(--primary-soft); border-color: var(--primary); }
@media (max-width: 820px) { .convert-switch { width: 100%; } .convert-switch button { min-height: 38px; height: auto; white-space: normal; padding: 6px; } }
@media (max-width: 660px) {
  .convert-switch { display: grid; grid-template-columns: repeat(2,minmax(0,1fr)); }
  .convert-switch button { min-width: 0; font-size: 13px; line-height: 1.4; gap: 5px; overflow-wrap: anywhere; }
  .convert-switch svg { flex: none; }
}
.steps { display: flex; gap: 8px; padding: 12px 16px; flex-wrap: wrap; }
.step { display: flex; align-items: center; gap: 8px; color: var(--text-3); font-weight: 550; flex: 1; min-width: 120px; }
.step .n { width: 26px; height: 26px; border-radius: 50%; border: 2px solid var(--border-strong); display: flex; align-items: center; justify-content: center; font-size: 13px; }
.step.on { color: var(--primary); }
.step.on .n { background: var(--primary); border-color: var(--primary); color: var(--primary-ink); }
.kinds { display: grid; grid-template-columns: repeat(auto-fill, minmax(160px, 1fr)); gap: 10px; }
.kind { display: flex; align-items: center; gap: 8px; padding: 12px 14px; cursor: pointer; font: inherit; color: var(--text); text-align: left; }
.kind svg { color: var(--primary); }
.kind.active { border-color: var(--primary); background: var(--primary-soft); }
.cols { display: grid; grid-template-columns: minmax(0, 1fr) 340px; gap: 16px; align-items: start; }
.grid2 { display: grid; grid-template-columns: 1fr 1fr; gap: 12px; }
.checks { justify-content: flex-end; }
@media (max-width: 1100px) { .cols { grid-template-columns: minmax(0, 1fr); } }
@media (max-width: 640px) { .grid2 { grid-template-columns: minmax(0, 1fr); } }
</style>
