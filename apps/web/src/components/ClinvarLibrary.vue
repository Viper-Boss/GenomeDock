<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { computed, onMounted, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRouter } from 'vue-router'
import { Database, Download, Search, Trash2 } from 'lucide-vue-next'
import { api, requestId } from '../api/client'
import type { Job } from '../api/types'
import { useApp } from '../stores/app'
import PathPicker from './PathPicker.vue'

interface Release { date: string; assembly: string; records: number; sha256: string }
interface Evidence {
  variation_id: number; classification: string | null; review: string | null
  conflicts: string | null; conflict: boolean; condition: string | null
}
const { locale } = useI18n()
const l = (zh: string, en: string) => locale.value === 'en' ? en : zh
const app = useApp()
const router = useRouter()
const releases = ref<Release[]>([])
const selected = ref('')
const db = computed(() => releases.value.find(x => x.sha256 === selected.value))
const picking = ref(false)
const updateAssembly = ref('GRCh38')
async function update() {
  if (pending.value || app.usage?.offline !== false) return
  pending.value = true
  try {
    const job = await api.post<Job>('/api/v1/jobs', {
      kind:'clinvar_update', clinvar_assembly:updateAssembly.value, client_request_id:requestId(),
    })
    await router.push('/jobs?id=' + job.id)
  } catch (e) { app.fail(e) } finally { pending.value = false }
}
const checksum = ref('')
const path = ref('')
const pending = ref(false)
const confirmDelete = ref(false)
const results = ref<Evidence[] | null>(null)
const chrom = ref('')
const pos = ref<number>()
const reference = ref('')
const alternate = ref('')
const assembly = ref('')
let generation = 0
watch([selected, chrom, pos, reference, alternate, assembly], () => {
  results.value = null
  generation++
  confirmDelete.value = false
})
async function refresh() {
  try {
    releases.value = await api.get('/api/v1/clinvar')
    if (!db.value) selected.value = releases.value[0]?.sha256 ?? ''
  } catch (e) { app.fail(e) }
}
onMounted(refresh)

async function build() {
  pending.value = true
  try {
    const job = await api.post<Job>('/api/v1/jobs', {
      kind: 'clinvar_import', clinvar_path: path.value, clinvar_checksum: checksum.value.trim(), client_request_id: requestId(),
    })
    await router.push('/jobs?id=' + job.id)
  } catch (e) { app.fail(e) } finally { pending.value = false }
}
async function remove() {
  pending.value = true
  try {
    await api.del('/api/v1/clinvar/' + selected.value)
    selected.value = ''
    await refresh()
  } catch (e) { app.fail(e) } finally { pending.value = false; confirmDelete.value = false }
}
async function lookup() {
  if (!db.value || assembly.value !== db.value.assembly) return
  const current = ++generation
  pending.value = true
  results.value = null
  try {
    const rows = await api.post<Evidence[]>('/api/v1/clinvar/query', {
      sha256: selected.value, assembly: assembly.value, chrom: chrom.value.trim(), pos: pos.value,
      reference: reference.value.trim(), alternate: alternate.value.trim(),
    })
    if (generation === current) results.value = rows
  } catch (e) { app.fail(e) } finally { pending.value = false }
}
const show = (value: string | null) => value?.replaceAll('_', ' ') || l('未知', 'Unknown')
</script>
<template>
  <section class="card library stack">
    <div class="row wrap">
      <Database :size="21" /><b>ClinVar · {{ l('本地变异证据库','Local variant evidence') }}</b>
      <button type="button" class="btn sm" :disabled="pending" @click="refresh">{{ l('刷新','Refresh') }}</button>
      <span class="tag gray">{{ l('研究预览','Research preview') }}</span>
    </div>
    <div class="small muted">{{ l('按原始 VCF 坐标和等位基因精确检索公开记录。没有匹配不代表正常，风险或携带状态需专业确认。','Look up public records by exact VCF coordinates and alleles. No match is inconclusive. Risk or carrier findings require professional confirmation.') }}</div>
    <div class="update stack">
      <div class="row wrap">
        <label class="row">{{ l('公开数据库','Public release') }}
          <select v-model="updateAssembly" class="select" :disabled="pending">
            <option>GRCh38</option><option>GRCh37</option>
          </select>
        </label>
        <button class="btn primary" :disabled="pending || app.usage?.offline !== false" @click="update"><Download :size="16" />{{ l('一键下载 / 更新','Download / update') }}</button>
        <button class="btn" @click="router.push('/vcf')">{{ l('批量注释 VCF','Annotate VCF') }}</button>
      </div>
      <span class="small muted">{{ l('仅点击后连接 NCBI。先核对版本，更新时下载约 200 MB 并在本地建库，保留旧版。不会发送个人文件或查询内容。','Connects to NCBI only on request. Checks the release, downloads about 200 MB if needed and builds a new local index. Older versions stay available. No personal files or queries are sent.') }}</span>
      <span v-if="app.usage?.offline" class="small" role="status">{{ l('完全离线模式已阻止下载，仍可导入本地文件或查询已有版本。','Offline mode blocks downloads. Local imports and queries remain available.') }}</span>
    </div>
    <details :open="!!app.usage?.offline && !releases.length">
      <summary>{{ l('导入公开数据库版本','Import a public release') }}</summary>
      <form class="stack" @submit.prevent="build">
        <div class="small">{{ l('从 NCBI 获取 GRCh37 或 GRCh38 的 clinvar.vcf.gz 和 .md5，选取无样本列的本地文件，粘贴校验码。请勿选择个人 VCF。','Obtain clinvar.vcf.gz and .md5 for GRCh37 or GRCh38 from NCBI. Choose a local sites-only file and enter the digest. Do not use personal VCFs.') }}</div>
        <code class="small">https://ftp.ncbi.nlm.nih.gov/pub/clinvar/vcf_{{ updateAssembly }}/</code>
        <div class="row wrap">
          <button class="btn" type="button" @click="picking = true">{{ path.split(/[\\/]/).pop() || l('选择文件','Choose file') }}</button>
          <input v-model.trim="checksum" class="input flex" required pattern="([0-9a-fA-F]{32}|[0-9a-fA-F]{64})" aria-label="MD5 / SHA-256" placeholder="MD5 / SHA-256" />
          <button type="submit" class="btn primary" :disabled="pending || !path">{{ l('校验并建库','Verify and index') }}</button>
        </div>
        <small class="muted">{{ l('离线建库需要额外磁盘空间，进度和取消见任务中心。','Allow extra disk space. Track or cancel the offline import in Jobs.') }}</small>
      </form>
    </details>
    <template v-if="db">
      <div class="row wrap">
        <select v-model="selected" class="select flex" :disabled="pending" :aria-label="l('本地版本','Release')">
          <option v-for="r in releases" :key="r.sha256" :value="r.sha256">{{ r.assembly }} · {{ r.date }} · {{ r.records.toLocaleString() }} {{ l('条记录','records') }} · {{ r.sha256.slice(0,8) }}</option>
        </select>
        <button class="btn sm" :disabled="pending" @click="confirmDelete = !confirmDelete"><Trash2 :size="15" />{{ l('移除版本','Remove release') }}</button>
      </div>
      <div v-if="confirmDelete" class="notice warn row wrap">{{ l('仅删除此版本索引，保留原件。','Only this index will be removed. The source is retained.') }}
        <button class="btn sm danger" :disabled="pending" @click="remove">{{ l('确认移除','Confirm removal') }}</button>
      </div>
      <code class="small muted">SHA-256 · {{ db.sha256 }}</code>
      <form class="fields" autocomplete="off" @submit.prevent="lookup">
        <label>{{ l('坐标版本','Assembly') }}<select v-model="assembly" required class="select"><option value="" disabled>{{ l('请选择','Select') }}</option><option>GRCh37</option><option>GRCh38</option></select></label>
        <label>{{ l('染色体','Chromosome') }}<input v-model="chrom" required class="input" maxlength="128" placeholder="chr1" /></label>
        <label>{{ l('位置（从 1 起）','Position (1-based)') }}<input v-model.number="pos" required type="number" min="1" max="4294967295" class="input" /></label>
        <label>REF<input v-model="reference" class="input" required maxlength="10000" pattern="[ACGTNacgtn]+" /></label>
        <label>ALT<input v-model="alternate" class="input" required maxlength="10000" pattern="[ACGTNacgtn]+" /></label>
        <button class="btn primary" :disabled="pending || assembly !== db.assembly"><Search :size="16" />{{ l('本地查询','Look up') }}</button>
      </form>
      <div v-if="assembly && assembly !== db.assembly" class="notice warn small">{{ l('版本不一致，请选择对应版本的数据库。','Assembly mismatch. Choose a matching database.') }}</div>
      <div aria-live="polite" class="stack">
        <div v-if="results?.length === 0" class="notice small">{{ l('未找到完全一致的记录，结果未知。请核对版本、位置和碱基表示。','No exact match. Unknown result. Check the assembly, position and allele representation.') }}</div>
        <article v-for="(r, i) in results" :key="i" class="notice stack">
          <strong>NCBI ClinVar · Variation ID {{ r.variation_id }} · {{ db.date }}</strong>
          <div v-if="r.conflict" class="tag warn">{{ l('存在冲突','Conflicting evidence') }} · {{ show(r.conflicts) }}</div>
          <div>{{ l('生殖系分类','Germline classification') }} · {{ show(r.classification) }}</div>
          <div>{{ l('评审状态','Review status') }} · {{ show(r.review) }}</div>
          <div class="small muted">{{ l('记录关联条目','Conditions in record') }} · {{ show(r.condition) }}</div>
        </article>
      </div>
    </template>
    <PathPicker v-if="picking" mode="files" :multiple="false" :filter-ext="['vcf','gz','bgz']" @pick="p => { path = p[0] ?? ''; checksum = '' }" @close="picking = false" />
  </section>
</template>
<style scoped>
.library { padding: 20px; margin-top: 16px; overflow-wrap: anywhere; }
.flex { flex: 1 1 220px; min-width: 0; max-width: 100% }
.fields { display:grid; grid-template-columns:repeat(auto-fit,minmax(min(100%,130px),1fr)); gap:12px; align-items:end }
label { display:grid; gap:6px; min-width:0; font-size:13px }
.input,.select { width:100%; min-width:0 }
.update { padding:14px; border:1px solid var(--border); border-radius:12px }
.update label { display:flex; align-items:center; gap:12px; white-space:nowrap }
.update .select { width:auto }
summary { cursor:pointer; font-weight:600 }
details form { margin-top:12px }
</style>
