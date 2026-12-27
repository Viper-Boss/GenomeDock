<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { computed, onMounted, onUnmounted, reactive, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRoute, useRouter } from 'vue-router'
import { api, requestId } from '../api/client'
import { searchError, useFileSearch } from '../api/fileSearch'
import type { FileDetail, FileRecord, Job, VcfOptions, VcfQueryResult, VcfSummary } from '../api/types'
import VcfTransform from '../components/VcfTransform.vue'
import ClinvarBatch from '../components/ClinvarBatch.vue'
import PathPicker from '../components/PathPicker.vue'
import { useApp } from '../stores/app'
import { useLive } from '../stores/live'

const { t, locale } = useI18n()
const router = useRouter()
const route = useRoute()
const app = useApp()
const live = useLive()
const files = ref<FileRecord[]>([])
const total = ref(0)
const search = ref('')
const fileId = ref('')
const detail = ref<FileRecord | null>(null)
const loading = ref(false)
const querying = ref(false)
const submitting = ref(false)
const result = ref<VcfQueryResult | null>(null)
const outputDir = ref('')
const outputName = ref('')
const createIndex = ref(true)
const qualInput = ref<string | number>('')
watch(qualInput, value => { options.min_qual = String(value).trim() === '' ? null : Number(value) })
const picker = ref(false)
const lastJob = ref<Job | null>(null)
const options = reactive<VcfOptions>({ region: '', variant_id: '', variant_type: 'all', pass_only: false, min_qual: null })
const summary = computed(() => detail.value?.stats_json?.vcf as { data: VcfSummary; computed_at: string } | undefined)
const engine = computed(() => app.about?.engines.bcftools)
const activeJob = computed(() => lastJob.value ? live.jobs[lastJob.value.id] ?? lastJob.value : null)
const busyJob = computed(() => activeJob.value && !['completed', 'cancelled', 'failed', 'interrupted'].includes(activeJob.value.state))
const countKeys = ['number of samples', 'number of records', 'number of SNPs', 'number of indels', 'number of multiallelic sites']
const labels = ['samples', 'records', 'snps', 'indels', 'multiallelic']
let queryGeneration = 0
const beginSearch = useFileSearch(search)
watch(search, () => { loading.value = false }, { flush: 'sync' })
let disposed = false

async function loadFiles() {
  const { list, signal } = beginSearch()
  loading.value = true
  try {
    const lists = await Promise.all(['vcf', 'vcf_gz'].map(format =>
      list({ format, page_size: 200 })))
    if (signal.aborted) return
    files.value = lists.flatMap(v => v.items)
    total.value = lists.reduce((n, v) => n + v.total, 0)
    if (!files.value.some(f => f.id === fileId.value && f.exists)) fileId.value = ''
  } catch { if (!signal.aborted) app.toast(searchError(locale.value), 'err') }
  finally { if (!signal.aborted) loading.value = false }
}
async function loadDetail() {
  const id = fileId.value
  if (!id) { detail.value = null; return }
  try {
    const v = await api.get<FileDetail>(`/api/v1/files/${id}`)
    if (!disposed && id === fileId.value) detail.value = v.file
  } catch (e) { if (!disposed) app.fail(e) }
}
watch(fileId, () => {
  queryGeneration++
  result.value = null
  detail.value = null
  lastJob.value = null
  const name = files.value.find(f => f.id === fileId.value)?.display_name ?? 'variants'
  outputName.value = name.replace(/\.vcf(\.gz)?$/i, '') + '.filtered.vcf.gz'
  loadDetail()
})
watch(options, () => { queryGeneration++; result.value = null }, { deep: true })
watch(() => live.filesTick, loadDetail)
onMounted(async () => {
  const id = route.query.file
  await loadFiles()
  if (!disposed && !fileId.value && typeof id === 'string' && files.value.some(f => f.id === id && f.exists)) fileId.value = id
})
onUnmounted(() => { disposed = true; queryGeneration++ })

async function preview() {
  const generation = ++queryGeneration
  querying.value = true
  result.value = null
  try {
    const v = await api.post<VcfQueryResult>(`/api/v1/files/${fileId.value}/vcf/query`, { options: { ...options }, limit: 100 })
    if (!disposed && generation === queryGeneration) result.value = v
  } catch (e) { if (!disposed && generation === queryGeneration) app.fail(e) }
  finally { querying.value = false }
}
async function start(kind: 'vcf_stats' | 'vcf_filter') {
  submitting.value = true
  try {
    lastJob.value = await api.post<Job>('/api/v1/jobs', {
      kind, file_id: fileId.value, vcf_options: { ...options }, client_request_id: requestId(),
      ...(kind === 'vcf_filter' ? { output_dir: outputDir.value, output_name: outputName.value, create_index: createIndex.value } : {}),
    })
    app.toast(t('convert.started'), 'ok')
  } catch (e) { app.fail(e) }
  finally { submitting.value = false }
}
</script>

<template>
  <div class="page vcf">
    <div class="page-head"><div><h1>{{ t('vcf.title') }}</h1><p>{{ t('vcf.subtitle') }}</p></div><button class="btn" @click="router.push('/tools')">{{ t('nav.tools') }}</button></div>
    <p class="notice small">{{ t('vcf.local') }} · BCFtools {{ engine?.version ?? '—' }}</p>
    <p v-if="!engine?.ok" class="notice">{{ t('vcf.missingEngine') }}</p>
    <section class="card">
      <h2>{{ t('vcf.input') }}</h2>
      <form class="row wrap" @submit.prevent="loadFiles"><input v-model="search" autocomplete="off" spellcheck="false" class="input" :placeholder="t('vcf.search')" :aria-label="t('vcf.search')" /><button class="btn" :disabled="loading">{{ t('vcf.search') }}</button><button type="button" class="btn" @click="router.push('/files')">{{ t('vcf.register') }}</button></form>
      <label class="field">{{ t('vcf.input') }}<select v-model="fileId" class="select"><option value="">{{ t('convert.chooseFile') }}</option><option v-for="f in files" :key="f.id" :value="f.id" :disabled="!f.exists">{{ f.display_name }}</option></select></label>
      <p v-if="total > files.length" class="muted small">{{ t('vcf.listLimit') }}</p>
      <p v-if="detail" class="muted small">{{ detail.path_redacted }}</p>
      <p v-if="detail && !(detail.format === 'vcf_gz' && detail.bgzf && detail.index_path)" class="notice small">{{ t('vcf.unindexedTip') }}</p>
    </section>
    <VcfTransform :file="detail" />
    <ClinvarBatch :file-id="fileId" />
    <section class="card">
      <div class="row wrap"><h2>{{ t('vcf.stats') }}</h2><button class="btn primary" :disabled="!fileId || !engine?.ok || submitting || !!busyJob" @click="start('vcf_stats')">{{ t('vcf.compute') }}</button></div>
      <p class="muted small">{{ t('vcf.statsHelp') }}</p>
      <div v-if="summary" class="metrics">
        <div v-for="(key, i) in countKeys" :key="key"><span class="muted small">{{ t('vcf.' + labels[i]) }}</span><strong>{{ summary.data.counts[key]?.toLocaleString() ?? '—' }}</strong></div>
        <div><span class="muted small">Ti/Tv</span><strong>{{ summary.data.transversions ? summary.data.ti_tv?.toFixed(2) : '—' }}</strong></div>
      </div>
      <p v-if="summary" class="muted small">BCFtools stats · {{ summary.computed_at }}</p>
    </section>
    <section class="card">
      <h2>{{ t('vcf.conditions') }}</h2>
      <div class="form-grid">
        <label class="field">{{ t('vcf.region') }}<input v-model="options.region" class="input" placeholder="chr1:10000-20000" maxlength="160" /></label>
        <label class="field">{{ t('vcf.id') }}<input v-model="options.variant_id" class="input" placeholder="rs123" maxlength="200" /></label>
        <label class="field">{{ t('vcf.type') }}<select v-model="options.variant_type" class="select"><option value="all">{{ t('common.all') }}</option><option value="snps">SNP</option><option value="indels">Indel</option></select></label>
        <label class="field">{{ t('vcf.qual') }}<input v-model="qualInput" class="input" type="number" min="0" max="1000000000" step="any" /></label>
      </div>
      <label class="row"><input v-model="options.pass_only" type="checkbox" />{{ t('vcf.pass') }}</label>
      <p class="muted small">{{ t('vcf.regionHelp') }}</p>
      <button class="btn primary" :disabled="!fileId || !engine?.ok || querying" @click="preview">{{ querying ? t('common.loading') : t('vcf.preview') }}</button>
      <p class="muted small">{{ t('vcf.previewHelp') }}</p>
      <template v-if="result">
        <p v-if="result.has_more" class="notice">{{ t('vcf.more') }}</p>
        <p v-if="!result.rows.length" class="muted">{{ t('vcf.noRows') }}</p>
        <div v-else class="table-wrap"><table><thead><tr><th>CHROM</th><th>POS</th><th>ID</th><th>REF</th><th>ALT</th><th>QUAL</th><th>FILTER</th><th>INFO/DP</th></tr></thead><tbody><tr v-for="(row, i) in result.rows" :key="i"><td>{{ row.chromosome }}</td><td>{{ row.position }}</td><td>{{ row.id }}</td><td class="allele" :title="row.reference">{{ row.reference }}</td><td class="allele" :title="row.alternate">{{ row.alternate }}</td><td>{{ row.qual ?? '—' }}</td><td>{{ row.filter }}</td><td>{{ row.info_depth ?? '—' }}</td></tr></tbody></table></div>
      </template>
    </section>
    <section class="card">
      <h2>{{ t('vcf.export') }}</h2><p class="muted small">{{ t('vcf.exportHelp') }}</p>
      <label class="field">{{ t('vcf.outputDir') }}<div class="row"><input v-model="outputDir" class="input" :placeholder="t('vcf.defaultDir')" /><button class="btn" @click="picker = true">{{ t('vcf.browse') }}</button></div></label>
      <label class="field">{{ t('vcf.outputName') }}<input v-model="outputName" class="input" /></label>
      <label class="row"><input v-model="createIndex" type="checkbox" />{{ t('vcf.index') }}</label><p class="muted small">{{ t('vcf.indexHelp') }}</p>
      <button class="btn primary" :disabled="!fileId || !engine?.ok || !/\.vcf\.gz$/i.test(outputName) || submitting || !!busyJob" @click="start('vcf_filter')">{{ t('vcf.export') }}</button>
    </section>
    <div v-if="activeJob" class="notice row wrap"><span>{{ activeJob.title }} · {{ t('jobs.state.' + activeJob.state) }}</span><button class="btn sm" @click="router.push('/jobs?id=' + activeJob.id)">{{ t('vcf.viewJob') }}</button><span v-if="activeJob.error_message">{{ activeJob.error_message }}</span></div>
    <PathPicker v-if="picker" mode="dir" @close="picker = false" @pick="paths => { outputDir = paths[0] ?? ''; picker = false }" />
  </div>
</template>

<style scoped>
.vcf { display: flex; flex-direction: column; gap: 18px; }
.vcf .card { display: flex; flex-direction: column; gap: 12px; }
h2, p { margin: 0; }
h2 { font-size: 18px; }
.field { display: flex; flex-direction: column; gap: 6px; font-size: 14px; }
.form-grid, .metrics { display: grid; grid-template-columns: repeat(auto-fit, minmax(180px, 1fr)); gap: 16px; }
.metrics strong { display: block; font-size: 24px; margin-top: 8px; }
.allele { max-width: 180px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.table-wrap { overflow-x: auto; }
</style>
