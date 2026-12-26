<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { computed, onMounted, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRoute, useRouter } from 'vue-router'
import { FileText, ListChecks, RotateCcw, Square } from 'lucide-vue-next'
import JobStateTag from '../components/JobState.vue'
import JobProgress from '../components/JobProgress.vue'
import CopyText from '../components/CopyText.vue'
import { diagnostics } from '../diagnostics'
import RealignReport from '../components/RealignReport.vue'
import QualitySummary from '../components/QualitySummary.vue'
import ReportModal from '../components/ReportModal.vue'
import { api } from '../api/client'
import type { Job, JobEvent, JobReportRecord } from '../api/types'
import { useApp } from '../stores/app'
import { useLive } from '../stores/live'
import { bytes, dateTime, elapsed } from '../utils/format'

const { t, locale } = useI18n()
const route = useRoute()
const router = useRouter()
const app = useApp()
const live = useLive()
const group = ref('all')
const list = ref<Job[]>([])
const selectedId = ref<string | null>((route.query.id as string) || null)
const events = ref<JobEvent[]>([])
const reports = ref<JobReportRecord[]>([])
const openReport = ref<JobReportRecord | null>(null)
const loading = ref(true)

let listRevision=0
async function load() {
  const generation=++listRevision
  try {
    const r = await api.get<{ items: Job[] }>(`/api/v1/jobs?group=${group.value}&page_size=100`)
    if(generation!==listRevision)return
    list.value = r.items
    if (!selectedId.value && r.items.length) selectedId.value = r.items[0].id
  } catch (e) {
    if(generation===listRevision)app.fail(e)
  } finally {
    if(generation===listRevision)loading.value = false
  }
}
watch(()=>route.query.id,id=>{ if(typeof id==='string'&&id!==selectedId.value){group.value='all';selectedId.value=id} })
let revision=0
async function loadEvents() {
  const current=++revision
  if(!selectedId.value){events.value=[];reports.value=[];return}
  try {
    const [nextEvents,nextReports] = await Promise.all([
      api.get<JobEvent[]>(`/api/v1/jobs/${encodeURIComponent(selectedId.value)}/events`),
      api.get<JobReportRecord[]>(`/api/v1/jobs/${encodeURIComponent(selectedId.value)}/reports`).catch(() => []),
    ])
    if(current!==revision)return
    events.value=nextEvents
    reports.value=nextReports
  } catch {
    if(current!==revision)return
    events.value = []
    reports.value = []
  }
}
onMounted(load)
watch(group, load)
watch(selectedId, (id) => {
  events.value=[];reports.value=[];openReport.value=null
  loadEvents()
  if (id) router.replace({ query: { id } })
}, { immediate: true })
let pending = false
watch(() => live.jobTick, () => {
  // merge live updates; refresh the list when a new job appears
  if (Object.keys(live.jobs).some((id) => !list.value.find((j) => j.id === id)) && !pending) {
    pending = true
    setTimeout(() => {
      pending = false
      load()
    }, 400)
  }
  const s = selectedId.value && live.jobs[selectedId.value]
  if (s && ['completed', 'failed', 'cancelled', 'interrupted'].includes(s.state)) loadEvents()
})

const rows = computed(() => list.value.map((j) => live.jobs[j.id] ?? j))
const job = computed(() => rows.value.find((j) => j.id === selectedId.value) ?? null)
const active = computed(() => job.value && !['completed', 'failed', 'cancelled', 'interrupted'].includes(job.value.state))
const timeline = computed(() => events.value.filter((e) => e.message_code !== 'tool_stderr'))
const diag = computed(() => job.value ? diagnostics(job.value, app.about?.version) : '')

async function cancel() {
  if (!job.value || !confirm(t('jobs.cancelConfirm'))) return
  try {
    await api.post(`/api/v1/jobs/${job.value.id}/cancel`)
  } catch (e) {
    app.fail(e)
  }
}
async function discardCheckpoint() {
  if (!job.value || !confirm(locale.value === 'en' ? 'Delete saved segments for this conversion and all retries?' : '清除本次转换及其重试任务共用的分段？之后需从头转换。')) return
  try {
    await api.del('/api/v1/jobs/' + job.value.id + '/checkpoint')
    app.toast(locale.value === 'en' ? 'Checkpoints deleted' : '断点已清除', 'ok')
  } catch (e) { app.fail(e) }
}
async function retry() {
  if (!job.value) return
  try {
    const j = await api.post<Job>(`/api/v1/jobs/${job.value.id}/retry`)
    selectedId.value = j.id
    load()
  } catch (e) {
    app.fail(e)
  }
}
</script>

<template>
  <div class="page">
    <div class="page-head"><div><h1>{{ t('jobs.title') }}</h1><p>{{ t('jobs.subtitle') }}</p></div></div>
    <div class="tabs">
      <button v-for="g in ['all', 'running', 'waiting', 'completed', 'failed']" :key="g" :class="{ active: group === g }" @click="group = g">{{ t('jobs.' + g) }}</button>
    </div>
    <div class="split">
      <section class="card" style="padding: 0">
        <div v-if="loading" class="skeleton" style="height: 200px; margin: 16px" />
        <div v-else-if="!rows.length" class="empty"><ListChecks :size="40" class="icon" />{{ t('jobs.empty') }}</div>
        <div v-else class="table-wrap">
          <table class="table">
            <thead><tr><th>{{ t('common.name') }}</th><th>{{ t('jobs.progress') }}</th><th>{{ t('common.status') }}</th><th>{{ t('jobs.elapsed') }}</th></tr></thead>
            <tbody>
              <tr v-for="j in rows" :key="j.id" class="clickable" :class="{ selected: j.id === selectedId }" tabindex="0" @keydown.enter="selectedId=j.id" @click="selectedId = j.id">
                <td><div class="ellipsis" style="max-width: 300px">{{ j.title }}</div><div class="small faint">{{ dateTime(j.created_at, locale) }} · {{ j.stage ?? '' }}</div></td>
                <td><JobProgress :job="j" /></td>
                <td><JobStateTag :state="j.state" /></td>
                <td class="num small">{{ elapsed(j.started_at, j.finished_at) }}</td>
              </tr>
            </tbody>
          </table>
        </div>
      </section>

      <section class="card detail">
        <div v-if="!job" class="empty small">{{ t('jobs.select') }}</div>
        <div v-else class="stack">
          <div class="row wrap"><b style="font-size: 16px">{{ job.title }}</b><span class="spacer" /><JobStateTag :state="job.state" /></div>
          <JobProgress :job="job" />
          <div class="row wrap">
            <button v-if="active" class="btn sm danger" @click="cancel"><Square :size="14" />{{ t('common.cancel') }}</button>
            <button v-if="['failed', 'cancelled', 'interrupted'].includes(job.state)" class="btn sm" @click="retry"><RotateCcw :size="14" />{{ job.params?.checkpoint_id ? (locale === 'en' ? 'Resume / retry' : '继续转换 / 重试') : t('common.retry') }}</button>
            <button v-if="!active && job.params?.checkpoint_id && !job.result?.checkpoint?.cleaned" class="btn sm danger" @click="discardCheckpoint">{{ locale === 'en' ? 'Discard checkpoints' : '清除断点' }}</button>
            <button v-for="rep in reports" :key="rep.id" class="btn sm primary" @click="openReport = rep"><FileText :size="14" />{{ t('tools.viewReport') }}: {{ rep.title }}</button>
          </div>
          <div v-if="job.result?.checkpoint" class="small muted">{{ locale === 'en' ? 'Verified segments reused' : '已复用校验通过的分段' }} {{ job.result.checkpoint.reused }} / {{ job.result.checkpoint.total }}</div>
          <div v-if="job.kind==='clinvar_update' && job.result" class="notice stack small">
            <b>{{ job.result.assembly }} · {{ job.result.date }} · {{ job.result.records.toLocaleString() }}</b>
            <span>{{ job.result.unchanged ? (locale === 'en' ? 'Already up to date' : '本地已是最新版本') : (locale === 'en' ? 'Verified and indexed' : '校验和建库已完成') }}</span>
            <button class="btn sm" @click="router.push('/tools?tab=research')">{{ locale === 'en' ? 'Open ClinVar' : '查看数据库' }}</button>
          </div>
          <div v-if="job.kind==='clinvar_annotate' && job.result?.counts" class="notice stack small">
            <b>ClinVar · {{ job.result.database.assembly }} · {{ job.result.database.date }}</b>
            <span>{{ locale === 'en' ? 'Records' : '记录数' }} {{ job.result.counts.records }} · ALT {{ job.result.counts.alleles }}</span>
            <span>{{ locale === 'en' ? 'Matched' : '匹配' }} {{ job.result.counts.matched }} ({{ locale === 'en' ? 'including conflicts' : '其中冲突' }} {{ job.result.counts.conflicts }}) · {{ locale === 'en' ? 'No match' : '未命中' }} {{ job.result.counts.unmatched }} · {{ locale === 'en' ? 'Unsupported' : '不支持' }} {{ job.result.counts.unsupported }}</span>
            <span>{{ locale === 'en' ? 'Site matches only. No personal findings.' : '仅统计位点证据，不代表个人携带情况。' }}</span>
            <button v-if="job.result.output_file_id" class="btn sm" @click="router.push('/files?open='+job.result.output_file_id)">{{ locale === 'en' ? 'View output file' : '查看注释文件' }}</button>
          </div>
          <div v-if="job.kind==='realign' && job.params?.checkpoint_id && !job.result?.checkpoint?.cleaned" class="notice small">
            {{ locale === 'en' ? 'Saved alignments contain personal data. Resume re-extracts reads and checks both references, tools and each completed batch. Clear checkpoints to restart from scratch.' : '已保存的分段含个人数据。继续时会重新提取读段，核验两份参考、工具和已完成分段。清除断点后将从头处理。' }}
          </div>
          <RealignReport v-if="job.kind==='realign' && job.result?.quality" :result="job.result" />
          <div v-if="job.kind==='realign' && job.result" class="notice stack small">
            <b v-if="!job.result.quality">{{ locale === 'en' ? 'Mapped / primary reads' : '比对成功 / 主读段' }} {{ job.result.mapped_reads.toLocaleString() }} / {{ job.result.primary_reads.toLocaleString() }}</b>
            <span v-if="!job.result.quality">{{ locale === 'en' ? 'Unmapped' : '未比对' }} {{ job.result.unmapped_reads.toLocaleString() }} · {{ locale === 'en' ? 'Repeat QC before analysis.' : '分析前请重新质控。' }}</span>
            <button v-if="job.result.output_file_id" class="btn sm" @click="router.push('/files?open='+job.result.output_file_id)">{{ locale === 'en' ? 'View BAM' : '查看 BAM' }}</button>
          </div>
          <div v-if="(job.kind==='vcf_normalize' || job.kind==='vcf_liftover') && job.result" class="notice stack small">
            <b>{{ locale === 'en' ? 'Input records' : '输入记录' }} {{ job.result.input_records.toLocaleString() }} · {{ locale === 'en' ? 'Output' : '输出' }} {{ job.result.output_records.toLocaleString() }}</b>
            <span v-if="job.kind === 'vcf_liftover'">
              {{ locale === 'en' ? 'Rejected (source coordinates)' : '拒绝记录（源坐标）' }} {{ job.result.rejected_records.toLocaleString() }}
            </span>
            <b v-if="!job.result.output_records" role="alert">{{ locale === 'en' ? 'No records mapped. Check the chain and rejected file.' : '没有记录成功迁移，请核对映射文件并检查拒绝原因。' }}</b>
            <span v-else>{{ locale === 'en' ? 'REF checked · BGZF + CSI. Review custom annotations.' : '已核对 REF，生成 BGZF 和 CSI。请复核自定义注释。' }}</span>
            <div class="row wrap">
              <button v-if="job.result.output_file_id" class="btn sm" @click="router.push('/files?open='+job.result.output_file_id)">{{ locale === 'en' ? 'View VCF' : '查看 VCF' }}</button>
              <button v-if="job.result.rejected_file_id" class="btn sm" @click="router.push('/files?open='+job.result.rejected_file_id)">{{ locale === 'en' ? 'View rejected file' : '查看拒绝文件' }}</button>
            </div>
          </div>
          <QualitySummary :job="job" />
          <dl class="kv">
            <dt>ID</dt><dd class="mono small">{{ job.id }}</dd>
            <dt>{{ t('jobs.stage') }}</dt><dd>{{ job.stage ?? '—' }}</dd>
            <dt>{{ t('jobs.input') }}</dt><dd>{{ job.input_file_id ?? '—' }}</dd>
            <dt>{{ t('jobs.output') }}</dt><dd>{{ job.result?.output_file_id ?? (job.output_redacted ? '•••' : '—') }}</dd>
            <template v-if="job.kind === 'clinvar_annotate' && job.result?.bytes">
              <dt>{{ t('jobs.written') }}</dt><dd class="num">{{ bytes(job.result.bytes) }}</dd>
            </template>
            <template v-else-if="job.kind.startsWith('clinvar_') || ['gene_import','gencode_update'].includes(job.kind)">
              <dt>{{ locale === 'en' ? 'Processed' : '已处理' }}</dt><dd class="num">{{ bytes(job.bytes_written) }}</dd>
            </template>
            <template v-else>
              <dt>{{ t('jobs.written') }}</dt><dd class="num">{{ bytes(job.result?.bytes ?? job.bytes_written) }}</dd>
            </template>
            <dt>{{ t('jobs.created') }}</dt><dd>{{ dateTime(job.created_at, locale) }}</dd>
            <dt>{{ t('jobs.elapsed') }}</dt><dd class="num">{{ elapsed(job.started_at, job.finished_at) }}</dd>
            <dt>{{ t('jobs.tools') }}</dt><dd class="small">{{ ['gene_import','gencode_update'].includes(job.kind) ? 'SQLite · GTF' : job.kind.startsWith('clinvar_') ? 'SQLite · ClinVar' : job.result?.tool_id || (job.kind==='vcf_liftover' ? 'Picard · BCFtools' : job.kind==='vcf_stats'||job.kind==='vcf_normalize'||job.kind==='vcf_filter' ? 'bcftools' : job.kind==='sha256' ? 'SHA-256' : 'samtools') }}
              {{ ['gene_import','gencode_update'].includes(job.kind) ? job.result?.release : job.result?.tool_id ? (job.result.engine_version ?? job.result.minimap2 ?? job.result.bcftools) : job.kind.startsWith('vcf_') ? job.tool_versions?.bcftools?.version : job.tool_versions?.samtools?.version }}</dd>
          </dl>
          <div v-if="job.error_message" class="notice err small"><b>{{ job.error_code }}</b>&nbsp;{{ job.error_message }}</div>
          <template v-if="job.command_summary">
            <b>{{ t('jobs.command') }}</b>
            <pre class="code">{{ job.command_summary }}</pre>
          </template>
          <details v-if="job.result">
            <summary>{{ t('jobs.result') }}</summary>
            <pre class="code">{{ JSON.stringify(job.result, null, 2) }}</pre>
          </details>
          <b>{{ t('jobs.timeline') }}</b>
          <ol class="tl">
            <li v-for="e in timeline" :key="e.id"><span class="faint small num">{{ dateTime(e.time, locale) }}</span> <span>{{ e.new_state ? t('jobs.state.' + e.new_state) : e.message_code.replace('stage:', '▸ ') }}</span></li>
          </ol>
          <div class="field"><label>{{ t('jobs.copyDiag') }}</label><CopyText :text="diag" mono /></div>
        </div>
      </section>
    </div>
    <ReportModal v-if="openReport" :report-id="openReport.id" :title="openReport.title" @close="openReport = null" />
  </div>
</template>

<style scoped>
.split { display: grid; grid-template-columns: minmax(0, 1.2fr) minmax(0, 1fr); gap: 16px; align-items: start; }
.detail { position: sticky; top: 76px; max-height: calc(100vh - 100px); overflow: auto; }
.code { background: var(--card-2); border: 1px solid var(--border); border-radius: 8px; padding: 10px; font-family: var(--mono); font-size: 12px; white-space: pre-wrap; overflow-wrap: anywhere; margin: 0; max-height: 260px; overflow: auto; }
.log { max-height: 200px; }
.tl { margin: 0; padding-left: 18px; display: flex; flex-direction: column; gap: 4px; font-size: 13px; }
@media (max-width: 1100px) { .split { grid-template-columns: minmax(0, 1fr); } .detail { position: static; max-height: none; } }
</style>
