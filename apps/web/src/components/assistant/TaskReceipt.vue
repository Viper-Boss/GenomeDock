<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { computed, onBeforeUnmount, ref, shallowRef, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { CheckCircle2, CircleAlert, LoaderCircle, RotateCcw, Square } from 'lucide-vue-next'
import JobAction from '../JobAction.vue'
import Modal from '../Modal.vue'
import { api } from '../../api/client'
import type { Job, WorkflowRecord } from '../../api/types'
import { useApp } from '../../stores/app'
import { bytes } from '../../utils/format'
import { safeJob, runRecord, validId } from './results'
import type { ActionKind } from './action'
const props = defineProps<{ active: boolean; id: string; kind: ActionKind | 'run_qc' }>()
const emit = defineEmits<{ settled: [success: boolean, output?: string]; detail: [id: string] }>()
const { locale, t } = useI18n()
const app = useApp()
const l = (zh: string, en: string) => (locale.value === 'en' ? en : zh)
const workflow = computed(() => props.kind === 'run_qc')
const session = app.auth
const available = computed(
  () => props.active && app.auth === session && session?.authenticated === true && validId(props.id),
)
const loading = ref(false)
const unavailable = ref(false)
const asking = ref(false)
const cancelling = ref(false)
const cancelledRequest = ref(false)
const unknownCancel = ref(false)
const job = shallowRef<Job>()
const completedSteps = ref(0)
const stageCount = ref(0)
const state = ref<string>('')
const finished = ref(false)
const verified = ref(false)
const reveal = ref(false)
let controller: AbortController | undefined
let next: number | undefined
let deadline: number | undefined
function done(pass: boolean, id?: string) {
  if (finished.value) return
  asking.value = false
  finished.value = true
  verified.value = pass
  // A cancellation can race a completed workflow. Its report remains
  // inspectable, but the user asked us to stop the remaining steps.
  emit('settled', pass && !cancelledRequest.value, id)
}
const info = computed(() => (job.value ? safeJob(job.value) : undefined))
const pct = computed(() => {
  if (verified.value) return 100
  if (workflow.value)
    return stageCount.value ? Math.floor((completedSteps.value * 100) / stageCount.value) : null
  return info.value?.progress != null ? Math.floor(info.value.progress * 100) : null
})
const stateText = computed(() => {
  if (unavailable.value) return l('暂时无法核实状态', 'Status unavailable')
  if (!state.value) return l('正在查询', 'Checking')
  if (info.value?.check === 'pass') return l('结构快检通过', 'Structure check passed')
  if (info.value?.check === 'fail') return l('结构快检未通过', 'Structure check failed')
  if (info.value?.check === 'computed')
    return l('已计算，等待与交付方核对', 'Computed. Compare with a trusted digest.')
  if (finished.value && state.value === 'completed' && !verified.value)
    return l('未能确认结果', 'Result not verified')
  if (state.value === 'pending') return l('已排队', 'Queued')
  return t('jobs.state.' + state.value)
})
function updateJob(j: Job) {
  if (j?.id !== props.id || j?.kind !== props.kind) throw Error()
  const s = safeJob(j)
  state.value = s.state
  // JobAction renders its title in the confirmation dialog. Keep names out
  // of the assistant even with older service versions.
  job.value = { ...j, title: '#' + props.id.slice(0, 8) }
  if (['completed', 'cancelled', 'failed', 'interrupted'].includes(j.state)) {
    let ok = j.state === 'completed' && !j.error_message && !j.error_code
    const hash = (value: unknown) => typeof value === 'string' && /^[0-9a-f]{64}$/i.test(value)
    if (j.kind === 'quickcheck') ok &&= s.check === 'pass'
    else if (j.kind === 'sha256') ok &&= s.check === 'computed'
    else {
      ok &&= hash(j.result?.sha256) && !!s.size
      if (j.kind === 'reads_cram') ok &&= hash(j.result?.index_sha256) && validId(j.result?.output_file_id)
    }
    done(ok, ok && j.kind === 'reads_cram' ? j.result.output_file_id : undefined)
  }
}
const flowStates = new Set(['pending', 'running', 'completed', 'cancelled', 'failed'])
function updateFlow(w: WorkflowRecord) {
  if (
    w?.id !== props.id ||
    w.template_id !== 'genome_qc' ||
    !Array.isArray(w.steps) ||
    !w.steps.length ||
    !flowStates.has(w.state) ||
    w.steps.some((s, i) => s?.workflow_id !== props.id || s.step_index !== i || !flowStates.has(s.state))
  )
    throw Error()
  state.value = w.state
  stageCount.value = w.steps.length
  completedSteps.value = w.steps.filter((s) => s.state === 'completed').length
  if (['completed', 'failed', 'cancelled'].includes(w.state)) {
    unknownCancel.value = false
    done(w.state === 'completed' && !!runRecord(w))
  } else if (cancelledRequest.value) unknownCancel.value = true
}
function stopPolling() {
  window.clearTimeout(next)
  window.clearTimeout(deadline)
  controller?.abort()
  controller = undefined
  loading.value = cancelling.value = false
}
function schedule() {
  if (available.value && !finished.value) next = window.setTimeout(() => poll(), 1600)
}
function updated(latest: Job) {
  if (
    !available.value ||
    workflow.value ||
    finished.value ||
    latest?.id !== props.id ||
    latest.kind !== props.kind
  )
    return
  // JobAction has already rechecked the job. A GET issued before the
  // confirmation must not bring back the cancel button or stale progress.
  stopPolling()
  try {
    updateJob(latest)
    schedule()
  } catch {
    unavailable.value = true
  }
}
async function poll(cancel = false) {
  if (!available.value || finished.value || cancelling.value || (loading.value && !cancel)) return
  if (cancel && (!workflow.value || !asking.value || cancelledRequest.value)) return
  stopPolling()
  const source = '/api/v1/' + (workflow.value ? 'workflows/' : 'jobs/') + props.id
  const ctrl = (controller = new AbortController())
  deadline = window.setTimeout(() => ctrl.abort(), 15000)
  loading.value = true
  if (cancel) {
    cancelling.value = true
    cancelledRequest.value = true
    asking.value = false
  }
  try {
    const data = cancel
      ? await api.post<WorkflowRecord>(source + '/cancel', {}, ctrl.signal)
      : await api.get<WorkflowRecord | Job>(source, ctrl.signal)
    if (controller !== ctrl || !available.value) return
    if (ctrl.signal.aborted) throw Error()
    unavailable.value = false
    if (workflow.value) updateFlow(data as WorkflowRecord)
    else updateJob(data as Job)
  } catch {
    if (controller !== ctrl || !available.value) return
    unavailable.value = true
    if (cancel) unknownCancel.value = true
    asking.value = false
  } finally {
    if (controller === ctrl) {
      window.clearTimeout(deadline)
      controller = undefined
      loading.value = cancelling.value = false
      if (!unavailable.value || cancel) schedule()
    }
  }
}
function clear() {
  stopPolling()
  reveal.value = false
  asking.value = false
  job.value = undefined
  completedSteps.value = stageCount.value = 0
  state.value = ''
  unavailable.value = finished.value = verified.value = false
  cancelledRequest.value = unknownCancel.value = false
}
watch(
  [() => props.kind, () => props.id, available],
  () => {
    clear()
    if (available.value) void poll()
  },
  { immediate: true },
)
onBeforeUnmount(clear)
</script>
<template>
  <section
    v-if="available"
    class="receipt"
    data-test="assistant-progress"
    :data-state="unavailable ? 'unknown' : state"
  >
    <div class="title">
      <CheckCircle2 v-if="verified" :size="18" class="pass" />
      <CircleAlert v-else-if="finished || unavailable" :size="18" class="fail" />
      <LoaderCircle v-else :size="18" class="turn" />
      <b role="status">{{ stateText }}</b
      ><span class="num small muted">#{{ id.slice(0, 8) }}</span>
      <span class="spacer" />
      <button v-if="unavailable" type="button" class="btn sm" :disabled="loading" @click="poll()">
        <RotateCcw :size="14" />{{ l('重查', 'Check again') }}
      </button>
      <template v-else-if="!finished">
        <button
          v-if="workflow && state"
          type="button"
          class="btn sm"
          :disabled="cancelledRequest"
          data-test="assistant-cancel"
          @click="asking = true"
        >
          <Square :size="13" />{{
            cancelledRequest ? l('已请求取消', 'Cancellation requested') : l('取消任务', 'Cancel task')
          }}
        </button>
        <JobAction v-else-if="job" :job="job" :discarded="true" @updated="updated" />
      </template>
      <button
        v-else-if="!workflow || verified"
        type="button"
        class="btn ghost sm"
        @click="emit('detail', id)"
      >
        {{ workflow ? l('查看报告', 'Report') : l('查看详情', 'Details') }} →
      </button>
    </div>
    <div class="small muted" v-if="unknownCancel">
      {{
        l('未确认是否已收到取消请求。不会重复发送。', 'Cancellation is unconfirmed. It will not be resent.')
      }}
    </div>
    <template v-if="!finished && !unavailable">
      <div class="progress" :class="{ indeterminate: pct === null }">
        <div :style="{ width: (pct ?? 0) + '%' }" />
      </div>
      <small v-if="workflow && stageCount"
        >{{ completedSteps }} / {{ stageCount }} {{ l('步完成', 'steps complete') }}</small
      >
      <small v-else-if="pct !== null">{{ job?.progress_kind === 'estimated' ? '≈ ' : '' }}{{ pct }}%</small>
    </template>
    <template v-if="verified">
      <div v-if="cancelledRequest" class="small muted">
        {{
          l(
            '质控已完成，后续步骤已停止。可手动查看报告。',
            'QC finished before cancellation. Remaining steps stopped. You can open the report.',
          )
        }}
      </div>
      <div class="small muted" v-if="info?.size">
        {{ l('成品大小', 'Output size') }} · {{ bytes(info.size) }}
        {{ kind === 'reads_cram' ? '+ CRAI' : '' }}
      </div>
      <div v-if="info?.check === 'computed'">
        <button
          type="button"
          class="btn sm"
          data-test="assistant-digest"
          :aria-expanded="reveal"
          @click="reveal = !reveal"
        >
          {{ reveal ? l('隐藏摘要', 'Hide digest') : l('显示 SHA-256', 'Reveal SHA-256') }}
        </button>
        <code v-if="reveal">{{ job?.result.sha256 }}</code>
      </div>
    </template>
    <p v-else-if="finished" class="small muted">
      {{ l('已停止后续步骤。请核对任务中心的记录。', 'Remaining steps stopped. Check the job center.') }}
    </p>
    <Modal
      v-if="asking && !finished"
      :title="l('取消这次质控？', 'Cancel this workflow?')"
      @close="asking = false"
    >
      <p>
        {{
          l(
            '已完成的步骤仍会保留，后续图表和报告将停止。',
            'Completed steps will stay in history. Pending charts and reports will stop.',
          )
        }}
      </p>
      <template #footer>
        <button type="button" class="btn" @click="asking = false">{{ l('继续运行', 'Keep running') }}</button>
        <button type="button" class="btn danger" @click="poll(true)">
          {{ l('确认取消', 'Cancel workflow') }}
        </button>
      </template>
    </Modal>
  </section>
</template>
<style scoped>
.receipt {
  display: grid;
  gap: 11px;
  min-width: 0;
  padding: 16px 18px;
  border: 1px solid var(--border);
  background: var(--card);
  border-radius: 18px;
}
.title {
  display: flex;
  gap: 8px;
  align-items: center;
  flex-wrap: wrap;
  font-size: 14px;
}
.title svg {
  flex: none;
}
.receipt p {
  margin: 0;
}
.pass {
  color: var(--success);
}
.fail {
  color: var(--warning);
}
.turn {
  color: var(--primary);
  animation: rotate 1.4s linear infinite;
}
code {
  display: block;
  overflow-wrap: anywhere;
  margin-top: 8px;
  font-size: 13px;
  user-select: all;
}
@keyframes rotate {
  to {
    transform: rotate(360deg);
  }
}
@media (prefers-reduced-motion: reduce) {
  .turn {
    animation: none;
  }
}
</style>
