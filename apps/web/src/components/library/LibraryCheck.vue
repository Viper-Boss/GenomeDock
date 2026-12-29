<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onDeactivated, ref, shallowRef, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import {
  ArrowUpRight, ChevronLeft, ChevronRight, CircleAlert, CopyCheck, Files, FileWarning,
  Fingerprint, Layers, RefreshCw, ScanLine, X,
} from 'lucide-vue-next'
import { api } from '../../api/client'
import { useApp } from '../../stores/app'
import { useLive } from '../../stores/live'
import { bytes, dateTime } from '../../utils/format'
import ComparePick from './ComparePick.vue'
import { categories, validate, type Filter, type LibraryCheck, type LibraryItem, type PickedFile } from './libraryCheck'

defineProps<{ picked: PickedFile[] }>()
defineEmits<{ inspect: [id: string, origin: EventTarget | null]; pick: [file: PickedFile] }>()
const { locale } = useI18n()
const l = (zh: string, en: string) => locale.value === 'en' ? en : zh
const app = useApp()
const live = useLive()
const startButton = ref<HTMLButtonElement>()
const panel = ref<HTMLElement>()
const list = ref<HTMLElement>()
const state = ref<'idle' | 'loading' | 'ready' | 'error' | 'stale' | 'limit' | 'busy'>('idle')
const data = shallowRef<LibraryCheck>()
const filter = ref<Filter>('all')
const page = ref(1)
const size = 8
const collections = computed(() => categories(data.value?.items ?? []))
// Number like-named registrations consistently across filters, without revealing directories.
const names = computed(() => {
  const total = new Map<string, number>()
  const index = new Map<string, number>()
  for (const item of data.value?.items ?? []) {
    const n = (total.get(item.name) ?? 0) + 1
    total.set(item.name, n)
    index.set(item.id, n)
  }
  return { total, index }
})
const sameGroups = computed(() => new Set(collections.value.same.map(f => f.same_group)).size)
const files = computed(() => collections.value[filter.value])
const pages = computed(() => Math.ceil(files.value.length / size))
const rows = computed(() => files.value.slice((page.value - 1) * size, page.value * size))
const available = computed(() => collections.value.all.length - collections.value.unavailable.length)
const recorded = computed(() => available.value - collections.value.unhashed.length)
const coverage = computed(() => available.value ? (100 * recorded.value) / available.value : 0)
const options = computed(() => [
  { id: 'all', icon: Files, label: l('所有登记', 'All files') },
  { id: 'unavailable', icon: FileWarning, label: l('不可用', 'Unavailable') },
  { id: 'same', icon: CopyCheck, label: l('摘要相同', 'Same hash') },
  { id: 'possible', icon: Layers, label: l('同大小待核', 'Size matches') },
  { id: 'unhashed', icon: Fingerprint, label: l('缺少摘要', 'No hash') },
  { id: 'warning', icon: CircleAlert, label: l('需要复核', 'Check alerts') },
] as const)
const advice = computed(() => ({
  all: l('按登记大小从大到小排列。各分类可重叠，点文件可查详情和任务履历。',
    'Largest registrations first. Categories can overlap. Open a file for details and job history.'),
  unavailable: l('请检查移动硬盘、NAS 授权或文件版本。若要保留新版，请换个位置另行登记。',
    'Check drives, NAS access and versions. Register a new version at a different location.'),
  same: l('同组的大小和已存 SHA-256 一致。可能是硬链接，不能据此认定有独立备份或可释放空间。请保留原件。',
    'Members share a size and stored SHA-256. They may be hard links. This does not confirm independent backups or reclaimable space. Keep originals.'),
  possible: l('同组大小相同，至少一份缺少摘要。可选两份重新计算。相同大小不代表内容相同。',
    'At least one member lacks a checksum. Compare two files and compute both hashes. Equal size alone is inconclusive.'),
  unhashed: l('当前可用但缺少有效 SHA-256。可到文件详情中计算，或选两份进行对比。',
    'These available files lack a valid SHA-256. Compute it in file details or pick two files to compare.'),
  warning: l('请先核对交付来源。有校验冲突时，旧摘要只作为历史记录，恢复原件并成功复算后才解除提示。',
    'Check the source. A checksum conflict hides the old hash until the original is restored and rechecked successfully.'),
}[filter.value]))
function tags(f: LibraryItem) {
  const result: string[] = []
  if (f.access === 'missing') result.push(l('原路径未找到', 'Not found at original location'))
  if (f.access === 'changed') result.push(l('大小或修改时间已变', 'Size or time changed'))
  if (f.access === 'unavailable') result.push(l('权限或登记待确认', 'Check access or record'))
  if (f.extension_mismatch) result.push(l('扩展名不符', 'Extension mismatch'))
  if (f.quickcheck_failed) result.push(l('快检未通过', 'Quick check failed'))
  if (f.checksum_conflict) result.push(l('校验冲突', 'Checksum conflict'))
  if (f.same_group) result.push(l('同摘要组 ', 'Hash group ') + f.same_group)
  if (f.size_group && filter.value === 'possible') result.push(l('同大小组 ', 'Size group ') + f.size_group)
  if (f.access === 'available' && !f.has_digest && !f.checksum_conflict) result.push(l('缺少摘要', 'No hash'))
  if (f.has_digest && !f.same_group) result.push(l('已存摘要', 'Hash on record'))
  return result
}

let owner: AbortController | undefined
let timeout: number | undefined
function discard(next: typeof state.value) {
  window.clearTimeout(timeout)
  owner?.abort()
  owner = undefined
  data.value = undefined
  state.value = next
  page.value = 1
  filter.value = 'all'
}
function reset() { discard('idle') }
onBeforeUnmount(reset)
onDeactivated(reset)
watch([() => app.auth, () => app.auth?.authenticated], reset, { flush: 'sync' })
watch([() => live.connected, () => live.filesTick], () => {
  if (state.value === 'ready' || state.value === 'loading') discard('stale')
}, { flush: 'sync' })

function focus(el?: HTMLElement) {
  if (!el?.isConnected) return
  el.focus({ preventScroll: true })
  el.scrollIntoView?.({ block: 'nearest' })
}
function close() {
  reset()
  nextTick(() => focus(startButton.value))
}
async function scan() {
  if (owner || !live.connected || !app.auth?.authenticated) return
  discard('loading')
  owner = new AbortController()
  const { signal } = owner
  timeout = window.setTimeout(() => discard('error'), 90000)
  nextTick(() => focus(panel.value))
  try {
    const response = await api.post<LibraryCheck>('/api/v1/library/check', {}, signal)
    if (signal.aborted) return
    if (!validate(response)) throw new Error()
    data.value = response
    filter.value = collections.value.unavailable.length ? 'unavailable'
      : collections.value.warning.length ? 'warning'
      : collections.value.same.length ? 'same'
      : collections.value.possible.length ? 'possible' : 'all'
    state.value = 'ready'
  } catch (e) {
    if (signal.aborted) return
    const code = (e as { body?: { code?: string } } | undefined)?.body?.code
    discard(code === 'RATE_LIMITED' ? 'busy' : code === 'INVALID_INPUT' ? 'limit' : code === 'CONFLICT' ? 'stale' : 'error')
  } finally {
    if (!signal.aborted) {
      owner = undefined
      window.clearTimeout(timeout)
      timeout = window.setTimeout(() => discard('stale'), 300000)
    }
  }
}
function changePage(to: number) {
  if (to < 1 || to > pages.value) return
  page.value = to
  nextTick(() => {
    list.value?.focus({ preventScroll: true })
    list.value?.scrollIntoView?.({ block: 'start' })
  })
}
</script>

<template>
  <section class="card inventory" :aria-label="l('文件库体检', 'Library check')">
    <header class="bar">
      <span class="scan-icon"><ScanLine :size="23" aria-hidden="true" /></span>
      <div class="title">
        <h2>{{ l('文件库体检', 'Library check') }}</h2>
        <p>{{ l('核对全部登记的可用性和已有摘要。不会重读文件内容或删除文件。', 'Review availability and saved checksums across the library. No content scan or deletion.') }}</p>
      </div>
      <button v-if="state === 'idle'" class="btn start" data-test="library-start" type="button" ref="startButton" :disabled="!live.connected" @click="scan">
        {{ l('开始体检', 'Check library') }} <ArrowUpRight :size="16" aria-hidden="true" />
      </button>
      <button v-else-if="state === 'loading'" class="btn" data-test="library-cancel" @click="close">{{ l('取消', 'Cancel') }}</button>
      <div v-else class="row wrap">
        <button class="btn sm" data-test="library-recheck" :disabled="!live.connected" @click="scan">
          <RefreshCw :size="14" aria-hidden="true" />{{ l('重新体检', 'Recheck') }}
        </button>
        <button class="btn sm icon-only" data-test="library-close" :aria-label="l('关闭体检', 'Close check')" @click="close">
          <X :size="16" aria-hidden="true" />
        </button>
      </div>
    </header>
    <p v-if="!live.connected" role="status">{{ l('等待恢复与本地服务的连接。', 'Waiting for the local service to reconnect.') }}</p>
    <div v-if="state !== 'idle'" tabindex="-1" ref="panel" class="content" @keydown.esc.prevent="close">
      <div v-if="state === 'loading'" role="status">
        {{ l('正在核对登记位置、大小和修改时间…', 'Checking locations, sizes and modification times…') }}
        <div class="progress indeterminate" />
      </div>
      <p v-else-if="state === 'stale'" role="status" data-test="library-stale">
        {{ l('体检已过期，或文件库、连接有变化。请重新体检。', 'The check expired or the library or connection changed. Run the check again.') }}
      </p>
      <p v-else-if="state === 'limit'" role="alert">{{ l('超过 10,000 条登记，未生成部分结果。请使用下方文件列表筛选。', 'Over 10,000 records. No partial results. Use the file list below.') }}</p>
      <p v-else-if="state === 'busy'" role="alert">{{ l('另一项体检尚未结束。请稍后重试。', 'A check is still in progress. Try again shortly.') }}</p>
      <p v-else-if="state === 'error'" role="alert">{{ l('体检未完成，请检查服务连接和目录权限后重试。', 'Check incomplete. Verify the connection and folder access, then retry.') }}</p>
      <div v-else-if="data" data-test="library-results">
        <div class="summary">
          <div class="recorded">
            <strong>{{ l('可用文件中已有 SHA-256', 'Available files with SHA-256') }}</strong>
            <span class="num">{{ recorded }} / {{ available }}</span>
            <div class="meter" aria-hidden="true"><span :style="{width: coverage+'%'}" /></div>
          </div>
          <p role="status">{{ l('相同摘要', 'Matching checksums') }} · <b>{{ sameGroups }} {{ l('组', sameGroups === 1 ? 'group' : 'groups') }}</b>
            <br />{{ dateTime(data.checked_at, locale) }}
          </p>
        </div>
        <div class="filters" role="group" :aria-label="l('体检分类', 'Categories')">
          <button v-for="o in options" :key="o.id" :data-test="'library-filter-' + o.id" :aria-pressed="filter === o.id"
            @click="filter = o.id; page = 1">
            <component :is="o.icon" :size="16" aria-hidden="true" />
            <b class="num">{{ collections[o.id].length }}</b>
            <span>{{ o.label }}</span>
          </button>
        </div>
        <p class="tip">{{ advice }}</p>
        <div ref="list" tabindex="-1" class="entries">
          <p v-if="!rows.length" class="none" role="status">{{ l('这个分类暂无记录。', 'No records in this category.') }}</p>
          <div v-for="f in rows" :key="f.id" class="entry" data-test="library-entry">
            <div class="identity">
              <strong><bdi>{{ f.name }}</bdi></strong>
              <p>{{ f.format.replace('_gz', '.gz').toUpperCase() }} · {{ bytes(f.bytes) }}
                <span v-if="(names.total.get(f.name) ?? 0) > 1"> · {{ l('同名', 'Same name') }} {{ names.index.get(f.id) }}/{{ names.total.get(f.name) }}</span>
              </p>
            </div>
            <div class="markers">
              <span v-for="tag in tags(f)" :key="tag" :class="{ warn: f.access !== 'available' || f.extension_mismatch || f.quickcheck_failed || f.checksum_conflict }">{{ tag }}</span>
            </div>
            <div class="tools">
              <ComparePick v-if="f.access === 'available'" :picked="picked" :file="f" available @pick="$emit('pick', $event)" />
              <button class="btn sm" data-test="library-inspect" @click="$emit('inspect', f.id, $event.currentTarget)">
                {{ l('详情', 'Details') }} <ArrowUpRight :size="14" aria-hidden="true" />
              </button>
            </div>
          </div>
        </div>
        <div v-if="pages > 1" class="pagination">
          <button class="btn sm icon-only" :aria-label="l('体检上一页','Previous results')" :disabled="page <= 1" @click="changePage(page - 1)"><ChevronLeft :size="16" /></button>
          <span class="num" aria-live="polite">{{ page }} / {{ pages }}</span>
          <button class="btn sm icon-only" :aria-label="l('体检下一页','Next results')" :disabled="page >= pages" @click="changePage(page + 1)"><ChevronRight :size="16" /></button>
        </div>
      </div>
    </div>
  </section>
</template>

<style scoped>
.inventory { padding: 16px 18px; min-width: 0; container-type: inline-size; background: linear-gradient(130deg, var(--primary-soft), transparent 330px), var(--card); }
.bar, .summary, .tools, .pagination, .markers { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; }
.bar { gap: 12px; }
.scan-icon { display: grid; place-items: center; width: 40px; height: 40px; border-radius: 12px; background: var(--card); color: var(--primary); border: 1px solid var(--border); }
.title { flex: 1 1 285px; }
h2 { font-size: 17px; margin: 0; line-height: 1.5; }
p { margin: 3px 0 0; font-size: 13px; line-height: 1.6; color: var(--text-2); }
.content { margin-top: 16px; border-top: 1px solid var(--border); padding-top: 14px; }
.content, .entries { scroll-margin-top: 90px; }
.content:focus, .entries:focus { outline: none; }
.start { background: var(--primary); color: var(--primary-ink); border-color: var(--primary); }
.start:hover:not(:disabled) { background: var(--primary-hover); color: var(--primary-ink); }
.summary { justify-content: space-between; margin-bottom: 14px; gap: 16px; }
.summary p { font-size: 12px; text-align: right; margin: 0; }
.summary b { color: var(--text); }
.recorded { display: grid; grid-template-columns: 1fr auto; gap: 8px; flex: 1 1 230px; align-items: center; max-width: 440px; }
.recorded .num { color: var(--success); font-weight: 650; }
.meter { height: 6px; grid-column: 1/-1; border-radius: 6px; background: var(--border); }
.meter span { display: block; height: 100%; border-radius: inherit; background: var(--success); }
.filters { display: grid; grid-template-columns: repeat(6,minmax(0,1fr)); gap: 8px; }
.filters button { border: 1px solid var(--border); background: var(--card); font: inherit; cursor: pointer; padding: 10px 12px; color: var(--text-2); text-align: left; border-radius: 11px; display: grid; grid-template-columns: 1fr auto; align-items: center; gap: 2px; }
.filters button[aria-pressed=true] { color: var(--primary); border-color: currentColor; background: var(--primary-soft); }
.filters button:hover { border-color: var(--primary); }
.filters button:focus-visible { outline: 2px solid var(--primary); outline-offset: 2px; }
.filters span { grid-column: 1/-1; font-size: 13px; }
.filters b { font-size: 18px; }
.tip { margin: 14px 0 10px; }
.entries { border-block: 1px solid var(--border); }
.entry { display: grid; grid-template-columns: minmax(0,1.4fr) minmax(0,1fr) auto; gap: 14px; align-items: center; padding-block: 12px; }
.entry + .entry { border-top: 1px solid var(--border); }
.identity { overflow-wrap: anywhere; }
.identity p { font-variant-numeric: tabular-nums; }
.markers span { color: var(--deep); background: var(--card-2); border: 1px solid var(--border); font-size: 12px; padding: 3px 8px; border-radius: 6px; }
.markers .warn { color: var(--warning); }
.none { padding: 14px 0; }
.pagination { margin-top: 14px; justify-content: center; }
.tools .btn { min-height: 34px; }
@container (max-width: 780px) {
  .filters { grid-template-columns: repeat(3,minmax(0,1fr)); }
  .entry { grid-template-columns: minmax(0,1fr) auto; gap: 6px 10px; }
  .markers { grid-column: 1; }
  .tools { grid-column: 2; grid-row: 1/3; }
}
@container (max-width: 480px) {
  .scan-icon { display: none; }
  .title { flex-basis: 100%; }
  .summary { gap: 8px; }
  .summary p { text-align: left; }
  .filters { grid-template-columns: repeat(2,minmax(0,1fr)); }
  .filters button { padding: 8px 10px; }
  .entry { grid-template-columns: minmax(0,1fr); }
  .tools { grid-column: 1; grid-row: auto; margin-top: 4px; }
}
</style>
