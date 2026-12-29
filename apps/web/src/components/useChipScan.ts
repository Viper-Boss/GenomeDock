// SPDX-License-Identifier: AGPL-3.0-only
import { computed, ref } from 'vue'
import { api } from '../api/client'
import type { ChipResult } from './chipReport'

export const phases = {
  starting: ['准备扫描', 'Preparing scan'],
  checking: ['校验输入文件', 'Checking inputs'],
  scanning: ['扫描芯片位点', 'Scanning chip sites'],
  verifying: ['复核扫描结果', 'Verifying results'],
  finishing: ['生成汇总', 'Preparing summary'],
  pausing: ['正在暂停', 'Pausing'],
  paused: ['已暂停', 'Paused'],
  cancelling: ['正在取消', 'Cancelling'],
  idle: ['等待本地服务', 'Waiting for local service'],
}
type Counts = { completed: number; chromosomes: number }
export type Paused = Counts & { paused: true }
export type Progress = Counts & {
  phase: keyof typeof phases
  chrom: number | null
  processed: number
  total: number
  resumed: number
  elapsed_seconds: number
  eta_seconds: number | null
  checked_bytes?: number
  check_bytes?: number
}
const path = '/api/v1/kinship/chip/control'
const count = (v: number) => Number.isSafeInteger(v) && v >= 0
const counts = (p: Counts) => count(p.completed) && count(p.chromosomes) && p.completed <= p.chromosomes && p.chromosomes <= 22

export function validProgress(p: Progress) {
  return !!p && typeof p.phase === 'string' && Object.prototype.hasOwnProperty.call(phases, p.phase) && counts(p) &&
    count(p.processed) && count(p.total) && p.processed <= p.total &&
    count(p.resumed) && p.resumed <= p.completed && count(p.elapsed_seconds) &&
    (p.eta_seconds === null || count(p.eta_seconds)) &&
    (p.chrom === null || (count(p.chrom) && p.chrom >= 1 && p.chrom <= 22)) &&
    count(p.checked_bytes ?? 0) && count(p.check_bytes ?? 0) && (p.checked_bytes ?? 0) <= (p.check_bytes ?? 0)
}

function runId() {
  // getRandomValues works on a private NAS origin even without randomUUID.
  return Array.from(crypto.getRandomValues(new Uint8Array(16)), v => v.toString(16).padStart(2, '0')).join('')
}

export function useChipScan(l: (zh: string, en: string) => string) {
  const checkpoint = ref(false)
  const running = ref(false)
  const paused = ref<Counts>()
  const progress = ref<Progress>()
  const stale = ref(false)
  const pausing = ref(false)
  const cancelling = ref(false)
  const deleting = ref(false)
  const message = ref('')
  const issue = ref('')
  const confirm = ref<'' | 'discard' | 'purge'>('')
  const mayPause = computed(() => running.value && checkpoint.value && !pausing.value && !cancelling.value &&
    !stale.value && (progress.value?.phase === 'scanning' || progress.value?.phase === 'verifying'))
  let active = ''
  let saved = ''
  let poll: ReturnType<typeof setTimeout> | undefined
  let querying: AbortController | undefined
  let command: AbortController | undefined

  function stopPoll() {
    clearTimeout(poll)
    querying?.abort()
    querying = undefined
  }
  function detach() {
    active = ''
    stopPoll()
    command?.abort()
    command = undefined
    running.value = pausing.value = cancelling.value = deleting.value = stale.value = false
    progress.value = undefined
    confirm.value = ''
  }
  function reset() {
    detach()
    saved = ''
    paused.value = undefined
    message.value = issue.value = ''
  }

  async function control<T>(action: 'status' | 'pause' | 'cancel' | 'discard' | 'purge', id?: string) {
    const controller = new AbortController()
    if (action === 'status') querying = controller
    else {
      command?.abort()
      command = controller
    }
    const timeout = setTimeout(() => controller.abort(), 8000)
    try {
      return await api.post<T>(path, id ? { run_id: id, action } : { action }, controller.signal)
    } finally {
      clearTimeout(timeout)
    }
  }
  function schedule(id: string) {
    // One in-flight poll at most. Only the compare response can publish a
    // final result or a resumable checkpoint, never a late progress reply.
    poll = setTimeout(async () => {
      try {
        const p = await control<Progress>('status', id)
        if (active !== id || cancelling.value) return
        if (!validProgress(p)) throw new Error()
        progress.value = p
        stale.value = false
      } catch {
        if (active === id) stale.value = true
      } finally {
        if (active === id && !cancelling.value) schedule(id)
      }
    }, 1000)
  }
  function start() {
    reset()
    active = runId()
    running.value = true
    schedule(active)
    return { run_id: active, checkpoint: checkpoint.value }
  }
  function accept(data: ChipResult | Paused): data is ChipResult {
    if ('paused' in data) {
      if (!running.value || !checkpoint.value || data.paused !== true || !counts(data)) throw new Error()
      saved = active
      paused.value = { completed: data.completed, chromosomes: data.chromosomes }
      return false
    }
    return true
  }
  async function pause() {
    if (!mayPause.value) return
    const id = active
    pausing.value = true
    issue.value = ''
    try {
      const p = await control<Progress>('pause', id)
      if (active !== id || cancelling.value) return
      if (!validProgress(p) || !['pausing', 'paused'].includes(p.phase)) throw new Error()
      progress.value = p
      stale.value = false
    } catch {
      if (active !== id || cancelling.value) return
      pausing.value = false
      issue.value = l('未确认暂停，请查看进度或重试。', 'Pause not confirmed. Check progress or retry.')
    }
  }
  async function cancel(abort: () => void) {
    if (!active || cancelling.value) return
    const id = active
    cancelling.value = true
    stopPoll()
    issue.value = ''
    let accepted = false
    try {
      const p = await control<Progress>('cancel', id)
      accepted = p?.phase === 'cancelling'
    } catch { /* Abort the comparison even if the control channel is down. */ }
    if (id !== active) return
    abort()
    reset()
    if (accepted) message.value = l('已请求取消，正在清理本次任务。', 'Cancellation requested. The service is cleaning up this scan.')
    else issue.value = l('已停止等待，未能确认取消或断点清理。请检查本地服务。', 'Stopped waiting. Could not confirm cancellation or cleanup. Check the local service.')
  }
  async function remove() {
    const action = confirm.value
    if (!action || running.value || deleting.value || (action === 'discard' && !saved)) return
    deleting.value = true
    issue.value = message.value = confirm.value = ''
    const result = control<{ discarded?: boolean; deleted?: number }>(action, action === 'discard' ? saved : undefined)
    const ticket = command
    try {
      const r = await result
      if (ticket !== command) return
      if (action === 'purge' ? !count(r.deleted!) : r.discarded !== true) throw new Error()
      paused.value = undefined
      saved = ''
      message.value = action === 'purge'
        ? l('已清理断点数 ', 'Checkpoints removed ') + r.deleted
        : l('已删除本次断点。', 'This checkpoint was deleted.')
    } catch {
      if (ticket === command) issue.value = l('未能确认清理。请检查本地服务，等芯片任务结束后再试。', 'Cleanup unconfirmed. Check the local service and retry when chip tasks have ended.')
    } finally {
      if (ticket === command) deleting.value = false
    }
  }
  return { checkpoint, running, paused, progress, pausing, cancelling, deleting, stale, issue, message, confirm,
    mayPause, start, accept, reset, detach, pause, cancel, remove }
}
