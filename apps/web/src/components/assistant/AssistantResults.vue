<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { computed, onActivated, onBeforeUnmount, onDeactivated, ref, shallowRef, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { ArrowUpRight, ChartColumn, Download, FileCheck2, RefreshCw } from 'lucide-vue-next'
import { api } from '../../api/client'
import type { Dashboard, FileRecord, Job, WorkflowRecord } from '../../api/types'
import { useApp } from '../../stores/app'
import { bytes, dateTime, num } from '../../utils/format'
import { report } from '../qcExport'
import {
  resultSummary,
  runRecord,
  safeFile,
  safeJob,
  validId,
  workspace,
  workspaceMetrics,
  type ResultKind,
  type Run,
  type Summary,
  type Workspace,
} from './results'

const props = withDefaults(defineProps<{ kind: ResultKind; jobId?: string; active?: boolean }>(), {
  active: true,
})
const emit = defineEmits<{
  inspect: [id: string]
  request: [kind: ResultKind | 'run_qc', jobId?: string]
  selected: [workflowId: string]
}>()
const app = useApp()
const { locale, t, te } = useI18n()
const en = computed(() => locale.value === 'en')
const l = (zh: string, eng: string) => (en.value ? eng : zh)
const visible = ref(true)
onDeactivated(() => {
  visible.value = false
})
onActivated(() => {
  visible.value = true
})
const enabled = computed(() => visible.value && props.active && app.auth?.authenticated === true)
const isReport = computed(() => ['chart', 'qc_report', 'pdf'].includes(props.kind))
const title = computed(
  () =>
    ({
      overview: l('工作区概览', 'Workspace overview'),
      files: l('登记文件', 'Registered files'),
      jobs: props.jobId ? l('任务详情', 'Job details') : l('近期任务', 'Recent jobs'),
      qc_report: l('全基因组综合质控', 'Whole-genome QC'),
      chart: data.value ? l('工作区记录数量', 'Workspace counts') : l('覆盖与深度', 'Coverage & depth'),
      pdf: l('PDF 报告预览', 'PDF preview'),
    })[props.kind],
)
const runs = shallowRef<Run[]>([])
const selected = ref('')
const loading = ref(false)
const error = ref(false)
const summary = shallowRef<Summary | null>(null)
const data = shallowRef<Workspace | null>(null)
const files = shallowRef<ReturnType<typeof safeFile>[]>([])
const tasks = shallowRef<ReturnType<typeof safeJob>[]>([])
const total = ref(0)
const page = ref(1)
const pageSize = 6
const saving = ref(false)
const saveError = ref(false)
const chart = ref<'bins' | 'sequences'>('bins')
const chartPage = ref(0)
const picked = ref<number | null>(null)
const current = computed(() => runs.value.find((r) => selected.value === r.id))
const qc = computed(() => summary.value && report(summary.value, en.value))
const observation = computed(() => {
  if (!summary.value || !qc.value) return ''
  const covered = summary.value.rows.reduce((n, row) => n + row.cov_bases, 0)
  const depth = qc.value.metrics[0][1]
  return l(
    '报告中的参考序列共 ' +
      num(summary.value.bases) +
      ' 个碱基，其中 ' +
      num(covered) +
      ' 个有读段覆盖。平均深度为 ' +
      depth +
      '。',
    'Reads covered ' +
      num(covered) +
      ' of ' +
      num(summary.value.bases) +
      ' reported reference bases. Mean depth was ' +
      depth +
      '.',
  )
})
const metrics = computed(() =>
  data.value ? workspaceMetrics(data.value, en.value) : (qc.value?.metrics ?? []),
)
const workspaceBars = computed(() => {
  if (!data.value || props.kind !== 'chart') return []
  const values = data.value.values
  const indexes = [0, 2, 3, 4, 5]
  const max = Math.max(1, ...indexes.map((i) => values[i]))
  return indexes.map((i) => ({
    label: metrics.value[i][0],
    count: metrics.value[i][1],
    ratio: values[i] / max,
  }))
})
const taskLabel = (kind: string | null) =>
  kind && te('kinds.' + kind) ? t('kinds.' + kind) : l('其他任务', 'Other job')
function taskState(j: ReturnType<typeof safeJob>) {
  if (j.check === 'pass') return l('结构快检通过', 'Structure check passed')
  if (j.check === 'fail') return l('结构快检未通过', 'Structure check failed')
  if (j.check === 'computed') return l('摘要已计算', 'Digest computed')
  if (j.state === 'completed' && (j.kind === 'quickcheck' || j.kind === 'sha256'))
    return l('结果未知', 'Result unknown')
  return t('jobs.state.' + j.state)
}
function switchChart(view: 'bins' | 'sequences', to = 0) {
  chart.value = view
  chartPage.value = to
  picked.value = null
}
const bars = computed(() => {
  const s = summary.value
  if (!s || !qc.value) return []
  if (chart.value === 'bins') return qc.value.bars
  const start = chartPage.value * pageSize
  const max = s.rows.reduce((m, r) => Math.max(m, r.mean_depth), 0)
  return s.rows.slice(start, start + pageSize).map((r) => ({
    label: '#' + r.name,
    count: r.mean_depth.toLocaleString(locale.value, { maximumFractionDigits: 2 }) + '×',
    ratio: max ? r.mean_depth / max : 0,
  }))
})
const annotation = computed(() => {
  const s = summary.value,
    i = picked.value
  if (!s || i === null || !bars.value[i]) return ''
  if (chart.value === 'bins') {
    const total = s.histogram!.reduce((a, b) => a + b, 0)
    const share = total ? ((s.histogram![i] * 100) / total).toFixed(2) + '%' : '—'
    return bars.value[i].label + ' · ' + l('占已观测位点 ', 'Share of observed positions ') + share
  }
  const r = s.rows[chartPage.value * pageSize + i]
  return (
    '#' +
    r.name +
    ' · ' +
    l('覆盖 ', 'Covered ') +
    num(r.cov_bases) +
    ' / ' +
    num(r.end) +
    ' bp · ' +
    r.coverage_pct.toFixed(2) +
    '%'
  )
})
let owner: AbortController | undefined
function reset(full: boolean) {
  owner?.abort()
  owner = undefined
  error.value = loading.value = saving.value = saveError.value = false
  summary.value = data.value = null
  files.value = []
  tasks.value = []
  total.value = 0
  if (full) runs.value = []
  selected.value = ''
  switchChart('bins')
}
onBeforeUnmount(() => reset(true))
async function load(id = props.jobId, n = 1, choose = false) {
  reset(!choose)
  if (!enabled.value) return
  page.value = n
  loading.value = true
  const request = new AbortController()
  owner = request
  const { signal } = request
  const get = <T,>(url: string) => api.get<T>('/api/v1/' + url, signal)
  const timer = window.setTimeout(() => {
    request.abort()
    error.value = true
    loading.value = false
  }, 30000)
  signal.addEventListener('abort', () => clearTimeout(timer), { once: true })
  try {
    if (id !== undefined && !validId(id)) throw Error()
    if (isReport.value) {
      if (!choose) {
        const list = await get<WorkflowRecord[]>('workflows')
        if (signal.aborted) return
        if (!Array.isArray(list)) throw Error()
        runs.value = list.map(runRecord).filter((w): w is Run => !!w)
      }
      if (id === undefined) {
        if (runs.value.length || props.kind === 'qc_report') return
        // A clearly labelled aggregate, never a substitute for a selected QC report.
        const snapshot = await get<Dashboard>('dashboard')
        if (!signal.aborted) data.value = workspace(snapshot)
        return
      }
      // History is capped at 50 workflows. An explicit older workflow can
      // still be retrieved directly. Never silently fall back to the newest.
      const matches = runs.value.filter((w) => w.id === id || w.steps.some((s) => s.id === id))
      if (matches.length > 1) throw Error()
      const run = matches[0] ?? runRecord(await get<WorkflowRecord>('workflows/' + id))
      if (signal.aborted) return
      if (!run || (!matches.length && run.id !== id)) throw Error()
      if (!matches.length) runs.value = [run, ...runs.value]
      selected.value = run.id
      const jobs = await Promise.all(run.steps.map((s) => get<Job>('jobs/' + s.id)))
      if (signal.aborted) return
      const verified = resultSummary(run, jobs)
      if (!verified) throw Error()
      summary.value = verified
      if (!verified.histogram) switchChart('sequences')
      // Automatic card loads must never replace a later explicit selection.
      if (choose) emit('selected', run.id)
      return
    }
    if (props.kind === 'overview') {
      const snapshot = await get<Dashboard>('dashboard')
      if (!signal.aborted) data.value = workspace(snapshot)
    } else if (props.kind === 'jobs' && id) {
      const job = await get<Job>('jobs/' + id)
      if (signal.aborted) return
      if (job.id !== id) throw Error()
      tasks.value = [safeJob(job)]
    } else {
      const query = '?page=' + n + '&page_size=' + pageSize
      const endpoint = props.kind === 'files' ? 'files' : 'jobs'
      const list = await get<{ items: (FileRecord | Job)[]; total: number }>(endpoint + query)
      if (signal.aborted) return
      if (
        !Array.isArray(list.items) ||
        !Number.isSafeInteger(list.total) ||
        list.total < list.items.length ||
        list.items.length > pageSize
      )
        throw Error()
      if (props.kind === 'files') files.value = (list.items as FileRecord[]).map(safeFile)
      else tasks.value = (list.items as Job[]).map(safeJob)
      total.value = list.total
    }
  } catch {
    if (!signal.aborted) {
      error.value = true
      request.abort()
    }
  } finally {
    clearTimeout(timer)
    if (owner === request) loading.value = false
  }
}
watch([enabled, () => props.kind, () => props.jobId], () => load(), { immediate: true, flush: 'sync' })
function chooseRun(e: Event) {
  const id = (e.target as HTMLSelectElement).value
  if (runs.value.some((w) => w.id === id)) {
    emit('selected', '')
    void load(id, 1, true)
  }
}
async function save() {
  const signal = owner?.signal
  if (!signal || signal.aborted || !enabled.value || saving.value || props.kind !== 'pdf') return
  const selectedQC = qc.value,
    snapshot = data.value,
    english = en.value
  if (!selectedQC && !snapshot) return
  saving.value = true
  saveError.value = false
  try {
    const blob = selectedQC
      ? await (await import('../qcPdf')).pdf(selectedQC)
      : await (await import('./resultPdf')).workspacePdf(snapshot!, english)
    if (signal.aborted || !enabled.value) return
    const link = document.createElement('a')
    link.href = URL.createObjectURL(blob)
    link.download = selectedQC ? 'GenomeDock-WGS-QC.pdf' : 'GenomeDock-Workspace.pdf'
    try {
      link.click()
    } finally {
      setTimeout(() => URL.revokeObjectURL(link.href), 1000)
    }
  } catch {
    if (!signal.aborted) saveError.value = true
  } finally {
    if (!signal.aborted) saving.value = false
  }
}
</script>
<template>
  <section
    v-if="enabled"
    class="result"
    data-test="assistant-results"
    :aria-label="title"
    :aria-busy="loading"
  >
    <header>
      <span class="mark"
        ><ChartColumn v-if="kind === 'chart'" :size="19" /><FileCheck2 v-else :size="19"
      /></span>
      <strong>{{ title }}</strong>
      <button
        class="btn sm ghost reload"
        type="button"
        :aria-label="l('刷新结果', 'Refresh results')"
        :disabled="loading || saving"
        @click="load(selected || jobId, page)"
      >
        <RefreshCw :size="15" />
      </button>
    </header>
    <label v-if="isReport && runs.length" class="pick">
      <span>{{ l('已完成的综合质控', 'Completed QC workflows') }}</span>
      <select class="select" data-test="assistant-run" :value="selected" @change="chooseRun">
        <option disabled value="">{{ l('请选择要查看的记录', 'Select a report') }}</option>
        <option v-for="w in runs" :key="w.id" :value="w.id">
          {{ dateTime(w.finished, locale) }} · #{{ w.id.slice(0, 8) }}
        </option>
      </select>
    </label>
    <p v-if="loading" class="muted" role="status">{{ l('正在读取本地记录…', 'Reading local records…') }}</p>
    <p v-else-if="error" role="alert" class="notice warn">
      {{
        isReport
          ? l(
              '无法核实所选质控记录。请检查登录状态和任务是否完整，再刷新或另选记录。',
              'Could not verify the selected report. Check access and workflow completeness, refresh or select another report.',
            )
          : l(
              '无法读取本地记录，请检查连接后刷新。',
              'Could not read local records. Check the connection and refresh.',
            )
      }}
    </p>
    <template v-else>
      <template v-if="isReport && !qc">
        <p class="muted" v-if="runs.length">
          {{
            l(
              '仅列出最近 50 个工作流中的质控报告。请按完成时间和编号核对，系统不会替你选择样本。',
              'Showing QC reports from the latest 50 workflows. Check the time and ID before selecting.',
            )
          }}
        </p>
        <template v-else>
          <p class="notice">
            {{
              l(
                '最近 50 个工作流中没有可选的综合质控报告。',
                'No complete QC report in the latest 50 workflows.',
              )
            }}
          </p>
          <div class="actions">
            <button
              class="btn sm"
              data-test="assistant-run-qc"
              type="button"
              @click="emit('request', 'run_qc')"
            >
              {{ l('选择文件准备质控', 'Choose a file for QC') }} <ArrowUpRight :size="14" />
            </button>
          </div>
        </template>
      </template>
      <div v-if="data" class="scope">
        <b>{{ l('工作区统计摘要', 'Workspace summary') }}</b>
        <p>{{ l('汇总本地工作区，不含个人质控结果。', 'Workspace totals only. No personal QC results.') }}</p>
        <span class="muted">{{ data.stamp }}</span>
      </div>
      <div v-if="qc" class="scope">
        <p class="muted">{{ qc.meta }}</p>
        <div>{{ observation }}</div>
      </div>
      <div v-if="workspaceBars.length" class="graph">
        <p class="muted">
          {{
            l(
              '各类数量独立统计，不代表同一批文件。',
              'Independent counts across the workspace, not a single delivery.',
            )
          }}
        </p>
        <div v-for="bar in workspaceBars" :key="bar.label" class="bar total">
          <span>{{ bar.label }}</span
          ><i aria-hidden="true"><em :style="{ width: bar.ratio * 100 + '%' }" /></i>
          <b>{{ bar.count }}</b>
        </div>
      </div>
      <dl v-else-if="metrics.length" class="tiles">
        <div v-for="[label, value] in metrics" :key="label">
          <dt>{{ label }}</dt>
          <dd>{{ value }}</dd>
        </div>
      </dl>
      <template v-if="summary && qc">
        <section class="graph" :aria-label="l('质控图表', 'QC charts')">
          <div class="actions">
            <button
              type="button"
              data-test="assistant-histogram"
              :aria-pressed="chart === 'bins'"
              :disabled="!qc.bars.length"
              @click="switchChart('bins')"
            >
              {{ l('深度分布', 'Depth distribution') }}
            </button>
            <button
              type="button"
              data-test="assistant-sequences"
              :aria-pressed="chart === 'sequences'"
              @click="switchChart('sequences')"
            >
              {{ l('分序列覆盖', 'By sequence') }}
            </button>
          </div>
          <p class="muted" v-if="!qc.bars.length">
            {{ l('本次没有可用的深度分布数据。', 'Depth distribution unavailable for this run.') }}
          </p>
          <p>
            {{
              chart === 'bins'
                ? l('已观测位点数 · 选择区间查看占比', 'Observed positions · select a bin for its share')
                : l(
                    '各序列平均深度 · 选择编号查看覆盖广度',
                    'Mean depth · select a sequence number for breadth',
                  )
            }}
          </p>
          <button
            v-for="(bar, i) in bars"
            :key="bar.label"
            type="button"
            class="bar"
            :aria-pressed="picked === i"
            @click="picked = picked === i ? null : i"
          >
            <span>{{ bar.label }}</span
            ><i aria-hidden="true"><em :style="{ width: bar.ratio * 100 + '%' }" /></i>
            <b>{{ bar.count }}</b>
          </button>
          <p v-if="annotation" class="annotation" role="status">{{ annotation }}</p>
          <div class="pager" v-if="chart === 'sequences' && summary.rows.length > pageSize">
            <button
              class="btn sm"
              type="button"
              :disabled="chartPage === 0"
              @click="switchChart('sequences', chartPage - 1)"
            >
              {{ l('上一组', 'Previous') }}
            </button>
            <span>{{ chartPage + 1 }} / {{ Math.ceil(summary.rows.length / pageSize) }}</span>
            <button
              class="btn sm"
              type="button"
              :disabled="(chartPage + 1) * pageSize >= summary.rows.length"
              @click="switchChart('sequences', chartPage + 1)"
            >
              {{ l('下一组', 'Next') }}
            </button>
          </div>
        </section>
        <p class="muted">{{ qc.notes.slice(0, 3).join(' ') }}</p>
        <p class="muted">
          {{
            l(
              '平均深度按报告全部序列长度加权。— 表示缺失。',
              'Mean depth is weighted across all reported sequences. A dash means unavailable.',
            )
          }}
        </p>
        <div v-if="current" class="actions">
          <button
            class="btn sm"
            type="button"
            v-for="s in current.steps"
            :key="s.id"
            @click="emit('inspect', s.id)"
          >
            {{ taskLabel(s.kind) }} <ArrowUpRight :size="13" />
          </button>
        </div>
      </template>
      <template v-if="kind === 'files' || kind === 'jobs'">
        <p v-if="!files.length && !tasks.length" class="muted">
          {{ l('没有可显示的记录。', 'No records to show.') }}
        </p>
        <div class="line" v-for="(file, i) in files" :key="i">
          <div>
            <b>{{ file.format ?? l('其他格式', 'Other format') }} · {{ file.size }}</b>
            <small>{{ dateTime(file.date, locale) }}</small>
          </div>
          <span class="tag" :class="{ warn: !file.available }">{{
            file.available ? l('可访问', 'Accessible') : l('不可用', 'Unavailable')
          }}</span>
        </div>
        <div v-for="job in tasks" :key="job.id" class="line">
          <div>
            <b>{{ taskLabel(job.kind) }} · #{{ job.id.slice(0, 8) }}</b>
            <small>{{ dateTime(job.date, locale) }}</small>
            <span v-if="job.depth !== null"
              >{{
                job.primary ? l('主染色体平均深度', 'Primary chromosome depth') : l('平均深度', 'Mean depth')
              }}
              {{ num(job.depth) }}×</span
            >
            <span v-if="job.size !== null">{{ l('输出大小', 'Output size') }} {{ bytes(job.size) }}</span>
          </div>
          <span class="tag" :class="{ err: job.check === 'fail' || job.state === 'failed' }">
            {{ taskState(job) }} {{ job.progress === null ? '' : Math.round(job.progress * 100) + '%' }}
          </span>
          <button
            v-if="!jobId"
            type="button"
            class="btn sm"
            :aria-label="l('查看任务', 'Inspect job') + ' #' + job.id.slice(0, 8)"
            @click="emit('inspect', job.id)"
          >
            <ArrowUpRight :size="14" />
          </button>
        </div>
        <p class="muted" v-if="tasks.length">
          {{
            l(
              '任务完成不代表数据合格。校验值需要另行与交付清单比对。',
              'A finished job does not establish quality. Compare digests separately with the delivery manifest.',
            )
          }}
        </p>
        <div class="pager" v-if="total > pageSize || page > 1">
          <button class="btn sm" type="button" :disabled="page <= 1" @click="load(undefined, page - 1)">
            {{ l('上一页', 'Previous') }}
          </button>
          {{ page }} / {{ Math.max(page, Math.ceil(total / pageSize)) }}
          <button
            class="btn sm"
            type="button"
            :disabled="page * pageSize >= total"
            @click="load(undefined, page + 1)"
          >
            {{ l('下一页', 'Next') }}
          </button>
        </div>
      </template>
      <div v-if="kind === 'pdf' && (qc || data)" class="export">
        <p>
          {{
            qc
              ? l(
                  '仅含质控指标和前 200 条序列编号明细。报告包含敏感信息，请保存到私有目录。',
                  'QC metrics and up to 200 numbered sequences. Save this sensitive report privately.',
                )
              : l(
                  'PDF 仅含工作区汇总数字，不含个人质控。',
                  'The PDF contains workspace totals only, without personal QC.',
                )
          }}
        </p>
        <button
          class="btn primary"
          type="button"
          data-test="assistant-download"
          :disabled="saving"
          @click="save"
        >
          <Download :size="16" />
          {{
            saving
              ? l('正在生成…', 'Preparing…')
              : qc
                ? l('下载质控 PDF', 'Download QC PDF')
                : l('下载工作区 PDF', 'Download workspace PDF')
          }}
        </button>
        <p v-if="saveError" class="notice warn" role="alert">
          {{ l('未能生成 PDF，请重试。', 'Could not create the PDF. Try again.') }}
        </p>
      </div>
      <div v-else-if="!isReport || qc || data" class="actions">
        <template v-if="kind === 'overview'">
          <button class="btn sm" type="button" @click="emit('request', 'files')">
            {{ l('查看文件', 'View files') }}
          </button>
          <button class="btn sm" type="button" @click="emit('request', 'jobs')">
            {{ l('查看任务', 'View jobs') }}
          </button>
        </template>
        <button v-if="!isReport" type="button" class="btn sm" @click="emit('request', 'qc_report')">
          {{ l('选择质控报告', 'Choose QC report') }}
        </button>
        <button
          v-if="qc && kind !== 'chart'"
          data-test="assistant-chart"
          class="btn sm"
          type="button"
          @click="emit('request', 'chart', selected)"
        >
          <ChartColumn :size="15" />{{ l('查看图表', 'View charts') }}
        </button>
        <button
          v-if="qc || data"
          type="button"
          data-test="assistant-pdf"
          class="btn sm"
          @click="emit('request', 'pdf', selected || undefined)"
        >
          {{ l('预览 PDF', 'Preview PDF') }} <ArrowUpRight :size="14" />
        </button>
      </div>
    </template>
  </section>
</template>
<style scoped>
.result {
  width: 100%;
  max-width: 780px;
  min-width: 0;
  container-type: inline-size;
  display: grid;
  grid-template-columns: minmax(0, 1fr);
  gap: 13px;
  font-size: 14px;
  padding: clamp(12px, 3vw, 20px);
  border: 1px solid var(--border);
  border-radius: 16px;
  background: linear-gradient(125deg, var(--primary-soft), transparent 170px), var(--card);
  color: var(--text);
  line-height: 1.55;
  overflow-wrap: anywhere;
  font-variant-numeric: tabular-nums;
}
header,
.actions,
.line,
.pager,
.pick,
.export {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 8px;
}
header strong {
  font-size: 16px;
  flex: 1;
}
.reload {
  margin-left: auto;
}
.mark {
  display: grid;
  place-items: center;
  width: 34px;
  height: 34px;
  color: white;
  border-radius: 11px;
  background: linear-gradient(140deg, #5049bc, #127a99);
}
.result p,
.tiles,
dd {
  margin: 0;
}
.scope {
  display: grid;
  gap: 4px;
}
.result .btn,
.result .tag {
  max-width: 100%;
  height: auto;
  min-height: 32px;
  white-space: normal;
}
.result .tag {
  min-height: 24px;
}
.result .btn svg {
  flex: none;
}
.result p,
.muted,
dt,
.line small {
  font-size: 13px;
}
.pick select {
  flex: 1 1 210px;
  min-width: 0;
  max-width: 100%;
}
.tiles {
  display: grid;
  grid-template-columns: repeat(4, minmax(0, 1fr));
  gap: 8px;
}
.tiles div {
  padding: 11px;
  border-radius: 11px;
  background: var(--card-2);
}
.tiles div:first-child {
  background: var(--success-soft);
  color: var(--success);
}
.tiles div:nth-child(2) {
  background: var(--violet-soft);
  color: var(--violet);
}
dt,
.line small {
  color: var(--text-2);
}
dd {
  margin-top: 4px;
  font-weight: 650;
  font-size: clamp(15px, 3cqw, 21px);
}
.graph {
  border: 1px solid var(--border);
  border-radius: 13px;
  padding: 12px;
  display: grid;
  gap: 6px;
  grid-template-columns: minmax(0, 1fr);
}
.graph button[aria-pressed] {
  font: inherit;
  border: none;
  color: inherit;
  cursor: pointer;
  background: transparent;
  padding: 6px;
  border-radius: 7px;
}
.graph button[aria-pressed='true'],
.bar:hover {
  background: var(--primary-soft);
  color: var(--primary);
}
.graph button:disabled {
  opacity: 0.55;
  cursor: default;
}
.graph .actions {
  font-weight: 600;
}
.bar {
  display: grid;
  align-items: center;
  gap: 8px;
  grid-template-columns: 58px minmax(0, 1fr) minmax(55px, auto);
  text-align: left;
}
.total {
  grid-template-columns: minmax(0, 130px) minmax(0, 1fr) minmax(30px, auto);
}
.bar b {
  text-align: right;
  font-size: 13px;
}
.bar i,
.bar em {
  display: block;
  height: 10px;
  border-radius: 8px;
}
.bar i {
  background: var(--border);
}
.bar em {
  background: linear-gradient(95deg, #157e94, #23b499);
}
.bar[aria-pressed='true'] em {
  background: linear-gradient(95deg, #5448c8, #558cf4);
}
.annotation {
  padding: 7px;
  color: var(--primary);
  background: var(--primary-soft);
  border-radius: 8px;
}
.line,
.export {
  border-top: 1px solid var(--border);
  padding-top: 11px;
}
.line > div,
.export p {
  flex: 1 1 170px;
  min-width: 0;
}
.line small {
  display: block;
}
.pager {
  justify-content: center;
  font-size: 13px;
}
.result button:focus-visible {
  outline: 2px solid var(--primary);
  outline-offset: 2px;
}
@container (max-width: 545px) {
  .tiles {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }
}
@container (max-width: 290px) {
  .graph {
    padding: 8px;
  }
  .bar {
    grid-template-columns: auto 1fr;
    gap: 4px;
  }
  .bar i {
    grid-column: span 2;
    grid-row: 2;
  }
  .tiles div {
    padding: 7px;
  }
  .tiles dt {
    font-size: 12px;
  }
}
</style>
