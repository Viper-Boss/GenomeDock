<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { computed, nextTick, onMounted, onUnmounted, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRoute } from 'vue-router'
import { Activity, Check, Play, Telescope } from 'lucide-vue-next'
import { api, errorText } from '../api/client'
import { useLive } from '../stores/live'
import type { FileRecord, FileDetail, ReferenceRecord, WorkflowRecord, Job } from '../api/types'
import { bytes, dateTime } from '../utils/format'
import { prepareStudio } from '../components/studio/atlas'
import GenomeReport from '../components/GenomeReport.vue'
import RealignReport from '../components/RealignReport.vue'
import GenomeBrowser from '../components/GenomeBrowser.vue'

interface Plan {
  steps: string[]
  bytes: number
  checkpoint_bytes: number
  available: number | null
  reference_id: string | null
  resources?: { estimated_mib: number; threads: number }
}
const route = useRoute(),
  live = useLive(),
  { locale } = useI18n()
const l = (a: string, b: string) => (locale.value === 'en' ? b : a)
const stepNames: Record<string, [string, string]> = {
  quickcheck: ['结构检查', 'Quickcheck'],
  index: ['建立索引', 'Index'],
  realign: ['重新比对 + CSI', 'Realign + CSI'],
  flagstat: ['比对概况', 'Mapping'],
  stats: ['深度分布', 'Depth'],
  coverage: ['覆盖报告', 'Coverage report'],
}
const states: Record<string, [string, string]> = {
  pending: ['等待', 'Waiting'],
  running: ['运行中', 'Running'],
  completed: ['已完成', 'Completed'],
  failed: ['失败', 'Failed'],
  cancelled: ['已取消', 'Cancelled'],
}
const step = (key: string) => l(...stepNames[key])
const state = (key: string) => l(...states[key])
const files = ref<FileRecord[]>([]),
  refs = ref<ReferenceRecord[]>([]),
  history = ref<WorkflowRecord[]>([])
const fileId = ref(''),
  source = ref(''),
  target = ref(''),
  confirmed = ref(false),
  keep = ref(false)
const detail = ref<FileDetail>(),
  error = ref(''),
  planError = ref(''),
  busy = ref(false),
  plan = ref<Plan>()
const selected = ref(''),
  jobs = ref<Job[]>([]),
  tab = ref<'qc' | 'browse'>('qc'),
  initial = ref(''),
  bounds = ref<[number, number]>()
const reportButton = ref<HTMLButtonElement>()
let returnPoint: HTMLElement | null = null
const alignments = computed(() => files.value.filter((f) => ['bam', 'cram'].includes(f.format) && f.exists))
const vcfs = computed(() => files.value.filter((f) => f.format === 'vcf_gz' && f.bgzf && f.exists))
const runs = computed(() => history.value.filter((w) => w.input_file_id === fileId.value))
const wf = computed(() => runs.value.find((w) => w.id === selected.value))
const active = computed(() => runs.value.some((w) => ['running', 'pending'].includes(w.state)))
const realigned = computed(() => jobs.value.find((j) => j.kind === 'realign'))
const output = ref<FileRecord>()
const payload = computed(() => ({
  template_id: 'genome_qc',
  file_id: fileId.value,
  reference_id: source.value || null,
  target_reference_id: target.value || null,
  resumable: !!target.value && keep.value,
  confirm_realign: confirmed.value,
}))
let ticket = 0,
  previewId = 0,
  reportId = 0,
  historyId = 0
let poll: number | undefined
function fail(e: unknown) {
  error.value = errorText(e, locale.value)
}
async function loadHistory() {
  const id = ++historyId
  try {
    const list = await api.get<WorkflowRecord[]>('/api/v1/workflows')
    if (id !== historyId) return
    history.value = list.filter((w) => w.template_id === 'genome_qc')
    if (!wf.value) selected.value = runs.value[0]?.id || ''
  } catch (e) {
    fail(e)
  }
}
async function importList() {
  const list: FileRecord[] = []
  for (let page = 1; page <= 100; page++) {
    const data = await api.get<{ items: FileRecord[]; total: number }>('/api/v1/files?page_size=200&page=' + page)
    list.push(...data.items)
    if (!data.items.length || list.length >= data.total) break
  }
  files.value = list
}
onMounted(async () => {
  try {
    const [all] = await Promise.all([
      api.get<ReferenceRecord[]>('/api/v1/references'),
      importList(),
      loadHistory(),
    ])
    refs.value = all.filter((r) => r.validation_status === 'verified')
    const chosen = history.value.find((w) => w.id === route.query.run)
    fileId.value =
      chosen?.input_file_id ||
      alignments.value.find((f) => f.id === route.query.file)?.id ||
      alignments.value[0]?.id ||
      ''
    if (chosen) selected.value = chosen.id
    poll = window.setInterval(() => {
      if (active.value) loadHistory()
    }, 4000)
  } catch (e) {
    fail(e)
  }
})
onUnmounted(() => {
  clearInterval(poll)
  ticket++
  previewId++
  reportId++
  historyId++
})
watch(() => live.workflowsTick, loadHistory)
watch(fileId, async (id) => {
  const n = ++ticket
  tab.value = 'qc'
  initial.value = ''
  bounds.value = undefined
  returnPoint = null
  source.value = ''
  target.value = ''
  keep.value = false
  detail.value = undefined
  plan.value = undefined
  error.value = ''
  planError.value = ''
  if (!wf.value) selected.value = runs.value[0]?.id || ''
  if (!id) return
  try {
    const d = await api.get<FileDetail>('/api/v1/files/' + id)
    if (n !== ticket) return
    const exact = d.matches.filter((m) => m.report.status === 'exact' && m.report.md5_verified)
    source.value = d.file.reference_id || (exact.length === 1 ? exact[0].reference_id : '')
    detail.value = d
  } catch (e) {
    if (n === ticket) fail(e)
  }
})
watch(source, () => {
  if (source.value === target.value) target.value = ''
})
watch(target, () => {
  keep.value = false
})
watch([source, target, detail, keep, active], async () => {
  confirmed.value = false
  plan.value = undefined
  planError.value = ''
  const n = ++previewId
  if (!detail.value || active.value) return
  try {
    const p = await api.post<Plan>('/api/v1/workflows/genome/preview', payload.value)
    if (n === previewId) {
      if (!source.value && p.reference_id) source.value = p.reference_id
      plan.value = p
    }
  } catch (e) {
    if (n === previewId) planError.value = errorText(e, locale.value)
  }
})
watch([() => wf.value?.id, () => wf.value?.state], async () => {
  const n = ++reportId
  if (initial.value) backToReport()
  const record = wf.value
  jobs.value = []
  output.value = undefined
  if (record?.state !== 'completed') return
  try {
    const results = await Promise.all(record.steps.map((s) => api.get<Job>('/api/v1/jobs/' + s.job_id)))
    const out = results.find((j) => j.kind === 'realign')?.result?.output_file_id
    const data = out ? await api.get<FileDetail>('/api/v1/files/' + out).catch(() => null) : null
    if (n !== reportId) return
    jobs.value = results
    output.value = data?.file
    if (out) await importList()
  } catch (e) {
    if (n === reportId) fail(e)
  }
})
async function run(action = '') {
  if (busy.value) return
  busy.value = true
  error.value = ''
  try {
    const result = action
      ? await api.post<WorkflowRecord>('/api/v1/workflows/' + selected.value + '/' + action)
      : await api.post<WorkflowRecord>('/api/v1/workflows', payload.value)
    target.value = ''
    keep.value = false
    confirmed.value = false
    await loadHistory()
    selected.value = result.id
  } catch (e) {
    fail(e)
  } finally {
    busy.value = false
  }
}
function browse(name = '', range?: [number, number]) {
  returnPoint = name && document.activeElement instanceof HTMLElement ? document.activeElement : null
  bounds.value = range
  initial.value = name
  tab.value = 'browse'
  if (name) nextTick(() => reportButton.value?.focus())
}
function backToReport() {
  const origin = returnPoint
  returnPoint = null
  initial.value = ''
  bounds.value = undefined
  tab.value = 'qc'
  if (origin) nextTick(() => (origin.isConnected ? origin : reportButton.value)?.focus())
}
</script>
<template>
  <div class="page stack workspace">
    <header class="page-head">
      <div>
        <h1>
          {{ l('基因组工作台', 'Genome workspace') }} <span class="tag gray">{{ l('实验预览', 'Preview') }}</span>
        </h1>
        <p>
          {{
            l(
              '在本地检查全文件质量，或按坐标查看比对和变异。',
              'Check whole-file quality or inspect local alignments and variants by coordinate.',
            )
          }}
        </p>
      </div>
      <router-link class="btn" to="/files?import=1">＋ {{ l('登记文件', 'Register file') }}</router-link>
    </header>
    <div class="notice" role="alert" v-if="error">{{ error }}</div>
    <section class="card stack">
      <div class="fields">
        <label
          >{{ l('比对文件', 'Alignment')
          }}<select v-model="fileId" class="select" id="wgs-file">
            <option value="" disabled>{{ l('请登记 BAM 或 CRAM', 'Register a BAM or CRAM') }}</option>
            <option v-for="f in alignments" :key="f.id" :value="f.id">
              {{ f.display_name }} · {{ bytes(f.byte_size) }}
            </option>
          </select></label
        >
        <label
          >{{ l('源参考基因组', 'Source reference')
          }}<select v-model="source" id="wgs-source" class="select">
            <option value="">{{ l('自动匹配 · BAM 仅质控可留空', 'Auto-match · optional for BAM QC') }}</option>
            <option v-for="r in refs" :key="r.id" :value="r.id">{{ r.name }}</option>
          </select></label
        >
      </div>
      <div class="row wrap" v-if="detail">
        <span class="tag">{{ detail.file.format.toUpperCase() }}</span>
        <span class="muted small"
          >{{ detail.file.header?.sequences.length }} {{ l('条参考序列', 'reference sequences') }}</span
        >
        <span
          class="tag ok"
          v-if="
            source &&
            detail.matches.some(
              (m) => m.reference_id === source && m.report.md5_verified && m.report.status === 'exact',
            )
          "
          >M5 ✓</span
        >
        <span class="spacer" /><router-link class="small" to="/references"
          >{{ l('管理参考库', 'Manage references') }} →</router-link
        >
      </div>
      <div class="notice" v-else-if="!fileId">
        {{
          l(
            '请先登记本机或 NAS 上的 BAM / CRAM，原件只读。',
            'Register a local or NAS BAM / CRAM first. Originals stay read-only.',
          )
        }}
      </div>
    </section>
    <template v-if="detail">
      <nav class="row wrap">
        <button ref="reportButton" data-test="qc-back" class="btn" :class="{ primary: tab === 'qc' }" @click="backToReport">
          <Activity :size="16" />{{ initial ? l('返回质控报告', 'Back to QC report') : l('一键分析与质控', 'Run & report') }}
        </button>
        <button class="btn" :class="{ primary: tab === 'browse' }" @click="browse()">
          <Telescope :size="16" />{{ l('浏览区间', 'Browse region') }}
        </button>
      </nav>
      <GenomeBrowser
        v-if="tab === 'browse'"
        :key="fileId + (initial ? output?.id : '')"
        :initial="initial"
        :bounds="bounds"
        :file="initial && output ? output : detail.file"
        :reference="(initial && output ? realigned?.params?.target_reference_id : source) || ''"
        :vcfs="vcfs"
      />
      <template v-else>
        <section class="card stack" v-if="!active">
          <div class="row wrap">
            <strong>{{ l('分析方案', 'Analysis plan') }}</strong>
            <select id="wgs-target" class="select" v-model="target" :aria-label="l('分析方案', 'Analysis plan')">
              <option value="">{{ l('原文件质控 · 不重新比对', 'QC only · original file') }}</option>
              <option v-for="r in refs.filter((r) => r.id !== source)" :key="r.id" :value="r.id">
                {{ l('重新比对并质控 → ', 'Realign and check → ') }}{{ r.name }}
              </option>
            </select>
          </div>
          <template v-if="target">
            <div class="notice small">
              {{
                l(
                  '仅适合单样本 DNA 短读段。会另存 BAM 和 CSI，原读组会合并，旧标签和重复标记不会保留，无法恢复已丢失信息。请重新标记重复。全基因组可能耗时数小时。',
                  'Single-sample DNA short reads only. Creates BAM + CSI. Groups merge, tags and duplicate flags are lost. Mark duplicates again. Lost reads cannot be recovered. May take hours.',
                )
              }}
            </div>
            <label class="row"
              ><input type="checkbox" v-model="keep" />{{
                l(
                  '保留私密断点，取消或失败后可恢复，未额外加密',
                  'Keep private checkpoints after cancellation/failure, without extra encryption',
                )
              }}</label
            >
          </template>
          <div v-if="planError" role="alert" class="notice">{{ planError }}</div>
          <template v-if="plan">
            <div class="row wrap">
              <span class="chip" v-for="(s, i) in plan.steps" :key="s">{{ i + 1 }} · {{ step(s) }}</span>
            </div>
            <div class="small muted">
              {{ l('预计新增磁盘占用', 'Estimated extra storage') }} ≈ {{ bytes(plan.bytes) }} ·
              {{ l('输出盘可用', 'Available') }} {{ plan.available === null ? '—' : bytes(plan.available) }}
              <span v-if="plan.resources">
                · {{ plan.resources.threads }} {{ l('工作线程', 'workers') }} · ≈
                {{ plan.resources.estimated_mib.toLocaleString() }} MiB</span
              >
              <span v-if="plan.checkpoint_bytes">
                · {{ l('应用目录另需', 'Extra app storage') }} {{ bytes(plan.checkpoint_bytes) }}</span
              >
            </div>
            <div class="row wrap">
              <span class="small muted">{{
                l(
                  '扫描全文件数次。索引缺失时在源文件旁创建，报告存入本地任务历史。',
                  'Multiple full scans. Missing indexes are created beside the input. Reports stay in local history.',
                )
              }}</span>
              <span class="spacer" />
              <label v-if="target" class="row"
                ><input type="checkbox" v-model="confirmed" />{{ l('确认重新比对', 'Confirm realignment') }}</label
              >
              <button id="wgs-run" class="btn primary" :disabled="busy || (!!target && !confirmed)" @click="run()">
                <Play :size="16" />{{ l('开始分析', 'Start analysis') }}
              </button>
            </div>
          </template>
        </section>
        <section class="card stack" v-if="wf">
          <div class="row wrap">
            <strong>{{ l('分析记录', 'Analysis history') }}</strong
            ><select v-model="selected" class="select" :aria-label="l('记录', 'Run')">
              <option v-for="r in runs" :key="r.id" :value="r.id">
                {{ dateTime(r.created_at, locale) }} · {{ state(r.state) }}
              </option>
            </select>
            <span class="spacer" />
            <button
              class="btn sm danger"
              v-if="['running', 'pending'].includes(wf.state)"
              @click="run('cancel')"
              :disabled="busy"
            >
              {{ l('取消', 'Cancel') }}
            </button>
            <button
              v-if="['failed', 'cancelled'].includes(wf.state)"
              class="btn sm"
              @click="run('resume')"
              :disabled="busy || active"
            >
              {{ l('从未完成步骤继续', 'Resume unfinished steps') }}
            </button>
          </div>
          <div class="row wrap">
            <template v-for="s in wf.steps" :key="s.id">
              <router-link v-if="s.job_id" :to="'/jobs?id=' + s.job_id" class="chip" :class="s.state"
                ><Check v-if="s.state === 'completed'" :size="14" />{{ step(s.tool_id) }} ·
                {{ state(s.state) }}</router-link
              >
              <span v-else class="chip" :class="s.state">{{ step(s.tool_id) }} · {{ state(s.state) }}</span>
            </template>
          </div>
          <div v-if="wf.error_message" class="notice">{{ wf.error_message }}</div>
        </section>
      </template>
      <!-- Retain local selection while browsing. A run/file change drops the scan. -->
      <div v-if="jobs.length" v-show="tab === 'qc'" class="stack">
          <div v-if="output" class="row wrap small">
            {{ l('报告对应新文件', 'Report for new alignment') }} · {{ output.display_name
            }}<button
              v-if="output.header?.sequences.length"
              class="btn sm"
              @click="browse(output.header.sequences[0].name)"
            >
              {{ l('浏览新 BAM', 'Browse new BAM') }}
            </button>
          </div>
          <div class="notice" v-else-if="realigned">
            {{ l('新 BAM 不再可用，仍可查看历史统计。', 'New BAM unavailable. Showing archived statistics.') }}
          </div>
          <div class="row wrap" v-if="wf && wf.state === 'completed'">
            <button id="studio-view" class="btn" type="button" @click="prepareStudio(wf.id); $router.push('/studio')">
              {{ l('在 3D 染色体中查看本次质控', 'View this QC report in 3D') }} →
            </button>
          </div>
          <GenomeReport
            :key="[selected, live.filesTick, live.refsTick, live.connected].join(':')"
            :jobs="jobs"
            :vcfs="vcfs"
            :file="realigned ? (output?.id ?? '') : detail.file.id"
            :reference="(realigned ? realigned.params?.target_reference_id : source) || ''"
            @browse="
              (name, range) => {
                if (!realigned || output) browse(name, range)
              }
            " /><RealignReport v-if="realigned?.result?.quality" :result="realigned.result"
        />
      </div>
    </template>
  </div>
</template>
<style scoped>
.workspace {
  width: 100%;
  max-width: 1360px;
  box-sizing: border-box;
  margin: 0 auto;
  overflow-wrap: anywhere;
}
.workspace > * {
  min-width: 0;
}
.fields {
  display: grid;
  grid-template-columns: minmax(0, 1fr) minmax(0, 1fr);
  gap: 16px;
}
.fields label {
  display: grid;
  gap: 6px;
  font-size: 13px;
}
select.select {
  min-width: 0;
  max-width: 100%;
  width: auto;
}
.fields select.select {
  width: 100%;
}
.chip {
  font-size: 13px;
  display: inline-flex;
  align-items: center;
  gap: 5px;
  border-radius: 8px;
  padding: 6px 10px;
  background: var(--bg);
  border: 1px solid var(--border);
  color: var(--text-2);
}
.chip.completed {
  color: var(--success, #169879);
}
.chip.running {
  color: var(--primary);
  border-color: var(--primary);
}
.chip.failed {
  color: var(--danger);
}
@media (max-width: 720px) {
  .fields {
    grid-template-columns: minmax(0, 1fr);
  }
  .page-head {
    flex-wrap: wrap;
  }
}
</style>
