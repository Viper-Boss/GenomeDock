<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRoute, useRouter } from 'vue-router'
import { ChevronLeft, ChevronRight, FileText, ListChecks, RefreshCw, RotateCcw, ShieldCheck } from 'lucide-vue-next'
import JobAction from '../components/JobAction.vue'
import JobStateTag from '../components/JobState.vue'
import JobProgress from '../components/JobProgress.vue'
import CopyText from '../components/CopyText.vue'
import { diagnostics } from '../diagnostics'
import RealignReport from '../components/RealignReport.vue'
import ArchiveInspection from '../components/ArchiveInspection.vue'
import ArchiveCheckResult from '../components/ArchiveCheckResult.vue'
import ExtractedCheckResult from '../components/ExtractedCheckResult.vue'
import ReadPackResult from '../components/ReadPackResult.vue'
import QualitySummary from '../components/QualitySummary.vue'
import ReportModal from '../components/ReportModal.vue'
import JobMetadata from '../components/JobMetadata.vue'
import CheckInputName from '../components/CheckInputName.vue'
import { fileCheckResult, groups, isArchive, isFileCheck, taskName, useJobHistory } from './jobHistory'
import type { Job } from '../api/types'
import { useApp } from '../stores/app'
import { useLive } from '../stores/live'
import { dateTime, elapsed } from '../utils/format'

const { t, locale } = useI18n()
const en = computed(() => locale.value === 'en')
function stageName(stage: string) {
  const key = stage.replace(/^stage:/, '')
  switch (key) {
    case 'input_quickcheck': return en.value ? 'Checking input header and end marker' : '检查原件文件头和结尾标记'
    case 'verify_input_reads': return en.value ? 'Reading original records · 1/2' : '核对原件读段 · 1/2'
    case 'verify_output_reads': return en.value ? 'Comparing converted records · 2/2' : '比对转换结果 · 2/2'
    case 'publishing': return en.value ? 'Saving verified output' : '保存已核验的结果'
    default: return key
  }
}
const router = useRouter()
const route = useRoute()
const app = useApp()
const live = useLive()
const {
  group,
  page,
  pages,
  total,
  rows,
  selectedId,
  job,
  detached,
  loading,
  fetching,
  detailError,
  listError,
  extraError,
  timeline,
  reports,
  openReport,
  change,
  refresh,
  choose,
  retryJob,
  retrying,
  retryError,
} = useJobHistory()
const entries = computed(() => rows.value.map((j) => ({ j, check: fileCheckResult(j, en.value) })))
const checkResult = computed(() => job.value && fileCheckResult(job.value, en.value))
const digestVisible = ref(false)
function hideDigest() {
  digestVisible.value = false
}
function visibilityChanged() {
  if (document.hidden) hideDigest()
}
onMounted(() => document.addEventListener('visibilitychange', visibilityChanged))
onBeforeUnmount(() => document.removeEventListener('visibilitychange', visibilityChanged))
watch(
  [selectedId, () => checkResult.value?.digest, () => app.auth?.authenticated, () => live.connected],
  hideDigest,
  { flush: 'sync' },
)
const detailPanel = ref<HTMLElement>()
const listPanel = ref<HTMLElement>()
function focus(target?: HTMLElement) {
  target?.focus({ preventScroll: true })
  target?.scrollIntoView?.({ block: 'start' })
}
let linked = !!route.query.id
watch(
  () => route.query.id,
  (id) => {
    linked = !!id && id !== selectedId.value
  },
  { flush: 'sync' },
)
watch([() => job.value?.id, detailError, loading], async ([id, failure, pending]) => {
  if (!linked || pending || (!id && !failure)) return
  linked = false
  await nextTick()
  if (window.innerWidth <= 1100) focus(detailPanel.value)
})
async function select(item: Job) {
  choose(item)
  await nextTick()
  if (window.innerWidth <= 1100) focus(detailPanel.value)
}
watch(selectedId, () => {
  if (detailPanel.value) detailPanel.value.scrollTop = 0
})
const diag = computed(() => (job.value ? diagnostics(job.value, app.about?.version) : ''))

const discarded = ref(new Set<string>())
const checkpoint = computed(() => job.value?.params?.checkpoint_id)
const sharedJobs = computed(() =>
  checkpoint.value
    ? [...rows.value, ...Object.values(live.jobs), ...(job.value ? [job.value] : [])].filter(
        (j) => j.params?.checkpoint_id === checkpoint.value,
      )
    : [],
)
const checkpointBusy = computed(() =>
  sharedJobs.value.some((j) => !['completed', 'failed', 'cancelled', 'interrupted'].includes(j.state)),
)
const hasCheckpoint = computed(
  () =>
    !!job.value &&
    !!checkpoint.value &&
    !discarded.value.has(job.value.id) &&
    !job.value.result?.checkpoint?.cleaned,
)
const cleanupPending = computed(() => hasCheckpoint.value && job.value?.params?.discard_pending === true)
function onDiscarded() {
  for (const j of sharedJobs.value) discarded.value.add(j.id)
  app.toast(locale.value === 'en' ? 'Checkpoints deleted' : '断点已清除', 'ok')
}
function syncJob(update: Job) {
  if (job.value?.id !== update.id) return
  live.updateJob(update)
}
async function retry() {
  if (!job.value || cleanupPending.value || (hasCheckpoint.value && checkpointBusy.value)) return
  await retryJob(job.value)
}
</script>

<template>
  <div class="page">
    <div class="page-head">
      <div>
        <h1>{{ t('jobs.title') }}</h1>
        <p>{{ t('jobs.subtitle') }}</p>
      </div>
      <button
        v-if="group === 'archive'"
        id="jobs-verify-list"
        class="btn sm"
        @click="router.push({path:'/convert', query:{kind:'pack_verify'}})"
      >
        <ShieldCheck :size="15" aria-hidden="true" /> {{ en ? 'Verify from list' : '用清单复查' }}
      </button>
      <button class="btn sm" id="jobs-refresh" :disabled="loading || fetching" @click="refresh">
        <RefreshCw :size="14" aria-hidden="true" /> {{ en ? 'Refresh' : '刷新' }}
      </button>
    </div>
    <div class="tabs filters" role="group" :aria-label="en ? 'Filter tasks' : '筛选任务'">
      <button
        v-for="g in groups"
        :key="g"
        :data-group="g"
        :class="{ active: group === g }"
        :aria-pressed="group === g"
        @click="change(g)"
      >
        {{ g === 'archive' ? (en ? 'Archives & checks' : '归档与复查') : t('jobs.' + g) }}
      </button>
    </div>
    <p v-if="!live.connected" role="status" class="notice warn">
      {{
        en
          ? 'Live updates are disconnected. Refresh to check the latest status.'
          : '实时更新已断开，可手动刷新查看任务状态。'
      }}
    </p>
    <div class="split">
      <section
        class="card history"
        ref="listPanel"
        tabindex="-1"
        :aria-label="en ? 'Task list' : '任务列表'"
        :aria-busy="loading"
      >
        <nav class="pager" v-if="total || page > 1" :aria-label="en ? 'Task pages' : '任务分页'">
          <span class="small muted num" aria-live="polite"
            >{{ en ? total + ' tasks' : '共 ' + total + ' 条' }} · {{ page }} / {{ pages }}</span
          >
          <span class="spacer" />
          <button class="btn sm" id="jobs-prev" :disabled="page <= 1" @click="change(group, page - 1)">
            <ChevronLeft :size="14" aria-hidden="true" />{{ en ? 'Previous' : '上一页' }}
          </button>
          <button class="btn sm" id="jobs-next" :disabled="page >= pages" @click="change(group, page + 1)">
            {{ en ? 'Next' : '下一页' }}<ChevronRight :size="14" aria-hidden="true" />
          </button>
        </nav>
        <div v-if="listError" class="notice err" role="alert">
          {{ en ? 'Could not update task history.' : '任务历史刷新失败。' }}
          <button class="btn sm" @click="refresh">{{ t('common.retry') }}</button>
        </div>
        <div v-if="loading && !rows.length" class="skeleton" style="height: 200px; margin: 16px" />
        <div v-else-if="!rows.length && !listError" class="empty">
          <ListChecks :size="40" class="icon" />{{ t('jobs.empty') }}
        </div>
        <div v-else-if="rows.length" class="table-wrap">
          <table class="table">
            <thead>
              <tr>
                <th>{{ t('common.name') }}</th>
                <th>{{ t('jobs.progress') }}</th>
                <th>{{ t('common.status') }}</th>
                <th>{{ t('jobs.elapsed') }}</th>
              </tr>
            </thead>
            <tbody>
              <tr
                v-for="{ j, check } in entries"
                :key="j.id"
                class="clickable"
                :class="{ selected: j.id === selectedId }"
                @click="select(j)"
              >
                <td>
                  <button
                    class="task-title"
                    :aria-current="j.id === selectedId ? 'true' : undefined"
                    @click.stop="select(j)"
                  >
                    <strong class="ellipsis">{{ taskName(j, en) }}</strong>
                    <span class="small muted num">{{ dateTime(j.created_at, locale) }}</span>
                    <span v-if="isArchive(j) || isFileCheck(j)" class="short-id mono">#{{ j.id.slice(0, 8) }}</span>
                    <span v-else-if="j.stage" class="small faint ellipsis">{{ stageName(j.stage) }}</span>
                  </button>
                </td>
                <td><JobProgress :job="j" /></td>
                <td>
                  <span v-if="check" class="tag check-result" :class="check.tone">{{ check.label }}</span>
                  <JobStateTag v-else :state="j.state" />
                </td>
                <td class="num small">{{ elapsed(j.started_at, j.finished_at) }}</td>
              </tr>
            </tbody>
          </table>
        </div>
        <button v-if="pages > 1" class="btn ghost sm mobile" @click="focus(listPanel)">
          {{ en ? 'Back to page controls' : '回到分页导航' }}
        </button>
      </section>
      <section
        class="card detail"
        tabindex="-1"
        ref="detailPanel"
        :aria-label="en ? 'Task details' : '任务详情'"
        :aria-busy="fetching"
      >
        <button class="btn ghost sm mobile" @click="focus(listPanel)">
          {{ en ? 'Back to list' : '返回列表' }}
        </button>
        <div v-if="fetching" role="status" class="empty small">{{ t('common.loading') }}</div>
        <div v-else-if="detailError" class="notice err" role="alert">
          {{
            detailError === 'missing'
              ? en
                ? 'This task could not be found.'
                : '未找到该任务。'
              : en
                ? 'Could not load this task.'
                : '任务详情加载失败。'
          }}
          <button class="btn sm" @click="refresh">{{ t('common.retry') }}</button>
        </div>
        <div v-else-if="!job" class="empty small">{{ t('jobs.select') }}</div>
        <div v-else class="stack">
          <span class="small muted" v-if="detached && !loading && !listError" role="status">{{
            en ? 'This task is outside the current page.' : '本任务不在当前列表页。'
          }}</span>
          <div class="row wrap">
            <b style="font-size: 16px">{{ taskName(job, en) }}</b
            ><span v-if="isArchive(job) || isFileCheck(job)" class="short-id mono">#{{ job.id.slice(0, 8) }}</span
            ><span class="spacer" />
            <span v-if="checkResult" class="tag gray">{{ en ? 'Task finished' : '任务已结束' }}</span>
            <JobStateTag v-else :state="job.state" />
          </div>
          <div v-if="isArchive(job) || isFileCheck(job)" class="small muted">{{ dateTime(job.created_at, locale) }}</div>
          <div v-if="checkResult" class="notice check-result" :class="checkResult.tone" role="status">
            <div>
              <strong>{{ checkResult.label }}</strong>
              <p>{{ checkResult.note }}</p>
            </div>
          </div>
          <div
            v-if="checkResult?.digest && app.auth?.authenticated"
            class="check-digest"
            @keydown.esc.prevent="hideDigest"
          >
            <button
              type="button"
              class="btn sm"
              id="check-digest-toggle"
              :aria-expanded="digestVisible"
              @click="digestVisible = !digestVisible"
            >
              {{ digestVisible ? (en ? 'Hide SHA-256' : '隐藏 SHA-256') : en ? 'Show SHA-256' : '查看 SHA-256' }}
            </button>
            <code v-if="digestVisible" dir="ltr">{{ checkResult.digest }}</code>
          </div>
          <CheckInputName v-if="isFileCheck(job)" :key="job.id" :job="job" />
          <JobProgress :job="job" />
          <div class="row wrap">
            <JobAction
              :key="job.id"
              :job="isFileCheck(job) ? { ...job, title: taskName(job, en) + ' #' + job.id.slice(0, 8) } : job"
              :checkpoint-busy="checkpointBusy"
              :discarded="discarded.has(job.id)"
              @updated="syncJob"
              @discarded="onDiscarded"
            />
            <button
              v-if="['failed', 'cancelled', 'interrupted'].includes(job.state)"
              class="btn sm"
              :disabled="retrying || cleanupPending || (hasCheckpoint && checkpointBusy)"
              @click="retry"
            >
              <RotateCcw :size="14" />{{
                hasCheckpoint ? (locale === 'en' ? 'Resume / retry' : '继续转换 / 重试') : t('common.retry')
              }}
            </button>
            <button v-for="rep in reports" :key="rep.id" class="btn sm primary" @click="openReport = rep">
              <FileText :size="14" />{{ t('tools.viewReport') }}: {{ rep.title }}
            </button>
          </div>
          <div v-if="retryError" class="notice err" role="alert">
            {{
              en
                ? 'Retry not confirmed. Check task history before trying again.'
                : '未能确认重试结果，请先刷新任务历史。'
            }}
          </div>
          <ArchiveInspection v-if="isArchive(job)" :key="job.id" :job="job" />
          <template v-if="job.kind === 'pack_verify'">
            <ExtractedCheckResult v-if="job.params?.recovered === true || job.result?.recovered === true" :job="job" />
            <ArchiveCheckResult v-else :job="job" />
          </template>
          <ReadPackResult v-if="job.state==='completed' && (job.kind==='reads_zip' || job.kind==='reads_cram' || job.kind==='instrument_zip') && job.result" :key="job.id" :job="job" />
          <div v-if="job.state === 'completed' && Number.isSafeInteger(job.result?.verified_records)" class="notice small">
            <ShieldCheck :size="16" aria-hidden="true" />
            {{ en ? 'Verified alignment records' : '已核对的读段记录' }} · {{ job.result?.verified_records.toLocaleString(locale) }}
            <div class="muted">{{ en ? 'Read counts, order and all 11 required fields match. Optional tags were not compared.' : '读段数、顺序和 11 个必填字段一致，未比较可选标签。' }}</div>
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
          <div v-if="cleanupPending" class="notice small" role="status">
            {{ locale === 'en' ? 'Checkpoint cleanup is pending. If interrupted, discard again before retrying.' : '断点清理尚未完成。如果清理已中断，请再次清除断点后再重试。' }}
          </div>
          <div v-else-if="job.kind==='realign' && hasCheckpoint" class="notice small">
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
          <JobMetadata :job="job" />
          <div v-if="job.error_message" class="notice err small"><b>{{ job.error_code }}</b>&nbsp;{{ job.error_message }}</div>
          <template v-if="job.command_summary">
            <b>{{ t('jobs.command') }}</b>
            <pre class="code">{{ job.command_summary }}</pre>
          </template>
          <details v-if="job.result && !isArchive(job) && !isFileCheck(job)">
            <summary>{{ t('jobs.result') }}</summary>
            <pre class="code">{{ JSON.stringify(job.result, null, 2) }}</pre>
          </details>
          <b>{{ t('jobs.timeline') }}</b>
          <div v-if="extraError" class="notice warn" role="alert">
            {{
              en
                ? 'Some timeline or report entries could not be loaded.'
                : '部分任务记录或报告加载失败，请刷新。'
            }}
          </div>
          <ol class="tl">
            <li v-for="e in timeline" :key="e.id"><span class="faint small num">{{ dateTime(e.time, locale) }}</span> <span>{{ e.new_state ? t('jobs.state.' + e.new_state) : (e.message_code.startsWith('stage:') ? '▸ ' + stageName(e.message_code) : e.message_code) }}</span></li>
          </ol>
          <div class="field"><label>{{ t('jobs.copyDiag') }}</label><CopyText :text="diag" mono /></div>
        </div>
      </section>
    </div>
    <ReportModal v-if="openReport" :report-id="openReport.id" :title="openReport.title" @close="openReport = null" />
  </div>
</template>

<style scoped>
.history {
  padding: 0;
  min-width: 0;
  container-type: inline-size;
}
.page-head {
  justify-content: space-between;
}
.filters {
  flex-wrap: wrap;
}
.pager {
  display: flex;
  align-items: center;
  gap: 6px;
  padding: 12px;
  flex-wrap: wrap;
}
.task-title {
  text-align: left;
  color: inherit;
  font: inherit;
  background: none;
  padding: 0;
  border: 0;
  cursor: pointer;
  display: grid;
  gap: 3px;
  max-width: min(260px, 52vw);
}
.short-id {
  font-size: 12px;
  color: var(--primary);
}
.check-result p {
  margin: 4px 0 0;
}
.check-digest code {
  display: block;
  margin-top: 6px;
  overflow-wrap: anywhere;
  user-select: text;
}
.task-title .num,
.short-id {
  white-space: nowrap;
}
@container (width < 535px) {
  .table,
  .table tbody {
    display: block;
  }
  .table thead {
    position: absolute;
    width: 1px;
    height: 1px;
    clip-path: inset(50%);
    overflow: hidden;
  }
  .table tbody tr {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto;
    gap: 9px;
    padding: 12px;
    border-top: 1px solid var(--border);
    align-items: center;
  }
  .table tbody tr.selected {
    background: var(--primary-soft);
  }
  .table tbody tr td {
    border: 0;
    padding: 0;
    min-width: 0;
  }
  .table tbody td:nth-child(3) {
    grid-row: 1;
    grid-column: 2;
  }
  .table tbody td:nth-child(4) {
    text-align: right;
  }
  .task-title {
    max-width: 100%;
    width: 100%;
    grid-template-columns: minmax(0, 1fr);
  }
  .task-title .num {
    white-space: normal;
  }
  .task-title strong {
    white-space: normal;
  }
  .history :deep(.jp) {
    min-width: 0;
  }
}
.mobile {
  display: none;
}
.history,
.detail {
  scroll-margin-top: 80px;
}
.history:focus-visible,
.detail:focus-visible,
.task-title:focus-visible {
  outline: 2px solid var(--primary);
  outline-offset: 2px;
}
@media (max-width: 1100px) {
  .mobile {
    display: inline-flex;
    margin: 8px;
  }
}
.split {
  display: grid;
  grid-template-columns: minmax(0, 1.2fr) minmax(0, 1fr);
  gap: 16px;
  align-items: start;
}
.detail {
  position: sticky;
  top: 76px;
  max-height: calc(100vh - 100px);
  overflow: auto;
}
.code {
  background: var(--card-2);
  border: 1px solid var(--border);
  border-radius: 8px;
  padding: 10px;
  font-family: var(--mono);
  font-size: 12px;
  white-space: pre-wrap;
  overflow-wrap: anywhere;
  margin: 0;
  max-height: 260px;
  overflow: auto;
}
.log {
  max-height: 200px;
}
.tl {
  margin: 0;
  padding-left: 18px;
  display: flex;
  flex-direction: column;
  gap: 4px;
  font-size: 13px;
}
@media (max-width: 1100px) {
  .split {
    grid-template-columns: minmax(0, 1fr);
  }
  .detail {
    position: static;
    max-height: none;
  }
}
</style>
