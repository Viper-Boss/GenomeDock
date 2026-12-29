<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { computed, nextTick, onMounted, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRoute, useRouter } from 'vue-router'
import { Check, ChevronLeft, ChevronRight, Columns2, Folder, Plus, RefreshCw, Search, X } from 'lucide-vue-next'
import FileDrawer from '../components/FileDrawer.vue'
import CompareWorkspace from '../components/library/CompareWorkspace.vue'
import LibraryCheck from '../components/library/LibraryCheck.vue'
import ComparePick from '../components/library/ComparePick.vue'
import { validFileId } from '../components/library/fileCompare'
import type { PickedFile } from '../components/library/libraryCheck'
import FormatTag from '../components/FormatTag.vue'
import PathPicker from '../components/PathPicker.vue'
import { api } from '../api/client'
import { searchError, useFileSearch } from '../api/fileSearch'
import type { FileRecord } from '../api/types'
import { useApp } from '../stores/app'
import { useLive } from '../stores/live'
import { bytes, middle } from '../utils/format'

const GENOME_EXT = ['cram', 'bam', 'sam', 'vcf', 'gz', 'bcf', 'fastq', 'fq', 'fa', 'fasta', 'fna', 'gvcf', 'bgz']
const { t, locale } = useI18n()
const l = (zh: string, en: string) => locale.value === 'en' ? en : zh
const route = useRoute()
const router = useRouter()
const app = useApp()
const live = useLive()

const items = ref<FileRecord[]>([])
const total = ref(0)
const page = ref(1)
const pageSize = 50
const search = ref('')
const format = ref('')
const refFilter = ref('')
const sort = ref('created')
const loading = ref(true)
const listFailed = ref(false)
const selected = ref<string | null>(null)
const picked = ref<PickedFile[]>([])
const compareIds = ref<[string,string]>()
const compareOpen = ref<HTMLButtonElement>()
const comparePanel = ref<HTMLElement>()
const searchBox = ref<HTMLInputElement>()
let origin: HTMLElement | null = null
function focus(element?: HTMLElement | null) {
  const el = element?.isConnected && !element.matches(':disabled') ? element : searchBox.value
  el?.focus({ preventScroll: true })
  el?.scrollIntoView?.({ block: 'center' })
}
function pick(file: PickedFile) {
  const { id, name } = file
  if (!validFileId(id)) return
  if (picked.value.some(f => f.id === id)) {
    picked.value = picked.value.filter(f => f.id !== id)
  } else if (picked.value.length < 2) {
    picked.value.push({ id, name })
  } else return
  compareIds.value = undefined
}
function clearPicks() {
  compareIds.value = undefined
  picked.value = []
}
watch(() => app.auth, clearPicks, { flush: 'sync' })
function inspect(id: string, from: EventTarget | null = null) {
  if (!validFileId(id)) return
  origin = from instanceof HTMLElement ? from : null
  selected.value = id
}
function closeDetail() {
  const target = origin
  selected.value = null
  origin = null
  if (route.query.open) {
    const query = { ...route.query }
    delete query.open
    router.replace({ query })
  }
  nextTick(() => focus(target))
}
function removed() {
  picked.value = picked.value.filter(f => f.id !== selected.value)
  if (picked.value.length < 2) compareIds.value = undefined
  origin = null
  closeDetail()
  load()
}
function startCompare() {
  if (picked.value.length !== 2) return
  selected.value = null
  origin = null
  compareIds.value = [picked.value[0].id, picked.value[1].id]
  nextTick(() => {
    const el = comparePanel.value?.querySelector<HTMLElement>('[data-test="file-compare"]')
    el?.focus({ preventScroll: true })
    comparePanel.value?.scrollIntoView?.({ block: 'start' })
  })
}
function closeCompare() {
  compareIds.value = undefined
  nextTick(() => focus(compareOpen.value))
}
function dropPick(file?: PickedFile) {
  if (file) pick(file)
  else clearPicks()
  nextTick(() => focus(searchBox.value))
}
const picking = ref(route.query.import === '1')

const beginSearch = useFileSearch(search)
async function load() {
  const { list, signal } = beginSearch()
  loading.value = true
  listFailed.value = false
  try {
    const r = await list({ page: page.value, page_size: pageSize, sort: sort.value,
      format: format.value || undefined, reference: refFilter.value || undefined })
    if (signal.aborted) return
    // Removing the last item on a page must not turn a non-empty library
    // into an empty state. The page watcher cancels this request on retry.
    const last = Math.max(1, Math.ceil(r.total / pageSize))
    if (page.value > last) {
      page.value = last
      return
    }
    items.value = r.items
    total.value = r.total
  } catch {
    if (!signal.aborted) {
      listFailed.value = true
      items.value = []
      total.value = 0
    }
  } finally {
    if (!signal.aborted) loading.value = false
  }
}
onMounted(load)
watch(search, (_,__,cleanup) => {
  items.value = []
  total.value = 0
  loading.value = true
  const timer = window.setTimeout(() => {
    if(page.value===1) load()
    else page.value=1
  }, 250)
  cleanup(()=>window.clearTimeout(timer))
})
watch([format,refFilter,sort],()=>{
  if(page.value===1) load()
  else page.value=1
})
watch(page,load)
watch(() => live.filesTick, load)
watch(()=>route.query.import,v=>{picking.value=v==='1'})
watch(() => route.query.open, v => {
  if (typeof v === 'string') inspect(v)
}, { immediate: true })

// Only display counts and known categories. Backend messages and even
// redacted paths may include identifying filenames or private tool output.
function registrationFailures(errors: { error?: { code?: string } }[]) {
  const en = locale.value === 'en'
  const counts = new Map<string, number>()
  for (const item of errors) {
    let kind: string
    switch (item?.error?.code) {
      case 'NOT_FOUND':
        kind = en ? 'Not found' : '未找到文件'
        break
      case 'PATH_FORBIDDEN':
      case 'FORBIDDEN':
      case 'UNAUTHORIZED':
        kind = en ? 'Access denied' : '目录或访问权限受限'
        break
      case 'FORMAT_UNSUPPORTED':
      case 'INVALID_INPUT':
        kind = en ? 'Invalid input or format' : '输入或格式不支持'
        break
      case 'ENGINE_NOT_FOUND':
      case 'ENGINE_FAILED':
        kind = en ? 'Reader unavailable or failed' : '读取工具缺失或运行失败'
        break
      case 'CONFLICT':
        kind = en ? 'Registration conflict' : '登记冲突'
        break
      default:
        kind = en ? 'Other' : '其他'
    }
    counts.set(kind, (counts.get(kind) ?? 0) + 1)
  }
  const groups = [...counts].map(([label, n]) => label + ' ' + n)
  const title = en ? 'Failed registrations' : '登记失败'
  app.toast([title + ' ' + errors.length, ...groups].join(' · '), 'err')
}

async function register(paths: string[]) {
  if (!paths.length) return
  try {
    const r = await api.post<{ registered: FileRecord[]; errors: { error?: { code?: string } }[] }>('/api/v1/files/register', { paths })
    if (r.registered.length) app.toast(t('files.registered', { n: r.registered.length }), 'ok')
    if (r.errors.length) registrationFailures(r.errors)
    if (r.registered.length === 1) inspect(r.registered[0].id)
    load()
  } catch {
    app.toast(locale.value === 'en'
      ? 'Registration could not be confirmed. Refresh the library before retrying.'
      : '无法确认登记结果。请先刷新文件库，再重试。', 'err')
  }
}
const filtering = computed(()=>!!(search.value.trim() || format.value || refFilter.value))
function clearFilters(){
  search.value=''
  format.value=''
  refFilter.value=''
  page.value=1
}
const pages = computed(() => Math.max(1, Math.ceil(total.value / pageSize)))
function closePicker() {
  picking.value = false
  if (route.query.import) router.replace({ query: {} })
}
</script>

<template>
  <div class="page">
    <div class="page-head">
      <div><h1>{{ t('files.title') }}</h1><p>{{ t('files.subtitle') }}</p></div>
      <span class="spacer" />
      <router-link class="btn" to="/personal">{{ t('nav.delivery') }}</router-link>
      <button class="btn primary" @click="picking = true"><Plus :size="16" />{{ t('files.import') }}</button>
    </div>

    <div v-if="compareIds" ref="comparePanel" class="compare-panel">
      <CompareWorkspace :ids="compareIds" @close="closeCompare" @inspect="inspect" />
    </div>
    <LibraryCheck :picked="picked" @inspect="inspect" @pick="pick" />

    <div class="card toolbar">
      <div class="searchbox"><Search :size="16" class="faint" /><input ref="searchBox" v-model="search" type="search" autocomplete="off" spellcheck="false" :aria-label="t('common.search')" class="input" :placeholder="t('common.search')" /></div>
      <select v-model="format" :aria-label="t('files.filterFormat')" class="select">
        <option value="">{{ t('files.filterFormat') }}</option>
        <option v-for="f in ['cram', 'bam', 'sam', 'vcf', 'vcf_gz', 'bcf', 'fastq', 'fastq_gz', 'fasta', 'fasta_gz']" :key="f" :value="f">{{ f.replace('_gz', '.gz').toUpperCase() }}</option>
      </select>
      <select v-model="refFilter" :aria-label="t('files.filterRef')" class="select">
        <option value="">{{ t('files.filterRef') }}</option>
        <option value="matched">{{ t('files.refMatched') }}</option>
        <option value="unmatched">{{ t('files.refUnmatched') }}</option>
      </select>
      <select v-model="sort" :aria-label="locale==='en'?'Sort files':'文件排序'" class="select">
        <option value="created">{{ t('files.sortCreated') }}</option>
        <option value="name">{{ t('files.sortName') }}</option>
        <option value="size">{{ t('files.sortSize') }}</option>
      </select>
      <button class="btn icon-only" :title="t('common.refresh')" :aria-label="t('common.refresh')" @click="load"><RefreshCw :size="16" /></button>
    </div>

    <div class="layout" :class="{ withDrawer: !!selected }">
      <section class="card registry" :aria-label="t('files.title')">
        <div v-if="items.length" class="row wrap hint">
          <b>{{ l('登记文件', 'Registered files') }} · {{ total }}</b>
          <span class="muted"><Columns2 :size="14" aria-hidden="true" />
            {{ l('选两份可对比，翻页和搜索会保留选择。', 'Pick two to compare, even across pages and searches.') }}</span>
        </div>
        <div v-if="loading && !items.length" class="skeleton" style="height: 200px; margin: 16px" />
        <div v-else-if="listFailed" class="empty" role="alert">{{ searchError(locale) }}</div>
        <div v-else-if="!items.length && filtering" class="empty">
          <Search :size="32" class="icon"/>{{locale==='en'?'No files match the filters':'没有符合筛选条件的文件'}}
          <button class="btn" @click="clearFilters">{{locale==='en'?'Clear filters':'清空筛选'}}</button>
        </div>
        <div v-else-if="!items.length" class="empty">
          <Folder :size="40" class="icon" /><div>{{ t('files.empty') }}</div>
          <button class="btn primary" @click="picking = true">{{ t('files.import') }}</button>
        </div>
        <div v-else class="table-wrap">
          <table class="table">
            <thead>
              <tr><th>{{ l('对比', 'Pick') }}</th><th>{{ t('common.name') }}</th><th>{{ t('files.format') }}</th><th>{{ t('common.size') }}</th><th>{{ t('files.reference') }}</th><th>{{ t('files.index') }}</th><th>{{ t('files.quickcheck') }}</th><th>{{ t('files.depth') }}</th></tr>
            </thead>
            <tbody>
              <tr v-for="f in items" :key="f.id" class="clickable" :class="{ selected: f.id === selected }"
                  data-test="file-list-row" tabindex="0" @keydown.enter.self="inspect(f.id, $event.currentTarget)"
                  @keydown.space.self.prevent="inspect(f.id, $event.currentTarget)" @click="inspect(f.id, $event.currentTarget)">
                <td class="pick-cell">
                  <ComparePick :file="{id: f.id, name: f.display_name}" :picked="picked" :available="!!f.exists" compact @pick="pick" />
                </td>
                <td class="file-name">
                  <div class="ellipsis" :title="f.display_name"><bdi>{{ middle(f.display_name, 44) }}</bdi></div>
                  <div class="small faint ellipsis"><bdi>{{ f.path_redacted }}</bdi></div>
                  <span v-if="!f.exists" class="tag err">{{ t('files.missing') }}</span>
                </td>
                <td class="format-cell"><FormatTag :format="f.format" /></td>
                <td class="num size-cell">{{ bytes(f.byte_size) }}</td>
                <td :data-label="t('files.reference')">
                  <span v-if="f.reference_id" class="tag">{{ locale==='en' ? 'Linked' : '已关联' }}</span>
                  <span v-else-if="f.build_guess && f.build_guess.build !== 'unknown'" class="tag warn">{{ f.build_guess.build }}?</span>
                  <span v-else-if="['cram', 'bam', 'sam'].includes(f.format)" class="tag gray">{{ t('common.unknown') }}</span>
                  <span v-else class="faint">—</span>
                </td>
                <td :data-label="t('files.index')"><Check v-if="f.index_path && f.exists" :size="16" :aria-label="t('files.index')" /><span v-else>—</span></td>
                <td :data-label="t('files.quickcheck')"><span class="tag" :class="{ ok: f.quickcheck_status === 'passed', err: f.quickcheck_status === 'failed', gray: f.quickcheck_status === 'not_run' }">{{ f.quickcheck_status === 'passed' ? '✓' : f.quickcheck_status === 'failed' ? '✗' : '—' }}</span></td>
                <td class="small" :data-label="t('files.depth')">
                  <span v-if="f.computed_depth !== null" class="num">{{ f.computed_depth.toFixed(1) }}× <span class="faint">{{ t('files.computed') }}</span></span>
                  <span v-else-if="f.declared_depth !== null" class="num">{{ f.declared_depth }}× <span class="faint">{{ t('files.declared') }}</span></span>
                  <span v-else class="faint">—</span>
                </td>
              </tr>
            </tbody>
          </table>
        </div>
        <div v-if="pages > 1" class="row pager">
          <button class="btn sm" :aria-label="l('上一页文件','Previous files')" :disabled="page <= 1" @click="page--"><ChevronLeft :size="16" /></button>
          <span class="small num">{{ page }} / {{ pages }}</span>
          <button class="btn sm" :aria-label="l('下一页文件','Next files')" :disabled="page >= pages" @click="page++"><ChevronRight :size="16" /></button>
        </div>
      </section>
      <FileDrawer v-if="selected" :id="selected" @close="closeDetail" @removed="removed" />
    </div>

    <div v-if="picked.length && !compareIds && !selected" class="card pick-tray" role="region" :aria-label="l('已选对比文件', 'Selected files')">
      <div class="slots">
        <button v-for="(item, index) in picked" :key="item.id" class="slot" @click="dropPick(item)"
          :aria-label="l('移出对比','Remove from selection') + ' · ' + item.name">
          <b>{{ index === 0 ? 'A' : 'B' }}</b>
          <bdi class="ellipsis">{{ item.name }}</bdi>
          <X :size="14" aria-hidden="true" />
        </button>
        <span v-if="picked.length === 1" class="next">{{ l('再选一份', 'Pick one more') }}</span>
      </div>
      <div class="row">
        <button class="btn sm ghost" data-test="compare-clear" @click="dropPick()">{{ l('清空', 'Clear') }}</button>
        <button class="btn primary" data-test="compare-open" ref="compareOpen" :disabled="picked.length !== 2 || !live.connected" @click="startCompare">
          <Columns2 :size="16" aria-hidden="true" />{{ l('对比', 'Compare') }} · {{ picked.length }}/2
        </button>
      </div>
    </div>

    <PathPicker v-if="picking" mode="files" :filter-ext="GENOME_EXT" @pick="register" @close="closePicker" />
  </div>
</template>

<style scoped>
.compare-panel, .registry tr { scroll-margin-top: 88px; }
.registry { padding: 0; min-width: 0; container-type: inline-size; }
.hint { padding: 12px 14px; font-size: 13px; gap: 8px 18px; justify-content: space-between; }
.hint span { display: inline-flex; align-items: center; gap: 5px; }
.hint svg { flex-shrink: 0; }
.table .pick-cell { width: 62px; }
.file-name > .ellipsis { max-width: clamp(158px, 24cqw, 390px); }
.file-name > .ellipsis:first-child { font-weight: 600; }
.file-name .err { height: auto; white-space: normal; margin-top: 4px; padding-block: 3px; }
.registry tr.clickable:focus-visible { outline: 2px solid var(--primary); outline-offset: -2px; }
.table-wrap { border-radius: 0 0 var(--radius) var(--radius); }
.pick-tray {
  z-index: 8; position: sticky; bottom: 12px; display: flex; flex-wrap: wrap; align-items: center;
  gap: 10px; padding: 10px 14px; border-color: var(--primary); box-shadow: 0 7px 28px rgb(10 38 92 / 16%);
}
.slots { min-width: 0; display: flex; flex: 1 1 330px; align-items: center; gap: 12px; }
.slot {
  min-width: 0; flex: 1; font: inherit; font-size: 13px; cursor: pointer; line-height: 1.5;
  color: var(--text); background: var(--primary-soft); border: 1px solid transparent; border-radius: 9px;
  display: flex; gap: 6px; align-items: center; padding: 6px 8px;
}
.slot b { color: var(--primary); }
.slot svg { flex: none; margin-left: auto; }
.slot:hover, .slot:focus-visible { border-color: var(--primary); }
.next { font-size: 13px; color: var(--text-2); }
.pick-tray .row { margin-left: auto; }
@container (max-width: 780px) {
  .table-wrap { overflow: visible; }
  table.table, .table tbody { display: block; }
  .table thead { position: absolute; clip-path: inset(50%); width: 1px; height: 1px; overflow: hidden; }
  .table tr.clickable { display: grid; grid-template-columns: minmax(0,1fr) minmax(0,1fr) auto auto; gap: 6px 12px; padding: 14px; border-top: 1px solid var(--border); align-items: center; }
  .table tr.clickable td { padding: 0; min-width: 0; border-bottom: 0; }
  .table tr.clickable:hover, .table tr.selected { background: var(--primary-soft); }
  .file-name { grid-row: 1; grid-column: 1/4; }
  .file-name > .ellipsis { max-width: none; }
  .pick-cell { grid-row: 1; grid-column: 4; justify-self: end; text-align: right; }
  .format-cell { grid-column: 1; }
  .size-cell { grid-column: 2/-1; }
  .table td[data-label] { font-size: 13px; }
  td[data-label]::before { display: block; content: attr(data-label); font-size: 12px; color: var(--text-2); margin: 2px 0; }
}
@container (max-width: 500px) {
  .table tr.clickable { grid-template-columns: repeat(2,minmax(0,1fr)); gap: 6px 10px; }
  .table .pick-cell { grid-column: 2; grid-row: 2; width: auto; }
  .file-name { grid-column: 1/-1; }
  .format-cell { grid-row: 2; }
  .size-cell { grid-row: 3; grid-column: 1/3; }
  .table td[data-label] { overflow-wrap: anywhere; }
}

.toolbar { display: flex; gap: 8px; flex-wrap: wrap; padding: 12px; }
.searchbox { display: flex; align-items: center; gap: 6px; flex: 1; min-width: 200px; }
.searchbox .input { flex: 1; }
.layout { display: grid; grid-template-columns: minmax(0, 1fr); gap: 16px; align-items: start; }
.layout.withDrawer { grid-template-columns: minmax(0, 1fr) 380px; }
.pager { justify-content: center; padding: 10px; }
@media (max-width: 1200px) {
  .layout.withDrawer { grid-template-columns: minmax(0, 1fr); }
}
@media(max-width:700px){
.pick-tray { bottom: 6px; padding: 8px; gap: 6px; }
.pick-tray .row { flex-wrap: wrap; justify-content: end; }
.slots { gap: 6px; }
.toolbar .select { min-width: 0; max-width: 100%; }
.toolbar{display:grid;grid-template-columns:repeat(2,minmax(0,1fr)) 36px}
.toolbar select:last-of-type{grid-column:1/3}
.searchbox{min-width:0;grid-column:1/-1}
.toolbar .select{grid-row:2}
.toolbar select:last-of-type{grid-row:3}
.toolbar .icon-only{grid-column:3;grid-row:3}
}
</style>
