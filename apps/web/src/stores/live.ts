// SPDX-License-Identifier: AGPL-3.0-only
// Live state pushed by the server over SSE.
import { defineStore } from 'pinia'
import { ref } from 'vue'
import { subscribeEvents } from '../api/client'
import type { DownloadsView, Job, MonitorSample, UsageStatus } from '../api/types'
import { useApp } from './app'

const MAX_SAMPLES = 120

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

  function start() {
    if (stop) return
    const app = useApp()
    stop = subscribeEvents(
      (e) => {
        switch (e.type) {
          case 'job_updated':
            jobs.value[e.data.id] = e.data
            jobTick.value++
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
      (c) => (connected.value = c),
    )
  }

  function stopAll() {
    stop?.()
    stop = null
  }

  return { connected, jobs, jobTick, filesTick, refsTick, enginesTick, workflowsTick, samples, monitorActive, downloads, start, stopAll }
})
