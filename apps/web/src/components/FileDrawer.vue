<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<!-- File details: Basics / Sequencing / Technical / Integrity / Job history. -->
<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRouter } from 'vue-router'
import { Copy, FolderOpen, Link2, Link2Off, RefreshCw, Trash2, X } from 'lucide-vue-next'
import FormatTag from './FormatTag.vue'
import FileJobHistory from './FileJobHistory.vue'
import { validFileId } from './library/fileCompare'
import CopyText from './CopyText.vue'
import RemoveRegistration from './RemoveRegistration.vue'
import VersionEvidencePanel from '../components/VersionEvidencePanel.vue'
import { api, requestId } from '../api/client'
import type { FileDetail, ReferenceRecord } from '../api/types'
import { useApp } from '../stores/app'
import { useLive } from '../stores/live'
import { bytes, dateTime, num } from '../utils/format'
import { isTauri, revealPath } from '../utils/desktop'

const props = defineProps<{ id: string }>()
const emit = defineEmits<{ close: []; removed: [] }>()
const { t, locale } = useI18n()
const router = useRouter()
const app = useApp()
const live = useLive()
const tab = ref<'basic' | 'seq' | 'tech' | 'verify' | 'history'>('basic')
const d = ref<FileDetail | null>(null)
const refs = ref<ReferenceRecord[]>([])
const action = ref<symbol>()
const busy = computed(() => action.value !== undefined)
const removing = ref(false)
const drawer = ref<HTMLElement>()
const header = ref<HTMLElement>()
const loading = ref(false)
const failed = ref(false)
const checkLocked = computed(() => busy.value || loading.value || !d.value?.file.exists)
const locked = computed(() => checkLocked.value || d.value?.checksum_conflict === true)
let owner: AbortController | undefined
let timer: number | undefined
function stop() {
  owner?.abort()
  owner = undefined
  window.clearTimeout(timer)
}

async function load() {
  stop()
  const current = new AbortController()
  owner = current
  const id = props.id
  loading.value = true
  failed.value = false
  function fail() {
    if (owner !== current || id !== props.id) return
    stop()
    action.value = undefined
    d.value = null
    refs.value = []
    failed.value = true
    loading.value = false
  }
  timer = window.setTimeout(fail, 20_000)
  try {
    if (!validFileId(id)) return fail()
    const [det, r] = await Promise.all([
      api.get<FileDetail>(`/api/v1/files/${id}`, current.signal),
      api.get<ReferenceRecord[]>('/api/v1/references', current.signal),
    ])
    if (owner !== current || id !== props.id) return
    if (det.file.id !== id || typeof det.file.exists !== 'boolean' || !Array.isArray(r) ||
      (det.checksum_conflict !== undefined && typeof det.checksum_conflict !== 'boolean')) return fail()
    d.value = det
    refs.value = r
    window.clearTimeout(timer)
    loading.value = false
  } catch {
    fail()
  }
}
function focusHeader() {
  if (!drawer.value || !header.value) return
  drawer.value.scrollTop = 0
  header.value.focus({ preventScroll: true })
  header.value.scrollIntoView?.({ block: 'nearest' })
}
onBeforeUnmount(() => {
  action.value = undefined
  stop()
})
watch(() => props.id, () => {
  action.value = undefined
  tab.value = 'basic'
  removing.value = false
  d.value = null
  refs.value = []
  void load()
  nextTick(focusHeader)
}, { immediate: true })
watch([() => live.filesTick, () => live.refsTick], () => { void load() })

const f = computed(() => d.value?.file)
const h = computed(() => f.value?.header ?? null)
const isAln = computed(() => ['cram', 'bam', 'sam'].includes(f.value?.format ?? ''))
const boundRef = computed(() => refs.value.find((r) => r.id === f.value?.reference_id))
const samples = computed(() => [...new Set((h.value?.read_groups ?? []).map((r) => r.sample).filter(Boolean))])
const platforms = computed(() => [...new Set((h.value?.read_groups ?? []).map((r) => r.platform).filter(Boolean))])
const flagstat = computed(() => f.value?.stats_json?.flagstat)
const stats = computed(() => f.value?.stats_json?.stats)
const coverage = computed(() => f.value?.stats_json?.coverage)

// A submitted operation may finish after closing or switching registrations.
// Even going A → B → A must not let the first callback update the new drawer.
async function run(request: () => Promise<unknown>, done: () => void | Promise<void>, checksum = false) {
  if (checksum ? checkLocked.value : locked.value) return
  const current = Symbol()
  action.value = current
  try {
    await request()
    if (action.value === current) await done()
  } catch (e) {
    if (action.value === current) app.fail(e)
  } finally {
    if (action.value === current) action.value = undefined
  }
}
function job(kind: string) {
  return run(
    () => api.post('/api/v1/jobs', { kind, file_id: props.id, client_request_id: requestId() }),
    () => app.toast(`${t('kinds.' + kind)} — ${t('convert.started')}`, 'ok'),
    kind === 'sha256',
  )
}
function autoMatch() {
  return run(() => api.post(`/api/v1/files/${props.id}/match`), load)
}
function bind(referenceId: string | null) {
  return run(() => api.put(`/api/v1/files/${props.id}/reference`, { reference_id: referenceId }), load)
}
function removed() {
  const search = drawer.value?.closest('.page')?.querySelector<HTMLInputElement>('.toolbar input[type="search"]')
  removing.value = false
  app.toast(locale.value === 'en' ? 'Registration removed. Original files kept.' : '已移除登记，原文件已保留。', 'ok')
  emit('removed')
  nextTick(() => { if (search?.isConnected) search.focus({ preventScroll: true }) })
}
function downloadCandidate(resourceId: string) {
  return run(
    () => api.post('/api/v1/references/download', { resource_id: resourceId, client_request_id: requestId() }),
    () => {
      app.toast(t('refs.downloadStarted'), 'ok')
      void router.push('/downloads')
    },
  )
}
async function copyRedacted() {
  if (!f.value) return
  try {
    await navigator.clipboard.writeText(f.value.path_redacted)
    app.toast(t('common.copied'), 'ok')
  } catch (e) {
    app.fail(e)
  }
}
const statusCls = (s: string) => ({ exact: 'ok', partial: 'warn', mismatch: 'err' })[s] ?? 'gray'
</script>

<template>
  <aside ref="drawer" class="drawer card" :aria-label="locale === 'en' ? 'File details' : '文件详情'">
      <div ref="header" class="dh" tabindex="-1">
        <div v-if="f" class="stack" style="gap: 6px; min-width: 0">
          <div class="row wrap">
            <FormatTag :format="f.format" />
            <span v-if="f.format_version" class="tag gray">v{{ f.format_version }}</span>
            <span v-if="!f.exists" class="tag err">{{ t('files.missing') }}</span>
            <span v-if="f.extension_mismatch" class="tag warn">{{ t('files.extMismatch') }}</span>
          </div>
          <b class="fname" :title="f.path">{{ f.display_name }}</b>
        </div>
        <b v-else>{{ locale === 'en' ? 'File details' : '文件详情' }}</b>
        <button type="button" data-test="file-drawer-close" class="btn ghost sm icon-only" :aria-label="t('common.close')" @click="emit('close')"><X :size="16" /></button>
      </div>
    <div v-if="failed" class="stack pad" data-test="file-drawer-error">
      <p role="alert">{{ locale === 'en' ? 'File details unavailable. The registration may have been removed.' : '无法读取文件详情，登记可能已被移除。' }}</p>
      <button type="button" class="btn sm" data-test="file-drawer-retry" @click="focusHeader(); load()">{{ t('common.retry') }}</button>
    </div>
    <div v-else-if="!f" class="skeleton" role="status" :aria-label="t('common.loading')" style="height: 200px; margin: 12px" />
    <template v-else>
      <div class="tabs">
        <button v-for="k in ['basic', 'seq', 'tech', 'verify'] as const" :key="k" type="button" :aria-pressed="tab === k" :class="{ active: tab === k }" @click="tab = k">{{ t('files.detail.' + k) }}</button>
        <button type="button" data-test="file-history-tab" :aria-pressed="tab === 'history'" :class="{ active: tab === 'history' }" @click="tab = 'history'">{{ locale === 'en' ? 'History' : '任务履历' }}</button>
      </div>
      <div v-if="!f.exists" class="notice warn small unavailable">
        {{ locale === 'en' ? 'Showing saved details only. Check the location, permissions and original file before starting a task.' : '当前只展示登记时的信息。请核对原件、位置和访问权限后再开始任务。' }}
        <button type="button" class="btn sm" :disabled="loading" @click="load()">{{ t('common.refresh') }}</button>
      </div>
      <p v-else-if="d?.checksum_conflict" class="notice warn small unavailable" data-test="file-drawer-conflict">
        {{ locale === 'en'
          ? 'A previous check found a conflict. Verify the original first, then run SHA-256 again in Integrity.'
          : '上次校验发现冲突。请先核对原件，再到「文件校验」重新计算 SHA-256。' }}
      </p>

      <div v-if="tab === 'basic'" class="stack pad">
        <dl class="kv">
          <dt>{{ t('common.path') }}</dt><dd :title="f.path">{{ f.path_redacted }}</dd>
          <dt>{{ t('common.size') }}</dt><dd class="num">{{ bytes(f.byte_size) }} <span class="faint">({{ num(f.byte_size) }} B)</span></dd>
          <dt>{{ t('files.volume') }}</dt><dd class="num">{{ bytes(d?.volume_available ?? null) }} / {{ bytes(d?.volume_total ?? null) }}</dd>
          <dt>mtime</dt><dd>{{ dateTime(f.mtime, locale) }}</dd>
          <template v-if="isAln">
            <dt>{{ t('files.sortOrder') }}</dt><dd>{{ f.sort_order ?? t('common.notProvided') }}</dd>
            <dt>{{ t('files.contigs') }}</dt><dd class="num">{{ h?.sequences.length ?? 0 }}</dd>
            <dt>{{ t('files.readGroups') }}</dt><dd>{{ h?.read_groups.length ?? 0 }} <span v-if="samples.length" class="faint">· SM: {{ samples.join(', ') }}</span></dd>
            <dt>{{ t('files.platform') }}</dt><dd>{{ platforms.join(', ') || t('common.notProvided') }}</dd>
          </template>
          <dt>{{ t('files.index') }}</dt><dd>{{ f.index_path ? f.index_path.split(/[\\/]/).pop() : t('common.none') }}</dd>
        </dl>

        <div v-if="isAln" class="subcard">
          <div class="row"><b>{{ t('files.refStatus') }}</b><span class="spacer" /><button class="btn sm" :disabled="locked" @click="autoMatch"><RefreshCw :size="14" />{{ t('files.matchNow') }}</button></div>
          <div v-if="boundRef" class="row"><span class="tag ok"><Link2 :size="13" />{{ boundRef.name }}</span><span class="spacer" /><button class="btn ghost sm" :disabled="locked" @click="bind(null)"><Link2Off :size="14" />{{ t('files.unbind') }}</button></div>
          <div v-else class="notice warn small">{{ t('refs.subtitle') }}</div>
          <div v-if="f.build_guess && f.build_guess.build !== 'unknown'" class="small muted">
            {{ t('refs.buildHint', { build: `${f.build_guess.build} · ${f.build_guess.naming ?? ''} ${f.build_guess.components.join('+')}` }) }}
          </div>
          <VersionEvidencePanel :items="d?.versions ?? []" />
          <div v-for="m in d?.matches ?? []" :key="m.reference_id" class="mrow">
            <span class="ellipsis">{{ m.reference_name }}</span>
            <span class="tag" :class="statusCls(m.report.status)">{{ t('refs.' + (m.report.status === 'unknown' ? 'unknownMatch' : m.report.status)) }}</span>
            <span class="small faint num">{{ m.report.conflicts }} {{ t('refs.conflicts') }} · {{ m.report.missing }} {{ t('refs.missing') }}</span>
            <span class="spacer" />
            <button v-if="m.report.status === 'exact' && m.reference_id !== f.reference_id" class="btn sm" :disabled="locked" @click="bind(m.reference_id)"><Link2 :size="14" />{{ t('files.bind') }}</button>
          </div>
          <template v-if="!boundRef && d?.candidates.length">
            <div class="small muted">{{ t('files.candidates') }}</div>
            <div v-for="c in d.candidates" :key="c.id" class="mrow">
              <span class="ellipsis">{{ c.name }}</span><span class="tag gray">{{ c.provider }}</span><span class="spacer" />
              <button class="btn sm" :disabled="locked" @click="downloadCandidate(c.id)">{{ t('refs.download') }}</button>
            </div>
          </template>
        </div>

        <div class="row wrap">
          <button v-if="['fastq','fastq_gz'].includes(f.format)" class="btn primary sm" :disabled="locked" @click="router.push({ path:'/convert', query:{ kind:'reads_pack', file:f.id } })">{{ t('kinds.reads_pack') }}</button>
          <button v-else class="btn sm" :disabled="locked" @click="router.push(`/convert?file=${f.id}`)">{{ t('files.openConvert') }}</button>
          <button v-if="isTauri()" class="btn sm" :disabled="locked" @click="revealPath(f.path)"><FolderOpen :size="14" />{{ t('files.reveal') }}</button>
          <button class="btn sm" @click="copyRedacted"><Copy :size="14" />{{ t('files.copyPath') }}</button>
          <span class="spacer" />
          <button class="btn sm danger" :disabled="busy" aria-haspopup="dialog" @click="removing = true"><Trash2 :size="14" />{{ locale === 'en' ? 'Remove registration' : '移除登记' }}</button>
        </div>
      </div>

      <div v-else-if="tab === 'seq'" class="stack pad">
        <div class="notice small">{{ t('files.statsNote') }}</div>
        <dl class="kv">
          <dt>{{ t('files.depth') }} ({{ t('files.computed') }})</dt>
          <dd>
            <template v-if="f.computed_depth !== null"><b class="num">{{ f.computed_depth.toFixed(2) }}×</b> <span class="faint small">samtools coverage · {{ coverage?.data?.scope }} · {{ dateTime(coverage?.computed_at, locale) }}</span></template>
            <span v-else class="muted">{{ t('files.depthNotComputed') }}</span>
          </dd>
          <dt>{{ t('files.depth') }} ({{ t('files.declared') }})</dt>
          <dd><template v-if="f.declared_depth !== null">{{ f.declared_depth }}× <span class="faint small">{{ t('files.depthNameNote') }}</span></template><span v-else class="muted">{{ t('common.notProvided') }}</span></dd>
        </dl>
        <template v-if="flagstat">
          <b>Flagstat <span class="faint small">{{ dateTime(flagstat.computed_at, locale) }}</span></b>
          <dl class="kv">
            <template v-for="(v, k) in flagstat.data['QC-passed reads']" :key="k"><dt>{{ k }}</dt><dd class="num">{{ typeof v === 'number' ? num(v) : v }}</dd></template>
          </dl>
        </template>
        <template v-if="stats">
          <b>samtools stats <span class="faint small">{{ dateTime(stats.computed_at, locale) }}</span></b>
          <span v-if="stats.filter" class="faint small">{{ locale === 'en' ? 'Without duplicate, QC-failed and secondary alignments. See Flagstat for all reads.' : '不含重复、质控失败和次要比对，全部读段见 Flagstat。' }}</span>
          <dl class="kv">
            <template v-for="(v, k) in stats.data" :key="k"><dt>{{ k }}</dt><dd class="num">{{ num(v as number) }}</dd></template>
          </dl>
        </template>
        <div v-if="isAln" class="row wrap">
          <button v-if="f.format!=='sam'" class="btn primary sm" :disabled="locked" @click="router.push('/explorer?file='+f.id)">{{locale==='en'?'Whole-genome QC & browser':'综合质控与浏览'}}</button>
          <button class="btn sm" :disabled="locked" @click="job('flagstat')">{{ t('files.runFlagstat') }}</button>
          <button class="btn sm" :disabled="locked" @click="job('stats')">{{ t('files.runStats') }}</button>
          <button class="btn sm" :disabled="locked || f.sort_order !== 'coordinate'" @click="job('coverage')">{{ t('files.runCoverage') }}</button>
        </div>
      </div>

      <div v-else-if="tab === 'tech'" class="stack pad">
        <template v-if="h">
          <dl class="kv">
            <dt>@HD VN</dt><dd>{{ h.version ?? '—' }}</dd>
            <dt>@HD SO</dt><dd>{{ h.sort_order ?? '—' }}</dd>
          </dl>
          <b>{{ t('files.sq') }} ({{ h.sequences.length }})</b>
          <div class="table-wrap sq">
            <table class="table">
              <thead><tr><th>SN</th><th>LN</th><th>M5</th><th>UR</th></tr></thead>
              <tbody>
                <tr v-for="s in h.sequences.slice(0, 400)" :key="s.name"><td>{{ s.name }}</td><td class="num">{{ num(s.length) }}</td><td class="mono small">{{ s.md5 ?? '—' }}</td><td class="small faint ellipsis" style="max-width: 160px">{{ s.uri ?? '' }}</td></tr>
              </tbody>
            </table>
          </div>
          <b>{{ t('files.programs') }}</b>
          <div v-for="p in h.programs" :key="p.id" class="small"><code>{{ p.id }}</code> {{ p.name }} {{ p.version }}</div>
        </template>
        <div v-else class="muted">{{ t('files.noHeader') }}</div>
      </div>

      <FileJobHistory v-else-if="tab === 'history'" :key="f.id" :id="f.id" />
      <div v-else class="stack pad">
        <dl class="kv">
          <dt>{{ t('files.quickcheck') }}</dt>
          <dd>
            <span v-if="loading" class="muted">{{ t('common.loading') }}</span>
            <span v-else-if="!f.exists || d?.checksum_conflict" class="tag gray">
              {{ locale === 'en' ? 'Current status unknown' : '当前状态未知' }}
            </span>
            <span v-else-if="f.quickcheck_status === 'passed'" class="tag ok">{{ t('files.qcPassed') }}</span>
            <span v-else-if="f.quickcheck_status === 'failed'" class="tag err">{{ t('files.qcFailed') }}</span>
            <span v-else class="tag gray">{{ t('files.qcNotRun') }}</span>
          </dd>
          <dt>{{ t('files.sha') }}</dt>
          <dd>
            <span v-if="loading" class="muted">{{ t('common.loading') }}</span>
            <span v-else-if="f.sha256 && (!f.exists || d?.checksum_conflict || !/^[a-f\d]{64}$/i.test(f.sha256))" class="muted" data-test="file-drawer-old-digest">
              {{ locale === 'en' ? 'Historical checksum only. Check the original again before comparing.' : '仅有历史摘要，不能据此判断当前内容。请重新核对原件。' }}
            </span>
            <CopyText v-else-if="f.sha256" :text="f.sha256" mono />
            <span v-else class="muted">{{ t('common.notComputed') }}</span>
          </dd>
          <dt>{{ t('files.indexFile') }}</dt><dd>{{ f.index_path ? f.index_path.split(/[\\/]/).pop() : t('common.none') }}</dd>
        </dl>
        <div class="row wrap">
          <button v-if="isAln" class="btn sm" :disabled="locked" @click="job('quickcheck')">{{ t('files.runQuickcheck') }}</button>
          <button data-test="file-drawer-sha" class="btn sm" :disabled="checkLocked" @click="job('sha256')">{{ t('files.runSha') }}</button>
          <button v-if="!f.index_path && !['fastq','fastq_gz'].includes(f.format)" class="btn sm" :disabled="locked" @click="job(f.format.startsWith('fasta') ? 'faidx' : 'index')">{{ t('files.createIndex') }}</button>
        </div>
      </div>
    </template>
    <!-- An SSE refresh can race with our own successful DELETE. Keep the
         pending confirmation alive long enough to receive its response. -->
    <RemoveRegistration v-if="removing" :key="id" kind="file" :id="id" @close="removing = false" @removed="removed" />
  </aside>
</template>

<style scoped>
.drawer { padding: 0; display: flex; flex-direction: column; max-height: calc(100vh - 100px); overflow: auto; position: sticky; top: 76px; }
.dh { display: flex; gap: 8px; padding: 14px 14px 8px; justify-content: space-between; scroll-margin-top: 84px; outline-offset: -3px; }
.dh .btn { flex-shrink: 0; }
.unavailable { margin: 12px 12px 0; flex-wrap: wrap; }
.tabs { flex-wrap: wrap; flex-shrink: 0; gap: 2px; }
.tabs button { flex: 1 0 auto; padding: 9px 6px; font-size: 13px; outline-offset: -3px; }
.drawer .btn:not(.icon-only) { height: auto; min-height: 30px; white-space: normal; }
.drawer .tag { white-space: normal; overflow-wrap: anywhere; }
.drawer :is(.dh,.tabs,.pad,.unavailable) { flex-shrink: 0; }
.drawer .stack { min-width: 0; }
.fname { font-size: 15px; overflow-wrap: anywhere; }
.pad { padding: 14px; }
.subcard { border: 1px solid var(--border); border-radius: 10px; padding: 10px; display: flex; flex-direction: column; gap: 8px; background: var(--card-2); }
.mrow { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; }
.sq { max-height: 320px; overflow: auto; }
.sq td, .sq th { padding: 5px 8px; font-size: 12px; }
</style>
