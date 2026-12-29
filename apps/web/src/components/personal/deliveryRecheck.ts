// SPDX-License-Identifier: AGPL-3.0-only
import { computed, ref, watch, type Ref } from 'vue'
import { request } from '../../api/client'
import type { FileDetail, FileRecord } from '../../api/types'
import { useLive } from '../../stores/live'
import { checkable, sameSource } from './deliveryReview'

export type Outcome = {
  sha256?: string
  quickcheck?: boolean
  sha256Task?: string
  quickcheckTask?: string
}

// Both automatic refreshes and explicit exports validate the registration,
// including the measured fields. Never send the supplied or measured hashes.
export async function registrationMatches(file: FileRecord, outcome: Outcome, signal: AbortSignal) {
  if (signal.aborted || !checkable(file)) return false
  const call = new AbortController()
  const abort = () => call.abort()
  signal.addEventListener('abort', abort, { once: true })
  const timeout = setTimeout(abort, 15000)
  try {
    const stopped = new Promise<null>((resolve) => {
      call.signal.addEventListener('abort', () => resolve(null), { once: true })
    })
    const response = await Promise.race([
      request<FileDetail>('GET', '/api/v1/files/' + encodeURIComponent(file.id), undefined, call.signal),
      stopped,
    ])
    const next = response?.file
    return (
      !!next &&
      !response?.checksum_conflict &&
      !call.signal.aborted &&
      sameSource(file, next) &&
      (!outcome.sha256 || outcome.sha256 === next.sha256?.toLowerCase()) &&
      (outcome.quickcheck === undefined ||
        next.quickcheck_status === (outcome.quickcheck ? 'passed' : 'failed'))
    )
  } catch {
    return false
  } finally {
    clearTimeout(timeout)
    signal.removeEventListener('abort', abort)
  }
}

// The service emits files_changed both on a new check and on removal in
// another tab. Coalesce notifications until the active batch settles, then
// refresh only measured files. No file is re-hashed in the background.
export function useDeliveryRecheck(
  outcomes: Ref<Record<string, Outcome>>,
  files: Ref<Map<string, FileRecord>>,
  paused: Ref<boolean>,
  stale: (id: string) => void,
) {
  const live = useLive()
  const dirty = ref(false)
  const pending = computed(() => dirty.value && Object.keys(outcomes.value).length > 0)
  watch(
    [() => live.filesTick, () => live.connected],
    () => {
      dirty.value = true
    },
    { flush: 'sync' },
  )

  watch([() => live.filesTick, () => live.connected, paused, dirty, outcomes], (_, __, cleanup) => {
    if (!dirty.value || paused.value || !live.connected) return
    const measured = Object.entries(outcomes.value).filter(([, o]) => o.sha256 || o.quickcheck !== undefined)
    if (!measured.length) {
      dirty.value = false
      return
    }
    const owner = new AbortController()
    const { signal } = owner
    const timer = setTimeout(async () => {
      for (const [id, outcome] of measured) {
        if (signal.aborted) return
        const file = files.value.get(id)
        if (!file || outcome !== outcomes.value[id]) continue
        const valid = await registrationMatches(file, outcome, signal)
        if (signal.aborted) return
        if (!valid && outcome === outcomes.value[id]) stale(id)
      }
      if (!signal.aborted) dirty.value = false
    }, 140)
    cleanup(() => {
      clearTimeout(timer)
      owner.abort()
    })
  })
  return { pending, connected: computed(() => live.connected) }
}
