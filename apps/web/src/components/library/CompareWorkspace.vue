<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onDeactivated, ref, shallowRef, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { Fingerprint, Square } from 'lucide-vue-next'
import { request } from '../../api/client'
import type { FileDetail, FileRecord } from '../../api/types'
import { useApp } from '../../stores/app'
import { useLive } from '../../stores/live'
import { bytes } from '../../utils/format'
import { useDeliveryQueue } from '../personal/deliveryQueue'
import { checkable } from '../personal/deliveryReview'
import JobProgress from '../JobProgress.vue'
import FileCompare from './FileCompare.vue'
import { available } from './fileCompare'

const props = defineProps<{ ids: [string, string] }>()
const emit = defineEmits<{ close: []; inspect: [id: string, origin: EventTarget | null] }>()
const { locale } = useI18n()
const l = (zh: string, en: string) => locale.value === 'en' ? en : zh
const app = useApp()
const live = useLive()
const compare = ref<InstanceType<typeof FileCompare>>()
const planPanel = ref<HTMLElement>()
const trigger = ref<HTMLButtonElement>()
const statusPanel = ref<HTMLElement>()

// The page retains only the minimum identity needed to compare re-registrations.
// No path, SAM header, names or supplied digest is part of the job request.
function capture(f: FileRecord) {
  return { id: f.id, format: f.format, byte_size: f.byte_size, mtime: f.mtime, created_at: f.created_at }
}
type Registration = ReturnType<typeof capture>
function current(original: Registration, file?: FileRecord) {
  return !!file && available(file) && checkable(file) && original.id === file.id &&
    original.format === file.format && original.byte_size === file.byte_size &&
    original.mtime === file.mtime && original.created_at === file.created_at
}
type Phase = 'idle' | 'preview' | 'running' | 'stopped' | 'conflict' | 'uncertain' | 'failed' | 'match' | 'different' | 'expired'
const phase = ref<Phase>('idle')
const disputed = ref(false)
const plan = shallowRef<[Registration, Registration]>()
const step = ref(0)
const stopped = ref(false)
const jobIds = ref<string[]>([])
const running = computed(() => phase.value === 'running')
let generation = 0
let lifetime: number | undefined
let lastCheck: AbortController | undefined
let measurement: string | undefined
let registered: string | undefined

// Reuse delivery's guarded submit/poll path. Never start B on a missing,
// cancelled, ambiguous, failed or unexpected result for A.
const queue = useDeliveryQueue({
  async valid(id, signal) {
    const expected = plan.value?.[step.value]
    if (!running.value || !live.connected || !expected || id !== expected.id) return false
    const detail = await request<FileDetail>('GET', '/api/v1/files/' + id, undefined, signal)
    if (signal.aborted || !current(expected, detail?.file)) return false
    // valid() also runs *after* a completed job. A conflict may be
    // rechecked, but may never certify the measurement we just made.
    registered = detail.checksum_conflict === true ? undefined : detail.file.sha256?.toLowerCase()
    return true
  },
  result() {},
  singleResult(id, kind, value) {
    if (id === plan.value?.[step.value]?.id && kind === 'sha256' && typeof value === 'string') measurement = value
  },
})
const { job } = queue

function invalidate(next: Phase = 'idle') {
  generation++
  window.clearTimeout(lifetime)
  lastCheck?.abort()
  lastCheck = undefined
  measurement = undefined
  registered = undefined
  queue.reset()
  plan.value = undefined
  jobIds.value = []
  stopped.value = false
  step.value = 0
  phase.value = next
}
function leave() {
  invalidate()
  disputed.value = false
}
onBeforeUnmount(leave)
onDeactivated(leave)
watch([() => props.ids[0], () => props.ids[1], () => app.auth, () => app.auth?.authenticated], leave, { flush: 'sync' })
watch(() => live.connected, connected => {
  // Repeated disconnects cannot tell us whether a lost submission ran.
  // Keep retries blocked until the user acknowledges the job history.
  if (connected || phase.value === 'uncertain') return
  if (running.value) {
    disputed.value = true
    invalidate('uncertain')
  } else if (phase.value !== 'idle') {
    invalidate('expired')
  }
}, { flush: 'sync' })
watch(() => live.filesTick, () => {
  // Our own jobs publish files_changed. A final pair of GETs below rechecks
  // both records. Do not silently reuse consent after a preflight change.
  if (phase.value === 'preview' || phase.value === 'match' || phase.value === 'different') invalidate('expired')
}, { flush: 'sync' })

function preview(files: [FileRecord, FileRecord]) {
  if (running.value || !live.connected || !app.auth?.authenticated || phase.value === 'uncertain') return
  if (!files.every((f,i) => checkable(f) && available(f) && f.id === props.ids[i]) ||
      files[0].id === files[1].id || !Number.isSafeInteger(files[0].byte_size + files[1].byte_size)) {
    invalidate('expired')
    return
  }
  invalidate('preview')
  plan.value = [capture(files[0]), capture(files[1])]
  lifetime = window.setTimeout(() => invalidate('expired'), 60000)
  nextTick(() => planPanel.value?.focus())
}
function dismiss() {
  invalidate()
  nextTick(() => trigger.value?.focus())
}
async function confirm() {
  const sources = plan.value
  if (phase.value !== 'preview' || !sources || !live.connected || !app.auth?.authenticated) return
  phase.value = 'running'
  window.clearTimeout(lifetime)
  nextTick(() => statusPanel.value?.focus())
  const turn = generation
  const results: string[] = []
  let end: Phase = 'failed'
  try {
    for (const [index, file] of sources.entries()) {
      if (turn !== generation || stopped.value) { end = 'stopped'; return }
      step.value = index
      measurement = undefined
      registered = undefined
      await queue.runSingle(file.id, 'sha256')
      if (turn !== generation) return
      const state = queue.state.value
      if (job.value && jobIds.value.includes(job.value.id)) {
        end = 'uncertain'
        return
      }
      if (job.value) jobIds.value.push(job.value.id)
      if (state !== 'completed' || !measurement || !job.value) {
        end = state === 'uncertain' ? 'uncertain' : state === 'conflict' || state === 'changed' ? 'conflict'
          : state === 'cancelled' || state === 'stopped' ? 'stopped' : 'failed'
        return
      }
      if (registered !== measurement) { end = 'conflict'; return }
      results.push(measurement)
    }
    const controller = new AbortController()
    lastCheck = controller
    const revision = live.filesTick
    lifetime = window.setTimeout(() => controller.abort(), 20000)
    const stoppedCheck = new Promise<never>((_, reject) => {
      controller.signal.addEventListener('abort', () => reject(new Error()), { once: true })
    })
    const details = await Promise.race([
      Promise.all(sources.map(f => request<FileDetail>(
        'GET', '/api/v1/files/' + f.id, undefined, controller.signal,
      ))),
      stoppedCheck,
    ])
    if (turn !== generation) return
    if (controller.signal.aborted || revision !== live.filesTick ||
        !details.every((d,i) => current(sources[i], d?.file) && !d.checksum_conflict &&
          d.file.sha256?.toLowerCase() === results[i])) {
      end = 'conflict'
      return
    }
    end = results[0] !== results[1] ? 'different' :
      sources[0].byte_size === sources[1].byte_size ? 'match' : 'conflict'
  } catch {
    end = 'failed'
  } finally {
    if (turn === generation) {
      window.clearTimeout(lifetime)
      lastCheck?.abort()
      lastCheck = undefined
      plan.value = undefined
      measurement = undefined
      registered = undefined
      phase.value = end
      disputed.value = end !== 'match' && end !== 'different'
      if (end !== 'uncertain') compare.value?.refresh()
      if (!disputed.value) lifetime = window.setTimeout(() => invalidate('expired'), 300000)
    }
  }
}
function stop() {
  if (!running.value || step.value !== 0) return
  stopped.value = true
  queue.stop()
}
const message = computed(() => {
  switch (phase.value) {
    case 'match': return l('两份已重读，本次 SHA-256 一致。请保留原件。', 'Both files were read again. The hashes match. Keep the originals.')
    case 'different': return l('两份已重读，本次 SHA-256 不同。', 'Both files were read again. The hashes differ.')
    case 'stopped': return l('复核已停止，没有得出两份文件的结论。', 'Recheck stopped without a comparison.')
    case 'uncertain': return l('连接或任务状态不明。请先到任务中心核对，避免重复提交。', 'An earlier job may still be running. Check Jobs before retrying.')
    case 'conflict': return l('文件或登记与记录冲突。请检查原件及任务记录。', 'A file or registration conflicted with its records. Check originals and jobs.')
    case 'failed': return l('复核未完成，未得出结论。请检查任务记录。', 'Recheck incomplete. Check job history before trying again.')
    case 'expired': return l('记录可能已变化。请重新查看两份文件后再复核。', 'The snapshot expired. Review both files again.')
    default: return ''
  }
})
function inspect(id: string) { emit('inspect', id, document.activeElement) }
</script>

<template>
  <FileCompare ref="compare" :ids="ids" :disputed="disputed" @close="emit('close')" @inspect="inspect">
    <template #actions="{ files }">
      <div v-if="!running && phase !== 'preview' && phase !== 'uncertain'" class="ask">
        <button class="btn" ref="trigger" data-test="compare-rehash" @click="preview(files)">
          <Fingerprint :size="16" />{{ l('重新计算两份 SHA-256', 'Recompute both SHA-256 checksums') }}
        </button>
      </div>
    </template>
  </FileCompare>
  <section v-if="phase === 'preview' && plan" ref="planPanel" class="card reading" data-test="compare-plan"
    tabindex="-1" @keydown.esc.prevent="dismiss">
    <h3>{{ l('复核原件', 'Recheck originals') }} · {{ bytes(plan[0].byte_size + plan[1].byte_size) }}</h3>
    <div class="row wrap num"><span v-for="(f,i) in plan" :key="f.id">{{ i ? 'B' : 'A' }} · {{ bytes(f.byte_size) }}</span></div>
    <p>{{ l('将依次完整读取 A 和 B。大文件可能耗时很长，任务与校验记录会保存在本机或 NAS。关闭对比或离开页面会停止后续提交，已经提交的任务请到任务中心取消。',
      'A and B will be read in full, one at a time. Large files may take a while. Jobs and checksums are saved locally or on your NAS. Closing this comparison stops further submissions. Cancel submitted tasks in Jobs.') }}</p>
    <div class="row wrap">
      <button class="btn" data-test="compare-dismiss" @click="dismiss">{{ l('取消', 'Cancel') }}</button>
      <button class="btn primary" data-test="compare-confirm" @click="confirm">{{ l('确认读取两份', 'Read both files') }}</button>
    </div>
  </section>
  <section v-else-if="phase !== 'idle'" ref="statusPanel" tabindex="-1" class="card reading"
    data-test="compare-check-state" :data-state="phase">
    <div v-if="running" class="stack">
      <h3 role="status">{{ l('正在复核', 'Rechecking') }} {{ step ? 'B' : 'A' }} · {{ step + 1 }}/2</h3>
      <JobProgress v-if="job" :job="job" />
      <div class="row wrap">
        <button v-if="!step" class="btn sm" data-test="compare-stop" :disabled="stopped" @click="stop">
          <Square :size="13" />{{ stopped ? l('已停止后续', 'Next job stopped') : l('停止后续', 'Stop after this job') }}
        </button>
        <RouterLink class="btn sm" :to="job ? { path: '/jobs', query: { id: job.id } } : '/jobs'">
          {{ l('到任务中心查看或取消', 'View or cancel in Jobs') }}
        </RouterLink>
      </div>
      <small>{{ l('离开本页会停止后续提交。', 'Leaving this page stops further submissions.') }}</small>
    </div>
    <template v-else>
      <strong role="status">{{ message }}</strong>
      <div class="row wrap">
        <RouterLink v-for="(id, i) in jobIds" :key="id" class="btn sm" :to="{ path: '/jobs', query: { id } }">
          {{ l('查看任务', 'View job') }} {{ i ? 'B' : 'A' }}
        </RouterLink>
        <RouterLink v-if="!jobIds.length && phase !== 'expired'" class="btn sm" to="/jobs">{{ l('任务中心', 'Jobs') }}</RouterLink>
        <button class="btn sm ghost" @click="dismiss">{{ phase === 'uncertain' ? l('已核实任务状态', 'I checked Jobs') : l('收起', 'Dismiss') }}</button>
      </div>
    </template>
  </section>
</template>

<style scoped>
.ask .btn, .reading .btn { white-space: normal; height: auto; min-height: 36px; padding-block: 7px; overflow-wrap: anywhere; }
.reading { margin-top: 10px; display: grid; gap: 10px; scroll-margin-block: 90px; }
h3, p { margin: 0; }
.reading[data-state="match"] strong { color: var(--success); }
.reading[data-state="different"] strong, .reading[data-state="conflict"] strong { color: var(--warning); }
p, small { color: var(--text-2); line-height: 1.6; }
</style>
