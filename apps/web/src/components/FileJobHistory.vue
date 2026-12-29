<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { ArrowUpRight, ChevronLeft, ChevronRight, History, RefreshCw } from 'lucide-vue-next'
import { api } from '../api/client'
import type { Job } from '../api/types'
import { useLive } from '../stores/live'
import { dateTime } from '../utils/format'
import JobState from './JobState.vue'
import { validFileId } from './library/fileCompare'

type Filter = 'all' | 'input' | 'output'
type Entry = Pick<Job, 'id' | 'kind' | 'state' | 'created_at'> & {
  role: 'input' | 'second' | 'output' | 'rejected'
  plugin: string | null
  quickcheck_passed: boolean | null
}
type Result = { items: Entry[]; total: number; page: number; page_size: number }

const props = defineProps<{ id: string }>()
const live = useLive()
const { t, locale, te } = useI18n()
const l = (zh: string, en: string) => locale.value === 'en' ? en : zh
const filters = computed(() => ({
  all: t('common.all'),
  input: l('作为输入', 'Used as input'),
  output: l('生成来源', 'Created by'),
}))
const roles = computed(() => ({
  input: l('主输入', 'Primary input'),
  second: l('第二输入', 'Second input'),
  output: l('生成文件', 'Output'),
  rejected: l('拒绝记录文件', 'Rejected records'),
}))

// Describes the operation. Do not render free-form metadata or infer a
// version from currently installed tools. Index tools vary by file type.
function tool({ kind, plugin }: Entry) {
  switch (kind) {
    case 'tool_run': return ['fastp', 'SeqKit', 'mosdepth', 'PLINK 2', 'SnpEff'].find((p) => p === plugin)
    case 'reads_zip': return 'ZIP · SHA-256'
    case 'reads_cram': case 'realign': return 'Minimap2 · samtools'
    case 'vcf_normalize': case 'vcf_filter': case 'vcf_stats': return 'BCFtools'
    case 'vcf_liftover': return 'Picard · BCFtools'
    case 'clinvar_annotate': return 'ClinVar'
    case 'quickcheck': case 'faidx': case 'cram_to_bam': case 'bam_to_cram': case 'bam_to_sam':
    case 'sam_to_bam': case 'to_fastq': case 'flagstat': case 'stats': case 'coverage': return 'samtools'
  }
}

const filter = ref<Filter>('all')
const page = ref(1)
const result = ref<Result>()
const pages = computed(() => result.value ? Math.ceil(result.value.total / result.value.page_size) : 0)
const error = ref(false)
const loading = ref(false)
const updated = ref(false)
const heading = ref<HTMLElement>()
let owner: AbortController | undefined
let timeout: number | undefined
function stop() {
  owner?.abort()
  owner = undefined
  window.clearTimeout(timeout)
}
function token(s: string) {
  return typeof s === 'string' && /^[a-z][a-z0-9_]{0,63}$/.test(s)
}
function valid(data: Result) {
  const { items, total, page_size } = data
  return data.page === page.value && Number.isSafeInteger(total) && total >= 0 &&
    page_size === 6 && Array.isArray(items) &&
    items.length === Math.max(0, Math.min(page_size, total - (page.value - 1) * page_size)) &&
    new Set(items.map((e) => e.id)).size === items.length &&
    items.every((e) => validFileId(e.id) && token(e.role) && Object.prototype.hasOwnProperty.call(roles.value, e.role) &&
      (filter.value === 'all' || (filter.value === 'input') === ['input', 'second'].includes(e.role)) &&
      token(e.kind) && token(e.state) && te('kinds.' + e.kind) && te('jobs.state.' + e.state) &&
      typeof e.created_at === 'string' && /^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d(?:\.\d+)?(?:Z|[+-]\d\d:\d\d)$/.test(e.created_at) &&
      Number.isFinite(Date.parse(e.created_at)))
}
async function load() {
  stop()
  const current = new AbortController()
  owner = current
  result.value = undefined
  updated.value = false
  loading.value = true
  error.value = false
  function fail() {
    if (owner !== current) return
    stop()
    error.value = true
    loading.value = false
  }
  timeout = window.setTimeout(fail, 15_000)
  try {
    if (!validFileId(props.id)) return fail()
    const data = await api.get<Result>(
      '/api/v1/files/' + props.id + '/jobs?role=' + filter.value + '&page=' + page.value, current.signal,
    )
    if (owner !== current) return
    if (!valid(data)) return fail()
    if (page.value > 1 && !data.items.length) {
      page.value = 1
      void load()
      return
    }
    window.clearTimeout(timeout)
    loading.value = false
    result.value = data
  } catch {
    fail()
  }
}
function change(role: Filter, number = 1) {
  filter.value = role
  page.value = number
  void load()
}
function turn(number: number) {
  if (number < 1 || number > pages.value) return
  change(filter.value, number)
  nextTick(() => {
    heading.value?.focus({ preventScroll: true })
    heading.value?.scrollIntoView?.({ block: 'nearest' })
  })
}
watch(() => props.id, () => change('all'), { immediate: true, flush: 'sync' })
// Keep the page still while users read or tab through older entries. New
// tasks and state transitions offer a refresh without re-querying on progress.
watch(() => Object.values(live.jobs).filter((j) =>
  j.input_file_id === props.id || j.params?.second_file_id === props.id ||
  j.result?.output_file_id === props.id || j.result?.rejected_file_id === props.id ||
  (j.kind === 'vcf_filter' && j.result?.file_id === props.id) ||
  (Array.isArray(j.result?.output_file_ids) && j.result.output_file_ids.includes(props.id)),
).map((j) => j.id + ':' + j.state).join(','), () => { updated.value = true })
watch(() => live.reconnectTick, () => { updated.value = true })
onBeforeUnmount(stop)
</script>

<template>
  <section data-test="file-history" class="history" :aria-busy="loading">
    <div class="topline">
      <h3 ref="heading" tabindex="-1">
        <History :size="17" aria-hidden="true" />
        {{ l('关联任务', 'Linked jobs') }}
        <span v-if="result" class="num">{{ result.total }}</span>
      </h3>
      <button type="button" class="btn sm" data-test="file-history-refresh" @click="change(filter)">
        <RefreshCw :size="14" aria-hidden="true" />{{ t('common.refresh') }}
      </button>
    </div>
    <div class="filters" role="group" :aria-label="l('按文件用途筛选', 'Filter by file role')">
      <button v-for="(name, role) in filters" :key="role" type="button" :aria-pressed="role === filter"
        :data-test="'file-history-' + role" @click="change(role)">{{ name }}</button>
    </div>
    <p class="muted small">
      {{ l('按登记编号关联，最新任务在前。未记录编号的任务不显示。', 'Newest first. Only jobs linked to this registration ID appear here.') }}
    </p>
    <p v-if="updated || !live.connected" class="notice warn small" role="status">
      {{ !live.connected ? l('连接中断，状态可能已变化。', 'Connection lost. States may be outdated.')
        : l('任务有更新，刷新可查看最新状态。', 'Jobs have changed. Refresh to see the latest states.') }}
    </p>
    <p v-if="loading" role="status" class="muted">{{ t('common.loading') }}</p>
    <div v-else-if="error" class="notice warn" data-test="file-history-error" role="alert">
      {{ l('无法读取履历，请刷新或检查登记是否仍然有效。', 'Could not load history. Refresh or check the registration.') }}
    </div>
    <p v-else-if="!result?.items.length" class="muted empty-history" data-test="file-history-empty" role="status">
      {{ filter === 'output' ? l('未找到关联的生成任务。', 'No linked job created this registration.')
        : l('没有符合条件的关联任务。', 'No linked jobs for this view.') }}
    </p>
    <template v-else>
      <ol class="timeline">
        <li v-for="entry in result.items" :key="entry.id">
          <RouterLink :to="{path: '/jobs', query: {id: entry.id}}" data-test="file-history-job" :data-role="entry.role">
            <div class="job-top">
              <span class="role" :class="entry.role">{{ roles[entry.role] }}</span>
              <JobState :state="entry.state" />
            </div>
            <strong>{{ t('kinds.' + entry.kind) }} <ArrowUpRight :size="15" aria-hidden="true" /></strong>
            <small v-if="entry.kind === 'quickcheck' && entry.state === 'completed'" :class="{ issue: entry.quickcheck_passed !== true }">
              {{ entry.quickcheck_passed === true ? l('结构快检通过', 'Structure check passed') :
                entry.quickcheck_passed === false ? l('结构快检未通过', 'Structure check failed') :
                l('快检结果未知', 'Check result unknown') }}
            </small>
            <small v-if="tool(entry)">{{ tool(entry) }}</small>
            <small class="time">
              <time :datetime="entry.created_at">{{ dateTime(entry.created_at, locale) }}</time>
              <span class="mono">#{{ entry.id.slice(0,8) }}</span>
            </small>
          </RouterLink>
        </li>
      </ol>
      <div v-if="pages > 1" class="pager">
        <button type="button" class="btn sm" data-test="file-history-prev" :disabled="page <= 1"
          :aria-label="l('上一页', 'Previous page')" @click="turn(page - 1)">
          <ChevronLeft :size="16" aria-hidden="true" />
        </button>
        <span class="num" role="status">{{ page }} / {{ pages }}</span>
        <button type="button" class="btn sm" data-test="file-history-next" :disabled="page >= pages"
          :aria-label="l('下一页', 'Next page')" @click="turn(page + 1)">
          <ChevronRight :size="16" aria-hidden="true" />
        </button>
      </div>
    </template>
  </section>
</template>

<style scoped>
.history { padding: 14px; display: grid; gap: 12px; min-width: 0; overflow-wrap: anywhere; }
.topline, .job-top, .time, .pager { display: flex; align-items: center; justify-content: space-between; flex-wrap: wrap; gap: 6px; }
.history h3 { display: flex; align-items: center; gap: 7px; margin: 0; font-size: 15px; scroll-margin-top: 88px; }
.history h3 svg, strong svg { color: var(--primary); }
.history .num { font-size: 13px; color: var(--text-2); }
.history p, .timeline { margin: 0; }
.filters { display: flex; flex-wrap: wrap; padding: 3px; gap: 4px; background: var(--card-2); border-radius: 10px; border: 1px solid var(--border); }
.filters button { font: inherit; font-size: 13px; flex: 1 0 auto; cursor: pointer; padding: 6px; border: none; border-radius: 7px; background: transparent; color: var(--text-2); }
.filters button[aria-pressed=true] { color: var(--primary); background: var(--card); box-shadow: var(--shadow); font-weight: 650; }
.empty-history { padding: 20px 12px; text-align: center; background: var(--card-2); border-radius: 10px; }
.timeline { padding: 0; list-style: none; }
.timeline li { position: relative; padding: 0 0 10px 16px; }
.timeline li::before { content: ''; position: absolute; top: 16px; bottom: -16px; left: 4px; width: 2px; background: var(--border); }
.timeline li:last-child { padding-bottom: 0; }
.timeline li:last-child::before { display: none; }
.timeline li::after { content: ''; position: absolute; top: 13px; left: 0; width: 6px; height: 6px; border: 2px solid var(--primary); border-radius: 50%; background: var(--card); }
.timeline a { color: var(--text); display: grid; gap: 5px; border-radius: 10px; border: 1px solid var(--border); padding: 10px 12px; }
.timeline a:hover, .timeline a:focus-visible { text-decoration: none; border-color: var(--primary); background: var(--card-2); }
.timeline strong svg { vertical-align: middle; }
.timeline small, .time .mono { color: var(--text-2); font-size: 12px; }
.timeline small.issue { color: var(--danger); font-weight: 650; }
.role { color: var(--primary); font-size: 12px; font-weight: 650; }
.role.output { color: var(--success); }
.role.rejected { color: var(--warning); }
.pager { justify-content: center; gap: 16px; }
</style>
