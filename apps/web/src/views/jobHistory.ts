// SPDX-License-Identifier: AGPL-3.0-only
import { computed, onBeforeUnmount, onMounted, ref, shallowRef, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { api, type ApiError } from '../api/client'
import type { Job, JobEvent, JobReportRecord } from '../api/types'
import { latestJob, useLive } from '../stores/live'

export const groups = ['all', 'archive', 'running', 'waiting', 'completed', 'failed'] as const
export type Group = (typeof groups)[number]
const pageSize = 20
const apiRoot = '/api/v1/jobs'
export const isArchive = (j: Job) =>
  ['reads_zip', 'reads_cram', 'instrument_zip', 'pack_verify'].includes(j.kind)
export const isFileCheck = (j: Job) => j.kind === 'sha256' || j.kind === 'quickcheck'
// "Completed" describes execution. A completed structural check can still fail,
// and a computed digest alone cannot establish a match with the supplier.
export function fileCheckResult(j: Job, en: boolean) {
  if (!isFileCheck(j) || j.state !== 'completed') return null
  const result = j.error_code || j.error_message ? null : j.result
  if (j.kind === 'sha256' && typeof result?.sha256 === 'string' && /^[a-f\d]{64}$/i.test(result.sha256))
    return {
      label: en ? 'Calculated' : '已计算',
      tone: '',
      note: en
        ? 'SHA-256 only. Compare it with the supplier’s checksum in My genome → File check.'
        : '这里只计算了 SHA-256。请在交付验收中与交付方提供的校验值比对。',
      digest: result.sha256 as string,
    }
  if (j.kind === 'quickcheck') {
    if (result?.passed === false)
      return {
        label: en ? 'Check failed' : '快检未通过',
        tone: 'err',
        note: en
          ? 'The task finished, but the file failed the structural check. Review the original file before use.'
          : '任务已结束，文件未通过基本结构检查。请先核对原件再使用。',
      }
    if (result?.passed === true && (result.exit_code === undefined || result.exit_code === 0))
      return {
        label: en ? 'Check passed' : '快检通过',
        tone: 'ok',
        note: en
          ? 'Only the basic structure was checked. This does not prove the entire file is intact.'
          : '仅检查了基本结构，无法证明整份文件完全无损。',
      }
  }
  return {
    label: en ? 'Unknown' : '结果未知',
    tone: 'warn',
    note: en ? 'No reliable result is available. Run the check again.' : '未取得可信结果，请重新检查。',
  }
}
export function taskName(j: Job, en: boolean) {
  switch (j.kind) {
    case 'sha256':
      return en ? 'File checksum · SHA-256' : '文件校验 · SHA-256'
    case 'quickcheck':
      return en ? 'Quick structural check' : '文件结构快检'
    case 'reads_zip':
      return en ? 'FASTQ archive · ZIP' : 'FASTQ 归档 · ZIP'
    case 'reads_cram':
      return en ? 'Reference compression · CRAM' : '参考压缩 · CRAM'
    case 'instrument_zip':
      return en ? 'Instrument archive · ZIP' : '仪器归档 · ZIP'
    case 'pack_verify':
      if (j.params?.recovered === true && j.params?.from_receipt === true)
        return en ? 'Extracted files · Saved receipt' : '凭记录复核解包文件'
      if (j.params?.recovered === true || j.result?.recovered === true)
        return en ? 'Extracted files · SHA-256' : '解包后复核 · SHA-256'
      if (j.params?.portable === true) return en ? 'Checksum list · SHA-256' : '清单复查 · SHA-256'
      return en ? 'Backup check · SHA-256' : '备份复查 · SHA-256'
    default:
      return j.title
  }
}
function category(j: Job) {
  switch (j.state) {
    case 'completed':
      return 'completed'
    case 'failed':
    case 'cancelled':
    case 'interrupted':
      return 'failed'
    case 'running':
    case 'verifying':
    case 'cancel_requested':
    case 'cancelling':
      return 'running'
    default:
      return 'waiting'
  }
}
const validId = (id: unknown): id is string => typeof id === 'string' && /^[a-zA-Z0-9_-]{1,128}$/.test(id)
export function useJobHistory() {
  const router = useRouter(),
    route = useRoute(),
    live = useLive()
  const historyPath = route.path
  const group = ref<Group>(route.query.group === 'archive' ? 'archive' : 'all'),
    page = ref(1),
    total = ref(0)
  const pages = computed(() => Math.max(1, Math.ceil(total.value / pageSize)))
  const list = shallowRef<Job[]>([]),
    selected = shallowRef<Job | null>(null)
  const selectedId = ref<string | null>(null)
  const rows = computed(() => list.value.map((j) => latestJob(j, live.jobs[j.id])))
  const job = computed(() =>
    selected.value ? latestJob(selected.value, live.jobs[selected.value.id]) : null,
  )
  const detached = computed(() => !!job.value && !rows.value.some((j) => j.id === selectedId.value))
  const loading = ref(false),
    listError = ref(false),
    fetching = ref(false)
  const detailError = ref<'missing' | 'failed' | null>(null)
  const events = ref<JobEvent[]>([]),
    reports = ref<JobReportRecord[]>([]),
    extraError = ref(false)
  const openReport = ref<JobReportRecord | null>(null)
  let listing: AbortController | undefined,
    detail: AbortController | undefined,
    extra: AbortController | undefined
  let timer: number | undefined,
    dirty = false,
    alive = true

  function clearDetail(id: string | null) {
    detail?.abort()
    extra?.abort()
    fetching.value = false
    selectedId.value = id
    selected.value = null
    detailError.value = null
    events.value = []
    reports.value = []
    extraError.value = false
    openReport.value = null
  }
  async function loadExtra(id: string) {
    extra?.abort()
    extra = new AbortController()
    const { signal } = extra
    const url = apiRoot + '/' + encodeURIComponent(id)
    const [timeline, links] = await Promise.allSettled([
      api.get<JobEvent[]>(url + '/events', signal),
      api.get<JobReportRecord[]>(url + '/reports', signal),
    ])
    if (signal.aborted) return
    events.value =
      timeline.status === 'fulfilled'
        ? timeline.value.filter((e) => e.job_id === id && e.message_code !== 'tool_stderr')
        : []
    reports.value = links.status === 'fulfilled' ? links.value.filter((r) => r.job_id === id) : []
    extraError.value = timeline.status === 'rejected' || links.status === 'rejected'
  }
  // Loading the selected ID is independent of pagination, including on a failed list request.
  async function loadDetail(id: string) {
    clearDetail(id)
    if (!validId(id)) {
      detailError.value = 'missing'
      return
    }
    fetching.value = true
    detail = new AbortController()
    const { signal } = detail
    try {
      const record = await api.get<Job>(apiRoot + '/' + encodeURIComponent(id), signal)
      if (signal.aborted) return
      if (record.id !== id) throw new Error()
      selected.value = record
    } catch (e) {
      if (!signal.aborted) detailError.value = (e as ApiError | null)?.status === 404 ? 'missing' : 'failed'
    } finally {
      if (!signal.aborted) fetching.value = false
    }
  }
  function choose(record: Job) {
    if (selectedId.value !== record.id || !job.value) clearDetail(record.id)
    selected.value = record
    if (route.path === historyPath && validId(record.id) && route.query.id !== record.id) {
      const query =
        group.value === 'archive' && route.query.group === 'archive'
          ? { group: 'archive', id: record.id }
          : { id: record.id }
      void router.replace({ query })
    }
  }
  function schedule() {
    dirty = true
    if (timer !== undefined || loading.value) return
    timer = window.setTimeout(() => {
      timer = undefined
      void load()
    }, 450)
  }
  async function load() {
    listing?.abort()
    window.clearTimeout(timer)
    timer = undefined
    dirty = false
    listing = new AbortController()
    const { signal } = listing
    loading.value = true
    listError.value = false
    try {
      const response = await api.get<{ items: Job[]; total: number }>(
        apiRoot + '?group=' + group.value + '&page=' + page.value + '&page_size=' + pageSize,
        signal,
      )
      if (signal.aborted) return
      total.value = response.total ?? response.items.length
      if (page.value > pages.value) {
        page.value = pages.value
        return void load()
      }
      list.value = response.items
      if (!selectedId.value && response.items.length) choose(response.items[0])
      else if (selected.value) {
        const current = response.items.find((j) => j.id === selectedId.value)
        if (current) selected.value = latestJob(selected.value, current)
      }
    } catch {
      if (!signal.aborted) listError.value = true
    } finally {
      if (!signal.aborted) {
        loading.value = false
        if (dirty) schedule()
      }
    }
  }
  function change(next: Group, n = 1) {
    if (next === group.value && n === page.value) return
    group.value = next
    page.value = n
    list.value = []
    if (n === 1) total.value = 0
    clearDetail(null)
    if (route.query.id || route.query.group) {
      const query = next === 'archive' && route.query.group === 'archive' ? { group: 'archive' } : {}
      void router.replace({ query })
    }
    void load()
  }
  function refresh() {
    if (selectedId.value) void loadDetail(selectedId.value)
    void load()
  }
  const retrying = ref(false)
  const retryError = ref(false)
  let attempt = 0
  async function retryJob(record: Job) {
    if (retrying.value) return
    const current = ++attempt
    retrying.value = true
    retryError.value = false
    try {
      const next = await api.post<Job>(apiRoot + '/' + encodeURIComponent(record.id) + '/retry')
      if (!alive || current !== attempt) return
      if (!validId(next.id)) throw new Error()
      choose(next)
      void load()
    } catch {
      if (alive && current === attempt) retryError.value = true
    } finally {
      if (current === attempt) retrying.value = false
    }
  }
  watch(
    selectedId,
    () => {
      attempt++
      retrying.value = false
      retryError.value = false
    },
    { flush: 'sync' },
  )
  watch([() => job.value?.id, () => job.value && category(job.value)], ([id, state], [prev]) => {
    if (id && (id !== prev || state === 'completed' || state === 'failed')) void loadExtra(id)
  })
  watch([() => route.query.id, () => route.query.group], ([id, filter]) => {
    // A route change can reach a still-mounted pane during navigation.
    // Never replace the destination's query with a task from this list.
    if (route.path !== historyPath) return
    if (filter === 'archive' && group.value !== 'archive') {
      group.value = 'archive'
      page.value = 1
      total.value = 0
      list.value = []
      clearDetail(null)
      void load()
    }
    if (id === selectedId.value) return
    if (id) void loadDetail(typeof id === 'string' ? id : '!')
    else if (selectedId.value) {
      clearDetail(null)
      if (rows.value.length) choose(rows.value[0])
    }
  })
  onMounted(() => {
    if (route.query.id) void loadDetail(typeof route.query.id === 'string' ? route.query.id : '!')
    void load()
  })
  watch(() => live.reconnectTick, refresh)
  // Progress updates replace records many times a second. Observe membership,
  // not jobTick or progress. Only entering/leaving this filter requires a page fetch.
  // Vue tracks key enumeration separately from value replacement. Ordinary
  // progress changes in the two unfiltered histories therefore cost no rescan.
  watch(
    () => Object.keys(live.jobs),
    (ids, previous) => {
      if (group.value !== 'all' && group.value !== 'archive') return
      const known = new Set([...previous, ...list.value.map((j) => j.id)])
      if (ids.some((id) => !known.has(id) && (group.value === 'all' || isArchive(live.jobs[id])))) schedule()
    },
  )
  watch(
    () => {
      const key = group.value
      if (key === 'all' || key === 'archive') return null
      return { key, states: new Map(Object.values(live.jobs).map((j) => [j.id, category(j)])) }
    },
    (next, previous) => {
      if (!next || next.key !== previous?.key) return
      // First event for a visible item can move it out of the filter.
      // A page load alone never triggers a second membership request.
      for (const [id, state] of next.states) {
        const prior =
          previous.states.get(id) ?? (list.value.some((item) => item.id === id) ? next.key : undefined)
        if ((state === next.key) !== (prior === next.key)) {
          schedule()
          break
        }
      }
    },
  )
  onBeforeUnmount(() => {
    alive = false
    window.clearTimeout(timer)
    listing?.abort()
    detail?.abort()
    extra?.abort()
  })
  return {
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
    timeline: events,
    reports,
    openReport,
    change,
    refresh,
    choose,
    retryJob,
    retrying,
    retryError,
  }
}
