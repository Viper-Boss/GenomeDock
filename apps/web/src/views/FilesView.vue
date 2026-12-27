<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { computed, onMounted, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRoute, useRouter } from 'vue-router'
import { Folder, Plus, RefreshCw, Search } from 'lucide-vue-next'
import FileDrawer from '../components/FileDrawer.vue'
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
const selected = ref<string | null>((route.query.open as string) || null)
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
watch(() => route.query.open, (v) => v && (selected.value = v as string))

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
    if (r.registered.length === 1) selected.value = r.registered[0].id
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

    <div class="card toolbar">
      <div class="searchbox"><Search :size="16" class="faint" /><input v-model="search" type="search" autocomplete="off" spellcheck="false" :aria-label="t('common.search')" class="input" :placeholder="t('common.search')" /></div>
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
      <button class="btn icon-only" :title="t('common.refresh')" @click="load"><RefreshCw :size="16" /></button>
    </div>

    <div class="layout" :class="{ withDrawer: !!selected }">
      <section class="card" style="padding: 0">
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
              <tr><th>{{ t('common.name') }}</th><th>{{ t('files.format') }}</th><th>{{ t('common.size') }}</th><th>{{ t('files.reference') }}</th><th>{{ t('files.index') }}</th><th>{{ t('files.quickcheck') }}</th><th>{{ t('files.depth') }}</th></tr>
            </thead>
            <tbody>
              <tr v-for="f in items" :key="f.id" class="clickable" :class="{ selected: f.id === selected }" tabindex="0" @keydown.enter="selected = f.id" @click="selected = f.id">
                <td>
                  <div class="ellipsis" :title="f.path_redacted" style="max-width: 320px">{{ middle(f.display_name, 44) }}</div>
                  <div class="small faint ellipsis" style="max-width: 320px">{{ f.path_redacted }}<span v-if="!f.exists" class="tag err" style="margin-left: 6px">{{ t('files.missing') }}</span></div>
                </td>
                <td><FormatTag :format="f.format" /></td>
                <td class="num">{{ bytes(f.byte_size) }}</td>
                <td>
                  <span v-if="f.reference_id" class="tag">{{ locale==='en' ? 'Linked' : '已关联' }}</span>
                  <span v-else-if="f.build_guess && f.build_guess.build !== 'unknown'" class="tag warn">{{ f.build_guess.build }}?</span>
                  <span v-else-if="['cram', 'bam', 'sam'].includes(f.format)" class="tag gray">{{ t('common.unknown') }}</span>
                  <span v-else class="faint">—</span>
                </td>
                <td>{{ f.index_path ? '✓' : '—' }}</td>
                <td><span class="tag" :class="{ ok: f.quickcheck_status === 'passed', err: f.quickcheck_status === 'failed', gray: f.quickcheck_status === 'not_run' }">{{ f.quickcheck_status === 'passed' ? '✓' : f.quickcheck_status === 'failed' ? '✗' : '—' }}</span></td>
                <td class="small">
                  <span v-if="f.computed_depth !== null" class="num">{{ f.computed_depth.toFixed(1) }}× <span class="faint">{{ t('files.computed') }}</span></span>
                  <span v-else-if="f.declared_depth !== null" class="num">{{ f.declared_depth }}× <span class="faint">{{ t('files.declared') }}</span></span>
                  <span v-else class="faint">—</span>
                </td>
              </tr>
            </tbody>
          </table>
        </div>
        <div v-if="pages > 1" class="row pager">
          <button class="btn sm" :disabled="page <= 1" @click="page--">‹</button>
          <span class="small num">{{ page }} / {{ pages }}</span>
          <button class="btn sm" :disabled="page >= pages" @click="page++">›</button>
        </div>
      </section>
      <FileDrawer v-if="selected" :id="selected" @close="selected = null" @removed="selected = null; load()" />
    </div>

    <PathPicker v-if="picking" mode="files" :filter-ext="GENOME_EXT" @pick="register" @close="closePicker" />
  </div>
</template>

<style scoped>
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
.toolbar{display:grid;grid-template-columns:repeat(2,minmax(0,1fr)) 36px}
.toolbar select:last-of-type{grid-column:1/3}
.searchbox{min-width:0;grid-column:1/-1}
.toolbar .select{grid-row:2}
.toolbar select:last-of-type{grid-row:3}
.toolbar .icon-only{grid-column:3;grid-row:3}
}
</style>
