// SPDX-License-Identifier: AGPL-3.0-only
import { computed, onActivated, onBeforeUnmount, onDeactivated, ref, shallowRef } from 'vue'
import { api, request, requestId } from '../../api/client'
import type { Job } from '../../api/types'
import { digestState, inspectJob } from './delivery'

export const DELIVERY_QUEUE_LIMIT = 24
export type DeliveryQueueItem = { id: string; expected: string }
type CheckKind = 'sha256' | 'quickcheck'
type PlanItem = (DeliveryQueueItem & { kind: 'sha256' }) | { id: string; kind: CheckKind }
export type DeliveryQueueState =
  | 'idle'
  | 'running'
  | 'stopping'
  | 'stopped'
  | 'completed'
  | 'failed'
  | 'cancelled'
  | 'interrupted'
  | 'mismatch'
  | 'invalid'
  | 'uncertain'
  | 'changed'
  | 'conflict'

type Checks = {
  valid: (id: string, signal: AbortSignal) => boolean | Promise<boolean>
  result: (id: string, actual: string) => void
  singleResult?: (id: string, kind: CheckKind, actual: string | boolean) => void
}
const validId = (id: unknown): id is string =>
  typeof id === 'string' && /^[A-Za-z0-9][A-Za-z0-9_-]{0,127}$/.test(id) && !(id in Object.prototype)

function snapshot(items: readonly DeliveryQueueItem[]) {
  if (!items.length || items.length > DELIVERY_QUEUE_LIMIT) return null
  const seen = new Set<string>()
  const plan: PlanItem[] = []
  for (const item of items) {
    if (!validId(item?.id) || seen.has(item.id) || typeof item.expected !== 'string') return null
    if (digestState(item.expected, null) !== 'pending') return null
    seen.add(item.id)
    plan.push({ id: item.id, kind: 'sha256', expected: item.expected.trim().toLowerCase() })
  }
  return plan
}

// JobProgress only needs progress fields. Discard titles, paths, errors,
// parameters and the raw response as soon as each poll has been checked.
function progress(value: Job): Job {
  const p = value.kind === 'sha256' ? value.progress_value : null
  return {
    id: value.id,
    kind: value.kind,
    state: value.state,
    input_file_id: value.input_file_id,
    progress_kind: value.kind === 'sha256' ? 'exact' : 'unsupported',
    progress_value: Number.isFinite(p) && p !== null && p >= 0 && p <= 1 ? p : null,
    bytes_written: Number.isSafeInteger(value.bytes_written) ? value.bytes_written : null,
    started_at:
      value.started_at && Number.isFinite(Date.parse(value.started_at))
        ? new Date(value.started_at).toISOString()
        : null,
    title: '',
    stage: null,
    input_redacted: null,
    output_redacted: null,
    output_path: null,
    created_at: '',
    finished_at: null,
    error_code: null,
    error_message: null,
    params: null,
    tool_versions: null,
    command_summary: null,
    result: null,
  }
}

// Only a definite rejection at submission can be retried safely here. A
// missing polling record is ambiguous because the job may have started.
function blockedSource(code: unknown) {
  return code === 'CONFLICT' || code === 'PATH_FORBIDDEN' || code === 'NOT_FOUND'
}
function rejectedSource(error: unknown) {
  const e = error as { status?: number; body?: { code?: string } } | undefined
  return [403, 404, 409].includes(e?.status ?? 0) && blockedSource(e?.body?.code)
}

// Bound each local API call, not the duration of hashing a large file.
// Race even a transport that doesn't settle immediately on abort.
async function bounded<T>(owner: AbortController, send: () => T | Promise<T>): Promise<T> {
  const { signal } = owner
  if (signal.aborted) throw new Error()
  const timer = setTimeout(() => owner.abort(), 30000)
  let abort!: () => void
  const stopped = new Promise<never>((_, reject) => {
    abort = () => {
      clearTimeout(timer)
      reject(new Error())
    }
    signal.addEventListener('abort', abort, { once: true })
  })
  try {
    return await Promise.race([send(), stopped])
  } finally {
    clearTimeout(timer)
    signal.removeEventListener('abort', abort)
  }
}

function pollDelay(signal: AbortSignal) {
  return new Promise<void>((resolve) => {
    if (signal.aborted) return resolve()
    const timer = setTimeout(done, 1800)
    function done() {
      clearTimeout(timer)
      signal.removeEventListener('abort', done)
      resolve()
    }
    signal.addEventListener('abort', done, { once: true })
  })
}

export function useDeliveryQueue(checks: Checks) {
  const state = ref<DeliveryQueueState>('idle')
  const busy = computed(() => state.value === 'running' || state.value === 'stopping')
  const currentId = ref<string | null>(null)
  const job = shallowRef<Job | null>(null)
  const total = ref(0)
  const matched = ref(0)
  let active: AbortController | undefined
  let visible = true

  function reset() {
    const previous = active
    active = undefined
    currentId.value = null
    job.value = null
    total.value = matched.value = 0
    state.value = 'idle'
    previous?.abort()
  }
  function leave() {
    visible = false
    reset()
  }
  onBeforeUnmount(leave)
  onDeactivated(leave)
  onActivated(() => {
    visible = true
  })

  function stop() {
    // The current job belongs to Jobs. Stopping this list never cancels it.
    if (state.value === 'running') state.value = 'stopping'
  }

  async function run(items: readonly DeliveryQueueItem[], confirmed: boolean) {
    if (confirmed !== true) return
    return execute(snapshot(items))
  }

  // A per-file action only requests a measurement. It cannot supply a batch
  // or turn the absence of an expected digest into a match.
  async function runSingle(id: string, kind: CheckKind) {
    const valid = validId(id) && (kind === 'sha256' || kind === 'quickcheck') && !!checks.singleResult
    return execute(valid ? [{ id, kind }] : null)
  }

  async function execute(plan: PlanItem[] | null) {
    if (!visible || active || state.value === 'uncertain') return
    total.value = plan?.length ?? 0
    matched.value = 0
    currentId.value = null
    job.value = null
    if (!plan) {
      state.value = 'invalid'
      return
    }

    const owner = new AbortController()
    const { signal } = owner
    active = owner
    const current = () => active === owner
    const stopping = () => state.value === 'stopping'
    state.value = 'running'
    const seen = new Set<string>()
    let end: DeliveryQueueState = 'uncertain'
    try {
      for (const item of plan) {
        if (!current() || stopping()) break
        const { id, kind } = item
        job.value = null
        currentId.value = id
        end = 'changed'
        const valid = await bounded(owner, () => checks.valid(id, signal))
        if (!current() || !valid) return
        if (stopping()) break
        end = 'uncertain'
        const key = requestId()
        let response: Job
        try {
          response = await bounded(owner, () =>
            api.post<Job>('/api/v1/jobs', { kind, file_id: id, client_request_id: key }, signal),
          )
        } catch (error) {
          if (!signal.aborted && rejectedSource(error)) end = 'conflict'
          return
        }
        if (!current() || !validId(response?.id) || seen.has(response.id)) return
        const jobId = response.id
        seen.add(jobId)
        // Poll one accepted job only. Never resubmit a lost POST, and never
        // follow a replacement job ID or a transition back to an earlier state.
        let prior = -1
        while (current()) {
          if (response?.id !== jobId || response.kind !== kind || response.input_file_id !== id) return
          const original = response.params?.request
          if (
            original !== undefined &&
            (original?.file_id !== id || original.kind !== kind || original.client_request_id !== key)
          )
            return
          const { state: status } = response
          if (status === 'cancelled' || status === 'failed' || status === 'interrupted') {
            job.value = progress(response)
            end = status === 'failed' && blockedSource(response.error_code) ? 'conflict' : status
            return
          }
          if (status === 'completed') {
            const measurement = inspectJob(response, id, kind)
            if (measurement === null || response.error_code || prior >= 3) return
            end = 'changed'
            if (!(await bounded(owner, () => checks.valid(id, signal))) || !current()) return
            job.value = progress(response)
            const actual = typeof measurement === 'string' ? measurement.toLowerCase() : measurement
            if (!('expected' in item)) {
              checks.singleResult?.(id, kind, actual)
              break
            }
            if (typeof actual !== 'string') return
            checks.result(id, actual)
            if (!current()) return
            if (actual !== item.expected) {
              end = 'mismatch'
              return
            }
            matched.value++
            break
          }
          const rank = ['queued', 'running', 'verifying', 'cancel_requested', 'cancelling'].indexOf(status)
          if (rank < 0 || rank < prior) return
          prior = rank
          job.value = progress(response)
          await pollDelay(signal)
          if (!current()) return
          response = await bounded(owner, () =>
            request<Job>('GET', '/api/v1/jobs/' + jobId, undefined, signal),
          )
        }
      }
      end = stopping() ? 'stopped' : 'completed'
    } catch {
      // Never surface server details. A submission or poll failure may mean
      // the job is still running; require an explicit reset before retrying.
      if (signal.aborted) end = 'uncertain'
    } finally {
      if (current()) {
        active = undefined
        state.value = end
      }
    }
  }
  return { state, busy, currentId, job, total, matched, run, runSingle, stop, reset }
}
