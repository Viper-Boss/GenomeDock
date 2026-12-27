<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { nextTick, onMounted, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRoute, useRouter } from 'vue-router'
import { Database, Download, ExternalLink, FileUp, Info, ListTree, Trash2, Zap } from 'lucide-vue-next'
import PathPicker from '../components/PathPicker.vue'
import Modal from '../components/Modal.vue'
import RemoveRegistration from '../components/RemoveRegistration.vue'
import VersionEvidencePanel from '../components/VersionEvidencePanel.vue'
import { api, requestId } from '../api/client'
import type { CatalogEntry, ReferenceRecord, VersionEvidence } from '../api/types'
import { useApp } from '../stores/app'
import { useLive } from '../stores/live'
import { bytes, dateTime, num } from '../utils/format'
import { openExternal } from '../utils/desktop'

const { t, locale } = useI18n()
const route = useRoute()
const router = useRouter()
const app = useApp()
const live = useLive()
const tab = ref<'local' | 'catalog'>('local')
const refs = ref<ReferenceRecord[]>([])
const catalog = ref<CatalogEntry[]>([])
const loading = ref(true)
const picking = ref(route.query.import === '1')
watch(()=>route.query.import,v=>{picking.value=v==='1'})
const importName = ref('')
const contigs = ref<{ ref: ReferenceRecord; versions: VersionEvidence[]; rows: { name: string; length: number; md5: string }[] } | null>(null)
const liveLoading = ref(false)
const removing = ref('')
const tabs = ref<HTMLElement>()
let loadVersion = 0

async function load(liveSizes = false) {
  const version = ++loadVersion
  try {
    const [r, c] = await Promise.all([api.get<ReferenceRecord[]>('/api/v1/references'), api.get<CatalogEntry[]>(`/api/v1/references/catalog?live=${liveSizes}`)])
    if (version !== loadVersion) return
    refs.value = r
    catalog.value = c
    if (!r.length && tab.value === 'local' && !route.query.import) tab.value = 'catalog'
  } catch {
    if (version === loadVersion) app.toast(locale.value === 'en' ? 'Cannot refresh references.' : '无法刷新参考基因组列表。', 'err')
  } finally {
    if (version === loadVersion) loading.value = false
  }
}
onMounted(() => load())
watch(() => live.refsTick, () => load())

async function fetchSizes() {
  liveLoading.value = true
  await load(true)
  liveLoading.value = false
}
async function importFasta(paths: string[]) {
  if (!paths[0]) return
  try {
    await api.post('/api/v1/references/import', { path: paths[0], name: importName.value })
    importName.value = ''
    tab.value = 'local'
    app.toast(t('convert.started'), 'ok')
    load()
  } catch (e) {
    app.fail(e)
  }
}
async function download(c: CatalogEntry) {
  try {
    await api.post('/api/v1/references/download', { resource_id: c.id, client_request_id: requestId() })
    app.toast(t('refs.downloadStarted'), 'ok')
    router.push('/downloads')
  } catch (e) {
    app.fail(e)
  }
}
function removed() {
  refs.value = refs.value.filter(r => r.id !== removing.value)
  if (!refs.value.length && !route.query.import) tab.value = 'catalog'
  removing.value = ''
  app.toast(locale.value === 'en' ? 'Registration removed. FASTA and indexes kept.' : '已移除登记，FASTA 和索引文件已保留。', 'ok')
  nextTick(() => tabs.value?.querySelector<HTMLButtonElement>('button.active')?.focus())
  load()
}
async function showContigs(r: ReferenceRecord) {
  try {
    contigs.value = { ref: r, versions: await api.get(`/api/v1/references/${r.id}/versions`), rows: await api.get(`/api/v1/references/${r.id}/contigs`) }
  } catch (e) {
    app.fail(e)
  }
}
const stCls = (s: string) => ({ verified: 'ok', validating: '', pending: 'warn', failed: 'err' })[s] ?? 'gray'
function closePicker() {
  picking.value = false
  if (route.query.import) router.replace({ query: {} })
}
</script>

<template>
  <div class="page">
    <router-link v-if="app.usage?.offline" class="notice small" to="/settings?tab=privacy">{{ locale==='en' ? 'Offline · Privacy settings' : '已离线 · 隐私设置' }} →</router-link>
    <div class="page-head">
      <div><h1>{{ t('refs.title') }}</h1><p>{{ t('refs.subtitle') }}</p></div>
      <span class="spacer" />
      <input v-model="importName" class="input" :placeholder="t('refs.importName')" style="width: 180px" />
      <button class="btn primary" @click="picking = true"><FileUp :size="16" />{{ t('refs.importLocal') }}</button>
    </div>

    <div ref="tabs" class="tabs">
      <button :class="{ active: tab === 'local' }" @click="tab = 'local'">{{ t('refs.local') }} ({{ refs.length }})</button>
      <button :class="{ active: tab === 'catalog' }" @click="tab = 'catalog'">{{ t('refs.catalog') }} ({{ catalog.length }})</button>
    </div>

    <section v-if="tab === 'local'" class="card" style="padding: 0">
      <div v-if="loading" class="skeleton" style="height: 160px; margin: 16px" />
      <div v-else-if="!refs.length" class="empty"><Database :size="40" class="icon" /><div>{{ t('refs.empty') }}</div>
        <button class="btn primary" @click="tab = 'catalog'">{{ t('refs.catalog') }}</button></div>
      <div v-else class="table-wrap">
        <table class="table">
          <thead><tr><th>{{ t('common.name') }}</th><th>{{ t('common.status') }}</th><th>{{ t('refs.seqCount') }}</th><th>{{ t('refs.totalLength') }}</th><th>{{ t('common.size') }}</th><th>{{ t('refs.linked') }}</th><th>{{ t('refs.source') }}</th><th>{{ t('common.time') }}</th><th></th></tr></thead>
          <tbody>
            <tr v-for="(r, i) in refs" :key="r.id">
              <td><b>{{ r.name }}</b><div class="small faint">{{ r.release_id ?? '' }}</div></td>
              <td><span class="tag" :class="stCls(r.validation_status)">{{ t('refs.' + r.validation_status) }}</span></td>
              <td class="num">{{ num(r.seq_count) }}</td>
              <td class="num">{{ num(r.total_length) }}</td>
              <td class="num">{{ bytes(r.total_bytes) }}</td>
              <td class="num">{{ r.linked_files }}</td>
              <td class="small ellipsis" style="max-width: 200px" :title="r.source_uri ?? ''">{{ r.source_uri ?? '—' }}</td>
              <td class="small">{{ dateTime(r.downloaded_at ?? r.created_at, locale) }}</td>
              <td class="row">
                <button class="btn sm icon-only" :title="t('refs.contigs')" :disabled="r.validation_status !== 'verified'" @click="showContigs(r)"><ListTree :size="15" /></button>
                <button class="btn sm icon-only danger" aria-haspopup="dialog" :title="locale === 'en' ? 'Remove registration' : '移除登记'" :aria-label="locale === 'en' ? `Remove reference registration, row ${i + 1}` : `移除第 ${i + 1} 行参考基因组登记`" @click="removing = r.id"><Trash2 :size="15" /></button>
              </td>
            </tr>
          </tbody>
        </table>
      </div>
    </section>

    <template v-else>
      <div class="row"><span class="small muted">{{ t('dl.privateNote') }}</span><span class="spacer" /><button class="btn sm" :disabled="app.usage?.offline || liveLoading" @click="fetchSizes">{{ t('refs.liveSize') }}</button></div>
      <div class="catalog">
        <article v-for="c in catalog" :key="c.id" class="card res">
          <div class="row wrap">
            <b class="rn">{{ c.name }}</b>
            <span v-if="c.recommended" class="tag ok">{{ t('refs.recommended') }}</span>
            <span class="tag">{{ c.build }}</span>
            <span v-for="x in c.components" :key="x" class="tag gray">{{ x }}</span>
          </div>
          <p class="muted small" style="margin: 0">{{ locale === 'en' ? c.description_en : c.description_zh }}</p>
          <dl class="kv small">
            <dt>{{ t('refs.provider') }}</dt><dd>{{ c.provider }} · <code>{{ c.release }}</code></dd>
            <dt>{{ t('refs.size') }}</dt><dd class="num">{{ c.remote_size !== null ? bytes(c.remote_size) : c.remote_error ? `${t('refs.sizeUnknown')} (${c.remote_error})` : t('refs.sizeUnknown') }} · {{ c.compression }}</dd>
            <dt>{{ t('refs.checksum') }}</dt><dd>{{ c.checksum ? c.checksum.algo.toUpperCase() : t('refs.noChecksum') }}</dd>
            <dt>{{ t('refs.license') }}</dt><dd>{{ locale === 'en' ? c.license_en : c.license_zh }}</dd>
            <dt>{{ t('refs.source') }}</dt><dd class="ellipsis"><code :title="c.url">{{ c.file_name }}</code></dd>
          </dl>
          <div class="row">
            <span v-if="c.has_torrent" class="tag violet"><Zap :size="13" />{{ t('refs.bt') }}</span>
            <span v-else class="tag gray">{{ t('refs.httpOnly') }}</span>
            <span class="spacer" />
            <button class="btn sm ghost" @click="openExternal(c.homepage)"><ExternalLink :size="14" /></button>
            <span v-if="c.local_status === 'verified'" class="tag ok">{{ t('refs.downloaded') }}</span>
            <button v-else-if="c.download_id" class="btn sm" @click="router.push('/downloads')"><Info :size="14" />{{ t('refs.downloading') }}</button>
            <button v-else class="btn sm primary" :disabled="app.usage?.offline" @click="download(c)"><Download :size="14" />{{ t('refs.download') }}</button>
          </div>
        </article>
      </div>
    </template>

    <RemoveRegistration v-if="removing" :key="removing" kind="reference" :id="removing" @close="removing = ''" @removed="removed" />
    <PathPicker v-if="picking" mode="files" :multiple="false" :filter-ext="['fa', 'fasta', 'fna', 'gz', 'bgz']" @pick="importFasta" @close="closePicker" />
    <Modal v-if="contigs" :title="`${contigs.ref.name} · ${t('refs.contigs')}`" :width="760" @close="contigs = null">
      <VersionEvidencePanel :items="contigs.versions" />
      <div class="table-wrap" style="max-height: 50vh">
        <table class="table">
          <thead><tr><th>SN</th><th>LN</th><th>M5</th></tr></thead>
          <tbody><tr v-for="c in contigs.rows" :key="c.name"><td>{{ c.name }}</td><td class="num">{{ num(c.length) }}</td><td class="mono small">{{ c.md5 }}</td></tr></tbody>
        </table>
      </div>
    </Modal>
  </div>
</template>

<style scoped>
.catalog { display: grid; grid-template-columns: repeat(auto-fill, minmax(340px, 1fr)); gap: 16px; }
.res { display: flex; flex-direction: column; gap: 10px; }
.rn { font-size: 15.5px; }
</style>
