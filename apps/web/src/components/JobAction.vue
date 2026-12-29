<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, ref, shallowRef, useId, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { Eraser, ShieldCheck, Square } from 'lucide-vue-next'
import { api, type ApiError } from '../api/client'
import type { Job } from '../api/types'

const props = defineProps<{ job: Job; checkpointBusy?: boolean; discarded?: boolean }>()
const emit = defineEmits<{ updated: [Job]; discarded: [] }>()
const { locale } = useI18n()
const l = (zh: string, en: string) => (locale.value === 'en' ? en : zh)
const label = useId()
const trigger = ref<HTMLButtonElement>()
const dialog = ref<HTMLDialogElement>()
const back = ref<HTMLButtonElement>()
const confirm = ref<HTMLButtonElement>()
const busy = ref(false)
const failure = ref<'conflict' | 'unknown' | 'unavailable' | null>(null)
const target = shallowRef<{ id: string; action: 'cancel' | 'discard'; checkpoint?: string }>()
let timer: number | undefined

function actionFor(j: Job) {
  if (['completed', 'failed', 'cancelled', 'interrupted'].includes(j.state)) {
    if (
      j.params?.checkpoint_id &&
      !j.result?.checkpoint?.cleaned &&
      !props.discarded &&
      !props.checkpointBusy
    )
      return 'discard'
  } else if (
    j.stage !== 'publishing' &&
    [
      'created',
      'validating',
      'waiting_space',
      'waiting_reference',
      'queued',
      'running',
      'verifying',
    ].includes(j.state)
  )
    return 'cancel'
}
const action = computed(() => actionFor(props.job))
const publishing = computed(
  () => props.job.stage === 'publishing' && ['running', 'verifying'].includes(props.job.state),
)
const discard = computed(() => action.value === 'discard')
const text = computed(() =>
  discard.value ? l('清除断点', 'Discard checkpoints') : l('取消任务', 'Cancel task'),
)
const message = computed(() => {
  if (failure.value === 'conflict')
    return discard.value
      ? l(
          '断点可能正在使用，或目录中有无法确认归属的文件。请等关联任务结束后再试，勿手动删除未知文件。',
          'These checkpoints may be busy or contain unrecognized files. Wait for related tasks to finish. Leave unknown files in place.',
        )
      : l(
          '任务状态已变化，无法取消。请查看最新进度。',
          'The task changed and can no longer be cancelled. Check its progress.',
        )
  if (failure.value === 'unknown')
    return l(
      '未收到操作结果。请先刷新任务状态，再决定是否重试。',
      'The outcome is unknown. Refresh the task before trying again.',
    )
  if (failure.value)
    return l(
      '无法确认任务当前状态，未提交操作。请刷新后再试。',
      'Could not check the task. No change was requested. Refresh and try again.',
    )
  if (discard.value)
    return l(
      '此任务和所有重试共用的分段会被永久删除。下次重试将从头开始。',
      'Saved segments shared by this task and all retries will be permanently deleted. The next retry will start over.',
    )
  if (target.value?.checkpoint)
    return l(
      '任务会停止。已保存的分段可能包含个人数据，将留在本机，可在任务结束后另行清除。',
      'The task will stop. Saved segments may contain personal data and will remain on this device until cleared.',
    )
  return l(
    '将请求停止任务并清理临时文件。再次运行时需从头开始。',
    'Request a stop and clean up temporary files. Running this task again starts from the beginning.',
  )
})

function reset(restore = false) {
  window.clearTimeout(timer)
  target.value = undefined
  busy.value = false
  failure.value = null
  dialog.value?.close?.()
  if (restore) trigger.value?.focus()
}
function close() {
  if (!busy.value) reset(true)
}
// Reject late responses after a selection change or an SSE update. A cancel
// confirmation must never become a discard action when the task stops.
watch(
  [
    () => props.job.id,
    () => props.job.kind,
    () => props.job.params?.reference_id,
    () => props.job.params?.checkpoint_id,
    action,
  ],
  () => reset(),
  { flush: 'sync' },
)
onBeforeUnmount(() => reset())
async function open() {
  if (!action.value || target.value) return
  const current = {
    id: props.job.id,
    action: action.value,
    checkpoint: props.job.params?.checkpoint_id,
  } as const
  target.value = current
  await nextTick()
  if (target.value !== current) return
  if (dialog.value?.showModal) dialog.value.showModal()
  else dialog.value?.setAttribute('open', '')
  back.value?.focus()
}
function keydown(event: KeyboardEvent) {
  if (event.key === 'Escape') {
    event.preventDefault()
    close()
  } else if (event.key === 'Tab') {
    event.preventDefault()
    if (!busy.value)
      (document.activeElement === back.value && confirm.value ? confirm.value : back.value)?.focus()
  }
}
async function submit() {
  const current = target.value
  if (!current || busy.value || failure.value || current.action !== action.value) return
  busy.value = true
  dialog.value?.focus()
  const path = '/api/v1/jobs/' + encodeURIComponent(current.id)
  let sent = false
  try {
    const deadline = new Promise<never>((_, reject) => {
      timer = window.setTimeout(reject, 20000)
    })
    const latest = await Promise.race([api.get<Job>(path), deadline])
    if (target.value !== current) return
    if (
      latest?.id !== current.id ||
      latest.kind !== props.job.kind ||
      !latest.state ||
      !latest.params ||
      (latest.kind === 'reference_import' && latest.params.reference_id !== props.job.params?.reference_id)
    )
      throw new Error()
    if (latest.params.checkpoint_id !== current.checkpoint) {
      if (
        current.action !== 'discard' ||
        latest.params.checkpoint_id != null ||
        !['completed', 'failed', 'cancelled', 'interrupted'].includes(latest.state)
      )
        throw new Error()
      // A successful retry or a discard from another window detached this ID.
      emit('updated', latest)
      reset()
      return
    }
    if (actionFor(latest) !== current.action) {
      emit('updated', latest)
      reset()
      return
    }
    sent = true
    if (current.action === 'cancel') {
      const reply = await Promise.race([api.post<Job>(path + '/cancel'), deadline])
      if (target.value !== current) return
      if (
        reply?.id !== current.id ||
        (props.job.kind === 'reference_import' &&
          (reply.kind !== props.job.kind || reply.params?.reference_id !== props.job.params?.reference_id)) ||
        !['cancel_requested', 'cancelling', 'cancelled'].includes(reply.state)
      )
        throw new Error()
      emit('updated', reply)
    } else {
      const reply = await Promise.race([api.del<{ ok: boolean }>(path + '/checkpoint'), deadline])
      if (target.value !== current) return
      if (reply?.ok !== true) throw new Error()
      emit('discarded')
    }
    reset(true)
  } catch (error) {
    if (target.value !== current) return
    failure.value = !sent
      ? 'unavailable'
      : (error as ApiError | undefined)?.status === 409
        ? 'conflict'
        : 'unknown'
    busy.value = false
    await nextTick()
    if (target.value === current) back.value?.focus()
  } finally {
    if (target.value === current) window.clearTimeout(timer)
  }
}
</script>

<template>
  <button
    v-if="action"
    :key="action"
    ref="trigger"
    type="button"
    class="btn sm danger"
    aria-haspopup="dialog"
    @click="open"
  >
    <component :is="discard ? Eraser : Square" :size="14" aria-hidden="true" />{{ text }}
  </button>
  <span v-else-if="publishing" role="status" class="small muted">{{
    l('正在保存已核验的输出，此时无法取消。', 'Saving verified output. Cancellation is no longer available.')
  }}</span>
  <span
    v-else-if="
      checkpointBusy &&
      job.params?.checkpoint_id &&
      ['failed', 'cancelled', 'interrupted'].includes(job.state)
    "
    class="small muted"
    >{{
      l('关联任务结束后才能清除断点。', 'Wait for related tasks to finish before discarding checkpoints.')
    }}</span
  >
  <dialog
    v-if="target"
    class="card job-action"
    ref="dialog"
    role="alertdialog"
    aria-modal="true"
    :aria-labelledby="label"
    :aria-describedby="label + '-body'"
    :aria-busy="busy"
    @cancel.prevent="close"
    @keydown.stop="keydown"
  >
    <div class="row">
      <span class="symbol"><component :is="discard ? Eraser : Square" :size="17" aria-hidden="true" /></span>
      <h2 :id="label">
        {{
          failure
            ? text
            : discard
              ? l('清除共用断点？', 'Discard shared checkpoints?')
              : l('取消这个任务？', 'Cancel this task?')
        }}
      </h2>
    </div>
    <div :id="label + '-body'" class="stack">
      <b class="job-name">{{ job.title }}</b>
      <p :role="failure ? 'alert' : undefined">{{ message }}</p>
      <p class="row small muted">
        <ShieldCheck :size="16" aria-hidden="true" />{{
          l('原始文件保留在本机。', 'Original files stay on this device.')
        }}
      </p>
      <p v-if="busy" role="status">{{ l('正在核对并提交…', 'Checking and submitting…') }}</p>
    </div>
    <div class="row wrap actions">
      <button ref="back" type="button" class="btn" :disabled="busy" autofocus @click="close">
        {{
          failure
            ? l('关闭', 'Close')
            : discard
              ? l('保留断点', 'Keep checkpoints')
              : l('保留任务', 'Keep task')
        }}
      </button>
      <button v-if="!failure" ref="confirm" type="button" class="btn danger" :disabled="busy" @click="submit">
        {{ text }}
      </button>
    </div>
  </dialog>
</template>

<style scoped>
.job-action {
  margin: auto;
  padding: 22px;
  width: min(440px, calc(100vw - 32px));
  max-height: calc(100vh - 40px);
  overflow: auto;
  color: var(--text);
  box-shadow: var(--shadow-lg);
}
.job-action::backdrop {
  background: rgba(8, 17, 35, 0.56);
  backdrop-filter: blur(5px);
}
.symbol {
  display: inline-flex;
  padding: 10px;
  border-radius: 11px;
  background: var(--danger-soft);
  color: var(--danger);
}
h2,
p {
  margin: 0;
}
h2 {
  font-size: 18px;
}
.stack {
  gap: 12px;
  margin: 16px 0 20px;
  line-height: 1.55;
}
.job-name {
  padding: 9px 12px;
  border-radius: 10px;
  background: var(--card-2);
  overflow-wrap: anywhere;
}
.actions {
  justify-content: flex-end;
}
.actions button {
  height: auto;
  min-height: 40px;
  white-space: normal;
}
@media (max-width: 460px) {
  .actions button {
    width: 100%;
  }
}
</style>
