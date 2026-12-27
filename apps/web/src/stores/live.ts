// SPDX-License-Identifier: AGPL-3.0-only
// Live state pushed by the server over SSE.
import { defineStore } from 'pinia'
import { ref } from 'vue'
import { subscribeEvents } from '../api/client'
import type { DownloadsView, Job, MonitorSample, UsageStatus } from '../api/types'
import { useApp } from './app'

const MAX_SAMPLES = 120
const terminal = new Set(['completed', 'cancelled', 'failed', 'interrupted'])

// SSE and REST can arrive in either order. A terminal job ID cannot be
// reused, but its report and checkpoint metadata can be updated.
export function latestJob(snapshot: Job, event?: Job) {
  if (!event || snapshot.id !== event.id) return snapshot
  if (terminal.has(snapshot.state)) {
    if (snapshot.state !== event.state) return snapshot
    if (snapshot.result?.checkpoint?.cleaned && !event.result?.checkpoint?.cleaned) return snapshot
    if (!snapshot.params?.checkpoint_id && event.params?.checkpoint_id) return snapshot
  }
  if (snapshot.stage === 'publishing' && !terminal.has(event.state)) return snapshot
  if (['cancel_requested', 'cancelling'].includes(snapshot.state) &&
      !terminal.has(event.state) && event.state !== 'cancelling') return snapshot
  if (snapshot.state === 'verifying' && event.state === 'running') return snapshot
  return event
}

export const useLive = defineStore('live', () => {
  const connected = ref(true)
  const jobs = ref<Record<string, Job>>({})
  const jobTick = ref(0)
  const filesTick = ref(0)
  const refsTick = ref(0)
  const enginesTick = ref(0)
  const workflowsTick = ref(0)
  const samples = ref<MonitorSample[]>([])
  const monitorActive = ref(false)
  const downloads = ref<DownloadsView | null>(null)
  let stop: (() => void) | null = null
  let idleTimer: number | undefined

  let generation = 0
  const reconnectTick = ref(0)
  function updateJob(job: Job) {
    const old = jobs.value[job.id]
    const newer = old ? latestJob(old, job) : job
    if (newer === old) return
    jobs.value[job.id] = newer
    jobTick.value++
  }

  function start() {
    if (stop) return
    const app = useApp()
    const current = ++generation
    let reconnecting = false
    stop = subscribeEvents(
      (e) => {
        if (current !== generation) return
        switch (e.type) {
          case 'job_updated':
            updateJob(e.data)
            break
          case 'files_changed':
            filesTick.value++
            break
          case 'references_changed':
            refsTick.value++
            break
          case 'downloads_updated':
            downloads.value = e.data
            break
          case 'monitor':
            window.clearTimeout(idleTimer)
            monitorActive.value = true
            samples.value.push(e.data)
            if (samples.value.length > MAX_SAMPLES) samples.value.splice(0, samples.value.length - MAX_SAMPLES)
            break
          case 'monitor_idle':
            // keep the last picture visible briefly, then hide the panel
            idleTimer = window.setTimeout(() => {
              monitorActive.value = false
              samples.value = []
            }, 4000)
            break
          case 'usage_stats':
            app.usage = e.data as UsageStatus
            break
          case 'engines_changed':
            enginesTick.value++
            break
          case 'workflow_updated':
            workflowsTick.value++
            break
        }
      },
      (c) => {
        if (current !== generation) return
        connected.value = c
        if (!c) reconnecting = true
        else if (reconnecting) {
          reconnecting = false
          // The event stream carries no replay cursor. Refresh authoritative
          // snapshots after a disconnect instead of trusting stale progress.
          for (const [id, job] of Object.entries(jobs.value)) {
            if (!terminal.has(job.state)) delete jobs.value[id]
          }
          reconnectTick.value++
          filesTick.value++
          refsTick.value++
          workflowsTick.value++
          enginesTick.value++
        }
      },
    )
  }

  function stopAll() {
    generation++
    stop?.()
    stop = null
    connected.value = false
    jobs.value = {}
    downloads.value = null
    window.clearTimeout(idleTimer)
    idleTimer = undefined
    samples.value = []
    monitorActive.value = false
  }

  return { connected, reconnectTick, jobs, updateJob, jobTick, filesTick, refsTick, enginesTick, workflowsTick, samples, monitorActive, downloads, start, stopAll }
})
