<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { computed, onActivated, onBeforeUnmount, onDeactivated, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { Eye, EyeOff, FileArchive, ListChecks, Play, Square } from 'lucide-vue-next'
import { api, requestId, type ApiError } from '../api/client'
import type { FileDetail, Job, JobState, ReferenceRecord } from '../api/types'
import { useLive, latestJob } from '../stores/live'
import { bytes } from '../utils/format'
import {
  MAX_READ_BATCH,
  matchesReadJob,
  prepareReadPlan,
  readRequest,
  sameInput,
  sameReference,
  type BatchIssue,
  type ReadBatchDraft,
  type ReadPlan,
} from './readBatch'
import ArchiveSpace from './ArchiveSpace.vue'
import type { ArchiveSpaceItem } from './archiveSpace'

const props = defineProps<{ draft: ReadBatchDraft | null; disabled: boolean; editing?: boolean }>()
const emit = defineEmits<{ added: []; submitting: [boolean]; pending: [boolean] }>()
const { locale, t } = useI18n()
const tr = (zh: string, en: string) => (locale.value === 'en' ? en : zh)
const live = useLive()
type Failure =
  | 'changed'
  | 'unavailable'
  | 'exists'
  | 'space'
  | 'denied'
  | 'length'
  | 'rejected'
  | 'unknown'
  | 'notFound'
interface Row {
  plan: ReadPlan
  key: string
  state: 'draft' | 'sending' | 'submitted' | 'failed' | 'unknown'
  reason?: Failure
  jobId?: string
  jobState?: JobState
}
const rows = ref<Row[]>([])
const reveal = ref(false)
const confirmed = ref(false)
const busy = ref(false)
const stopped = ref(false)
const reviewed = ref(false)
const currentLookup = ref('')
const unknown = computed(() => rows.value.some((r) => r.state === 'unknown'))
const drafts = computed(() => rows.value.filter((r) => r.state === 'draft'))
const submitted = computed(() => rows.value.filter((r) => r.state === 'submitted').length)
const blocked = computed(() => rows.value.some((r) => r.state === 'unknown' || r.state === 'failed'))
const estimate = computed(() => rows.value.reduce((sum, r) => sum + r.plan.estimate, 0))
const spacePlan = computed(() => {
  const items: ArchiveSpaceItem[] = []
  const labels: number[] = []
  rows.value.forEach(({ plan, state }, i) => {
    if (state !== 'draft') return
    labels.push(i + 1)
    items.push({
      kind: 'reads_zip',
      file_id: plan.first.id,
      second_file_id: plan.second?.id ?? null,
      reference_id: plan.reference?.id ?? null,
      output_dir: plan.directory,
    })
  })
  return { items, labels }
})
const next = computed(() =>
  rows.value.length >= MAX_READ_BATCH
    ? 'limit'
    : props.draft
      ? prepareReadPlan(
          props.draft,
          rows.value.map((r) => r.plan),
        )
      : null,
)
const canAdd = computed(
  () => !busy.value && !props.disabled && !blocked.value && !!next.value && typeof next.value !== 'string',
)
const canSubmit = computed(
  () =>
    !busy.value &&
    !props.disabled &&
    !props.editing &&
    !blocked.value &&
    drafts.value.length > 0 &&
    confirmed.value,
)
watch(
  () => props.editing,
  (editing) => {
    if (editing) confirmed.value = false
  },
  { flush: 'sync' },
)
watch(busy, (v) => emit('submitting', v), { flush: 'sync' })
watch(
  () => busy.value || rows.value.length > submitted.value,
  (v) => emit('pending', v),
  { flush: 'sync' },
)
const issue = (code: BatchIssue) =>
  ({
    limit: tr('每批最多 12 组。', 'Up to 12 groups per batch.'),
    duplicate: tr(
      '同一份文件不能重复使用，请核对各组的 R1 / R2。',
      'A file can only be used once. Check the R1 / R2 selections.',
    ),
    invalid: tr(
      '请核对 FASTQ、输出文件名和绝对目录。',
      'Check the FASTQ, output name and absolute folder path.',
    ),
    directory: tr(
      '请选择服务所在电脑的本地目录或 NAS 挂载目录作为输出。',
      'Choose a local folder on the server or a mounted NAS folder for output.',
    ),
    collision: tr(
      '同目录下有同名或近似名称的输出，请改名或换目录。',
      'A similar output name is already in use in this folder. Rename it or change folders.',
    ),
    reference: tr(
      '请选择已验证的参考，或清除参考选择。',
      'Choose a verified reference or clear the selection.',
    ),
  })[code]
const reason = (code: Failure) =>
  ({
    changed: tr(
      '文件或参考登记已变动，请移除此行并重新选择。',
      'An input or reference changed. Remove this row and choose again.',
    ),
    unavailable: tr(
      '未能复核文件或参考，尚未提交。请移除并重新选择。',
      'Could not recheck the inputs. Not sent. Remove this row and choose again.',
    ),
    exists: tr(
      '输出已存在或被占用。请移除此行并换名添加。',
      'Output exists or is in use. Remove and add again with another name.',
    ),
    space: tr(
      '空间不足。请移除此行并换目录添加。',
      'Not enough space. Remove and add again in another folder.',
    ),
    length: tr(
      '输出路径过长。请移除此行并缩短目录或文件名。',
      'Output path too long. Remove this row and choose a shorter path or file name.',
    ),
    denied: tr(
      '目录未授权。请移除此行并选择已授权目录。',
      'Folder access denied. Remove and choose an authorized folder.',
    ),
    rejected: tr(
      '服务拒绝了请求，请移除此行并重新核对输入。',
      'Request rejected. Remove this row and review the inputs.',
    ),
    unknown: tr(
      '提交结果不明。请核对原请求或查看任务中心，勿重复提交。',
      'Submission unconfirmed. Check the original request or Jobs. Do not resubmit.',
    ),
    notFound: tr(
      '暂未找到任务，仍可能正在处理。请稍后再核对，勿重复提交。',
      'No task found yet. The request may still be processing. Check again later. Do not resubmit.',
    ),
  })[code]
function resetReview() {
  confirmed.value = false
  reviewed.value = false
  reveal.value = false
  stopped.value = false
}
function add() {
  if (!active || !canAdd.value || !next.value || typeof next.value === 'string') return false
  const key = requestId()
  if (!key || rows.value.some((r) => r.key === key)) return false
  rows.value.push({ plan: next.value, key, state: 'draft' })
  resetReview()
  emit('added')
  return true
}
const usedIds = computed(
  () =>
    new Set(
      rows.value.flatMap(({ plan }) => (plan.second ? [plan.first.id, plan.second.id] : [plan.first.id])),
    ),
)
defineExpose({ add, canAdd, usedIds })
function remove(row: Row) {
  if (busy.value || props.disabled || !['draft', 'failed'].includes(row.state)) return
  rows.value = rows.value.filter((r) => r !== row)
  resetReview()
}
function clear() {
  if (busy.value || props.disabled || (unknown.value && !reviewed.value)) return
  cancelRefresh()
  rows.value = []
  resetReview()
}
let active = true
let operation: AbortController | undefined
let dispatched = false
let timer: ReturnType<typeof setTimeout> | undefined
function deadline() {
  clearTimeout(timer)
  timer = setTimeout(() => interrupt(true), 30000)
}
function interrupt(timedOut = false) {
  clearTimeout(timer)
  operation?.abort()
  operation = undefined
  const row = rows.value.find((r) => r.state === 'sending')
  if (row) {
    // Aborting the browser's wait does not retract a dispatched POST.
    if (dispatched) fail(row, 'unknown')
    else if (timedOut) fail(row, 'unavailable')
    else row.state = 'draft'
  }
  const lookup = rows.value.find((r) => r.key === currentLookup.value)
  if (lookup) fail(lookup, 'unknown')
  currentLookup.value = ''
  busy.value = false
}
function leave() {
  active = false
  cancelRefresh()
  interrupt()
  resetReview()
}
function stop() {
  if (!busy.value) return
  stopped.value = true
  interrupt()
}
onDeactivated(leave)
onActivated(() => {
  active = true
  refreshSubmitted()
})
onBeforeUnmount(() => {
  leave()
  rows.value = []
})
function fail(row: Row, why: Failure) {
  row.reason = why
  row.state = why === 'unknown' || why === 'notFound' ? 'unknown' : 'failed'
}
function rejection(e: unknown): Failure {
  const err = e as ApiError | undefined
  if (!err || ![403, 404, 409, 422, 429].includes(err.status)) return 'unknown'
  switch (err.body?.code) {
    case 'OUTPUT_EXISTS':
    case 'IN_USE':
      return 'exists'
    case 'DISK_SPACE_LOW':
      return 'space'
    case 'PATH_TOO_LONG':
      return 'length'
    case 'PATH_FORBIDDEN':
      return 'denied'
    case 'NOT_FOUND':
    case 'REFERENCE_MISSING':
    case 'REFERENCE_MISMATCH':
    case 'CONFLICT':
      return 'changed'
    case 'INVALID_INPUT':
    case 'SAME_FILE':
    case 'FORMAT_UNSUPPORTED':
    case 'RATE_LIMITED':
      return 'rejected'
    default:
      return 'unknown'
  }
}
async function checkInputs(plan: ReadPlan, signal: AbortSignal) {
  const check = async (f: ReadPlan['first']) =>
    sameInput((await api.get<FileDetail>('/api/v1/files/' + encodeURIComponent(f.id), signal)).file, f)
  const reference = plan.reference
  const checked = await Promise.all([
    check(plan.first),
    plan.second ? check(plan.second) : true,
    reference
      ? api
          .get<ReferenceRecord[]>('/api/v1/references', signal)
          .then((list) => list.some((r) => sameReference(r, reference)))
      : true,
  ])
  return checked.every(Boolean)
}
function unsuccessful(state?: JobState) {
  return !!state && ['cancel_requested', 'cancelling', 'failed', 'interrupted', 'cancelled'].includes(state)
}
const terminal = (state?: JobState) =>
  !!state && ['failed', 'interrupted', 'cancelled', 'completed'].includes(state)
const consumed = new WeakSet<Job>()
let refresh: AbortController | undefined
let refreshTimeout: ReturnType<typeof setTimeout> | undefined
function cancelRefresh() {
  clearTimeout(refreshTimeout)
  refresh?.abort()
  refresh = undefined
}
function updateState(row: Row, state: JobState) {
  row.jobState = live.connected || terminal(state) ? state : undefined
  if (busy.value && unsuccessful(state)) stopped.value = true
}
async function refreshSubmitted() {
  cancelRefresh()
  if (!active) return
  const pending = rows.value.filter((r) => r.jobId && !terminal(r.jobState))
  if (!pending.length) return
  // SSE has no replay cursor. A stale or unavailable status is distinct from a missing submission.
  for (const row of pending) row.jobState = undefined
  if (!live.connected) return
  const controller = new AbortController()
  const signal = controller.signal
  refresh = controller
  refreshTimeout = setTimeout(cancelRefresh, 15000)
  await Promise.all(
    pending.map(async (row) => {
      const id = row.jobId!
      const before = live.jobs[id]
      if (before) consumed.add(before)
      try {
        const result = await api.get<Job>('/api/v1/jobs/' + encodeURIComponent(id), signal)
        if (
          signal.aborted ||
          terminal(row.jobState) ||
          result?.id !== id ||
          !matchesReadJob(result, row.plan)
        )
          return
        const event = live.jobs[id]
        const newer = event && (event !== before || terminal(event.state)) && matchesReadJob(event, row.plan)
        updateState(row, latestJob(result, newer ? event : undefined).state)
      } catch {
        // Leave status unconfirmed unless a matching event has arrived in the meantime.
      }
    }),
  )
  if (refresh === controller) cancelRefresh()
}
watch(() => live.reconnectTick, refreshSubmitted)
watch(
  () => live.connected,
  (connected) => {
    if (!connected) refreshSubmitted()
  },
)
function accept(row: Row, job: Job) {
  if (!matchesReadJob(job, row.plan) || rows.value.some((r) => r.jobId === job.id)) {
    fail(row, 'unknown')
    return
  }
  const event = live.jobs[job.id]
  const newest = latestJob(job, event && matchesReadJob(event, row.plan) ? event : undefined)
  if (event) consumed.add(event)
  row.jobId = job.id
  updateState(row, newest.state)
  row.reason = undefined
  row.state = 'submitted'
}
watch(
  () => live.jobTick,
  () => {
    for (const row of rows.value) {
      if (!row.jobId || terminal(row.jobState)) continue
      const job = live.jobs[row.jobId]
      if (!job || consumed.has(job) || job.id !== row.jobId || !matchesReadJob(job, row.plan)) continue
      consumed.add(job)
      updateState(row, job.state)
    }
  },
  { flush: 'sync' },
)
async function run(lookup?: Row) {
  if (!active || busy.value || props.disabled) return
  if (lookup ? lookup.state !== 'unknown' || !rows.value.includes(lookup) : !canSubmit.value) return
  const controller = new AbortController()
  const signal = controller.signal
  operation = controller
  resetReview()
  dispatched = false
  currentLookup.value = lookup?.key ?? ''
  busy.value = true
  try {
    // Lookup is read-only. Even a 404 does not prove that the POST was never accepted.
    if (lookup) {
      try {
        deadline()
        const result = await api.post<Job>('/api/v1/jobs/lookup', { client_request_id: lookup.key }, signal)
        if (!signal.aborted) accept(lookup, result)
      } catch (e) {
        if (!signal.aborted) fail(lookup, (e as ApiError)?.status === 404 ? 'notFound' : 'unknown')
      }
      return
    }
    for (const row of drafts.value) {
      if (signal.aborted || stopped.value) break
      dispatched = false
      row.state = 'sending'
      try {
        deadline()
        const ok = await checkInputs(row.plan, signal)
        if (signal.aborted) return
        if (stopped.value) {
          row.state = 'draft'
          break
        }
        if (!ok) {
          fail(row, 'changed')
          break
        }
        dispatched = true
        deadline()
        const result = await api.post<Job>('/api/v1/jobs', readRequest(row.plan, row.key), signal)
        if (signal.aborted) return
        accept(row, result)
        if (!row.jobId || unsuccessful(row.jobState)) {
          stopped.value = true
          break
        }
      } catch (e) {
        if (signal.aborted) return
        if (stopped.value && !dispatched) row.state = 'draft'
        else fail(row, dispatched ? rejection(e) : 'unavailable')
        break
      }
    }
  } finally {
    if (operation === controller) {
      clearTimeout(timer)
      controller.abort()
      operation = undefined
      currentLookup.value = ''
      busy.value = false
    }
  }
}
const brief = (name: string) => name.split(/[\\/]/).pop()
const folderLabels = computed(() => {
  const labels = new Map<string, number>()
  const directories = new Map<string, number>()
  const seen = new Map<string, string>()
  for (const { plan } of rows.value) {
    for (const f of [plan.first, plan.second]) {
      if (!f) continue
      const name = brief(f.display_name)?.normalize('NFKC').toUpperCase()
      if (!name) continue
      const dir = f.path.slice(0, Math.max(f.path.lastIndexOf('/'), f.path.lastIndexOf('\\')) + 1)
      if (!directories.has(dir)) directories.set(dir, directories.size + 1)
      const prior = seen.get(name)
      if (prior) {
        labels.set(prior, directories.get(prior)!)
        labels.set(dir, directories.get(dir)!)
      } else seen.set(name, dir)
    }
  }
  return labels
})
// Disambiguate repeated output names without rendering their folder paths.
const outputFolders = computed(() => {
  const names = new Map<string, number>()
  const dirs = new Map<string, number>()
  for (const { plan } of rows.value) {
    const name = plan.outputName.normalize('NFKC').toUpperCase()
    names.set(name, (names.get(name) ?? 0) + 1)
    if (!dirs.has(plan.directory)) dirs.set(plan.directory, dirs.size + 1)
  }
  return rows.value.map(({ plan }) =>
    (names.get(plan.outputName.normalize('NFKC').toUpperCase()) ?? 0) > 1 ? dirs.get(plan.directory) : null,
  )
})
function marker(path: string) {
  const dir = path.slice(0, Math.max(path.lastIndexOf('/'), path.lastIndexOf('\\')) + 1)
  const number = folderLabels.value.get(dir)
  return number ? tr('目录 ' + number, 'Folder ' + number) + ' · ' : ''
}
</script>

<template>
  <section id="read-batch" class="card batch" aria-labelledby="batch-title">
    <header>
      <h3 id="batch-title">
        <ListChecks :size="19" aria-hidden="true" />{{ tr('分组归档清单', 'ZIP queue planner') }}
        <span class="count">{{ rows.length }} / {{ MAX_READ_BATCH }}</span>
      </h3>
      <div v-if="rows.length" class="actions">
        <button
          type="button"
          id="batch-paths"
          class="btn sm"
          :aria-pressed="reveal"
          @click="reveal = !reveal"
        >
          <component :is="reveal ? EyeOff : Eye" :size="15" aria-hidden="true" />{{
            reveal ? tr('隐藏路径', 'Hide paths') : tr('核对路径', 'Review paths')
          }}
        </button>
        <button
          v-if="!unknown"
          type="button"
          id="batch-clear"
          class="btn sm ghost"
          :disabled="disabled || busy"
          @click="clear"
        >
          {{ tr('清空本页清单', 'Clear list') }}
        </button>
      </div>
    </header>
    <p class="note">
      {{
        tr(
          '每组单端或双端文件单独打包，不自动配对。离开本页后，未提交的清单和查询凭据将丢失。',
          'One ZIP per group. No automatic pairing. Leaving this page discards drafts and lookup keys.',
        )
      }}
    </p>
    <p v-if="typeof next === 'string' && !blocked" id="batch-error" role="status">{{ issue(next) }}</p>
    <template v-if="rows.length">
      <ol>
        <li v-for="(row, i) in rows" :key="row.key" data-test="batch-row" :data-state="row.state">
          <div class="inputs">
            <strong
              ><span class="num">{{ i + 1 }}</span>
              {{ row.plan.second ? tr('双端', 'Paired') : tr('单端', 'Single') }}</strong
            >
            <span
              v-for="(f, k) in row.plan.second ? [row.plan.first, row.plan.second] : [row.plan.first]"
              :key="f.id"
            >
              <b>R{{ k + 1 }}</b> <bdi>{{ reveal ? f.path : marker(f.path) + brief(f.display_name) }}</bdi> ·
              {{ bytes(f.byte_size) }}
            </span>
          </div>
          <div class="output">
            <strong
              ><FileArchive :size="15" aria-hidden="true" /> <bdi>{{ row.plan.outputName }}</bdi></strong
            >
            <span v-if="reveal"
              ><bdi>{{ row.plan.directory }}</bdi></span
            >
            <span v-else-if="outputFolders[i]" data-test="batch-target">
              {{ tr('输出目录', 'Output folder') }} {{ outputFolders[i] }}
            </span>
            <span
              >{{ tr('预计', 'Est.') }} {{ bytes(row.plan.estimate) }} · {{ tr('参考', 'Reference') }}
              {{ row.plan.reference ? brief(row.plan.reference.name) : tr('无', 'None') }}</span
            >
            <span v-if="reveal && row.plan.reference"
              ><bdi>{{ row.plan.reference.fasta_path }}</bdi></span
            >
          </div>
          <div class="actions">
            <router-link
              v-if="row.jobId"
              class="btn sm"
              data-test="batch-job"
              :to="{ path: '/jobs', query: { group: 'archive', id: row.jobId } }"
            >
              {{ tr('已提交', 'Submitted') }} ·
              {{ row.jobState ? t('jobs.state.' + row.jobState) : tr('到任务中心核对', 'Check Jobs') }} ·
              {{ row.jobId.slice(0, 8) }}
            </router-link>
            <button
              v-else-if="row.state === 'unknown'"
              data-test="batch-recheck"
              class="btn sm"
              type="button"
              :disabled="disabled || busy"
              @click="run(row)"
            >
              {{ currentLookup ? tr('核对中…', 'Checking…') : tr('核对原请求', 'Check original request') }}
            </button>
            <span v-else-if="row.state === 'sending'" role="status">{{
              tr('核对并提交中…', 'Checking and sending…')
            }}</span>
            <button
              v-else
              type="button"
              data-test="batch-remove"
              class="btn sm ghost"
              :aria-label="tr('移除第 ' + (i + 1) + ' 组', 'Remove group ' + (i + 1))"
              :disabled="disabled || busy"
              @click="remove(row)"
            >
              {{ tr('移除', 'Remove') }}
            </button>
          </div>
          <p v-if="row.reason" role="alert">{{ reason(row.reason) }}</p>
        </li>
      </ol>
      <div class="summary">
        <strong role="status"
          >{{ tr('已提交', 'Submitted') }} {{ submitted }} / {{ rows.length }} ·
          {{ tr('全部预估', 'All groups est.') }} {{ bytes(estimate) }}</strong
        >
        <router-link :to="{ path: '/jobs', query: { group: 'archive' } }"
          >{{ tr('查看归档任务', 'View archive jobs') }} →</router-link
        >
      </div>
      <p class="note">
        {{
          tr(
            '按顺序提交，任务可能同时运行。各目录请留足空间。提交不代表完成，清空清单不会取消任务。',
            'Sent in order. Jobs may run concurrently. Check space in each folder. Submission is not completion. Clearing the list does not cancel jobs.',
          )
        }}
      </p>
      <div v-if="spacePlan.items.length && !blocked">
        <div class="note" v-if="submitted">
          {{
            tr(
              '空间检查只包含尚未提交的组。已开始的任务还会占用磁盘。',
              'Space check covers unsent groups only. Running jobs can still use disk space.',
            )
          }}
        </div>
        <ArchiveSpace
          :items="spacePlan.items"
          :labels="spacePlan.labels"
          :preview-key="live.filesTick + ',' + live.refsTick"
          :disabled="disabled || busy || editing || blocked"
        />
      </div>
      <p v-if="stopped && !blocked" role="status">
        {{
          tr(
            '已停止后续提交。已发出的请求仍可能入队。',
            'Stopped further submissions. Requests already sent may still be queued.',
          )
        }}
      </p>
      <div v-if="unknown" class="footer">
        <label
          ><input id="batch-reviewed" type="checkbox" v-model="reviewed" :disabled="disabled || busy" />
          {{
            tr(
              '我已在任务中心人工核对，了解清空后将无法在此查询原请求。',
              'I checked Jobs manually and understand that clearing this list removes the original lookup key.',
            )
          }}</label
        >
        <button
          id="batch-discard"
          type="button"
          class="btn danger"
          :disabled="disabled || busy || !reviewed"
          @click="clear"
        >
          {{ tr('放弃整份清单', 'Discard entire list') }}
        </button>
      </div>
      <div class="footer" v-if="(drafts.length && !blocked) || (busy && !currentLookup)">
        <p v-if="editing" role="status" id="batch-editing">
          {{
            tr(
              '上方还有未加入的一组，请先加入或清空选择。',
              'One group above has not been added. Add it or clear the selection first.',
            )
          }}
        </p>
        <label
          ><input
            type="checkbox"
            id="batch-confirm"
            v-model="confirmed"
            :disabled="disabled || busy || editing"
          />
          {{
            tr(
              '我已逐组核对输入、配对和输出。ZIP 未加密，参考仅记录摘要，不验证匹配。',
              'I reviewed each input, pairing and output. ZIPs are not encrypted. Only a reference digest is kept. Compatibility is not verified.',
            )
          }}
        </label>
        <button v-if="busy" type="button" id="batch-stop" class="btn" :disabled="stopped" @click="stop">
          <Square :size="14" aria-hidden="true" />{{ tr('停止后续提交', 'Stop sending') }}
        </button>
        <button
          v-else
          type="button"
          id="batch-submit"
          class="btn primary"
          :disabled="!canSubmit"
          @click="run()"
        >
          <Play :size="15" aria-hidden="true" />{{
            tr('提交 ' + drafts.length + ' 组', 'Submit ' + drafts.length + ' ZIPs')
          }}
        </button>
      </div>
    </template>
  </section>
</template>

<style scoped>
.batch {
  min-width: 0;
  padding: clamp(12px, 2vw, 22px);
  overflow-wrap: anywhere;
  container-type: inline-size;
}
header,
h3,
.actions,
.summary,
.footer {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 8px;
}
#batch-editing {
  flex-basis: 100%;
  margin: 0;
  font-weight: 600;
}
header,
.summary,
.footer {
  justify-content: space-between;
}
h3,
p,
ol {
  margin: 0;
}
h3 {
  font-size: 1.03rem;
}
h3 svg,
.output svg,
b,
.summary a {
  color: var(--primary);
}
.num,
.count {
  color: var(--primary);
  background: var(--primary-soft);
  border-radius: 8px;
  padding: 3px 8px;
  font-size: 0.82rem;
  font-variant-numeric: tabular-nums;
}
.note,
li span {
  color: var(--text-2);
  font-size: 0.86rem;
  line-height: 1.55;
}
p {
  margin-top: 8px;
}
ol {
  list-style: none;
  padding: 0;
  margin: 14px 0;
  border-block: 1px solid var(--border);
}
li {
  display: grid;
  grid-template-columns: minmax(0, 1fr) minmax(0, 1fr) auto;
  gap: 12px;
  align-items: center;
  padding: 14px 0;
}
li + li {
  border-top: 1px solid var(--border);
}
.inputs,
.output {
  display: grid;
  gap: 4px;
  min-width: 0;
  font-size: 0.91rem;
}
.actions {
  justify-content: flex-end;
  min-width: 0;
}
.btn {
  white-space: normal;
  height: auto;
  min-height: 34px;
  max-width: 100%;
  text-align: center;
}
.output svg {
  vertical-align: middle;
}
[role='alert'],
#batch-error {
  grid-column: 1/-1;
  color: var(--danger);
}
.footer {
  margin-top: 14px;
  padding: 12px;
  border-radius: 12px;
  background: var(--primary-soft);
  gap: 14px;
}
label {
  flex: 1 1 300px;
  font-size: 0.9rem;
  line-height: 1.55;
  cursor: pointer;
}
input {
  vertical-align: middle;
  accent-color: var(--primary);
}
@container (max-width:710px) {
  li {
    grid-template-columns: minmax(0, 1fr);
    gap: 8px;
  }
  .actions {
    justify-content: flex-start;
  }
  .footer .btn {
    width: 100%;
  }
}
</style>
