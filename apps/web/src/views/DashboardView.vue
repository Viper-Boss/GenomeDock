<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { computed, onMounted, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRouter } from 'vue-router'
import {
  ArrowLeftRight, ChartColumn, ChevronRight, Database, Download, FileCode2, FileSearch, Folder, HardDrive, ListChecks, ListTree, PieChart, ShieldCheck,
} from 'lucide-vue-next'
import NextStep from '../components/NextStep.vue'
import UsageCard from '../components/UsageCard.vue'
import JobStateTag from '../components/JobState.vue'
import JobProgress from '../components/JobProgress.vue'
import FormatTag from '../components/FormatTag.vue'
import { api } from '../api/client'
import type { Dashboard } from '../api/types'
import { useApp } from '../stores/app'
import { useLive } from '../stores/live'
import { bytes, dateTime, elapsed, middle, speed } from '../utils/format'

const { t, locale } = useI18n()
const router = useRouter()
const app = useApp()
const live = useLive()
const d = ref<Dashboard | null>(null)
const loading = ref(true)

async function load() {
  try {
    d.value = await api.get<Dashboard>('/api/v1/dashboard')
  } catch (e) {
    app.fail(e)
  } finally {
    loading.value = false
  }
}
onMounted(load)
watch(() => [live.filesTick, live.refsTick, live.jobTick], () => load())

const jobs = computed(() => (d.value?.recent_jobs ?? []).map((j) => live.jobs[j.id] ?? j))
const stats = computed(() => [
  { icon: Folder, cls: 'blue', label: t('dash.files'), value: d.value?.file_count ?? 0, sub: t('dash.filesSub'), to: '/files' },
  { icon: Database, cls: 'blue', label: t('dash.refs'), value: d.value?.verified_references ?? 0, sub: t('dash.refsSub'), to: '/references' },
  { icon: ShieldCheck, cls: 'green', label: t('dash.jobs'), value: d.value?.completed_jobs ?? 0, sub: t('dash.jobsSub'), to: '/jobs' },
  { icon: PieChart, cls: 'blue', label: t('dash.storage'), value: bytes(d.value?.managed_bytes ?? 0), sub: t('dash.storageSub'), to: '/settings?tab=storage' },
])
const tools = computed(() => [
  { icon: ArrowLeftRight, label: t('kinds.cram_to_bam'), to: '/convert?kind=cram_to_bam' },
  { icon: ArrowLeftRight, label: t('kinds.bam_to_cram'), to: '/convert?kind=bam_to_cram' },
  { icon: FileCode2, label: t('kinds.to_fastq'), to: '/convert?kind=to_fastq' },
  { icon: ListTree, label: t('kinds.index'), to: '/tools?kind=index' },
  { icon: FileSearch, label: t('tools.header'), to: '/files' },
  { icon: Database, label: t('nav.references'), to: '/references' },
  { icon: ChartColumn, label: locale.value==='en'?'Whole-genome QC':'全基因组质控', to: '/explorer' },
  { icon: ShieldCheck, label: t('kinds.quickcheck'), to: '/tools?kind=quickcheck' },
])
const refStatus = (s: string) => ({ verified: 'ok', validating: '', pending: 'warn', failed: 'err' })[s] ?? 'gray'
</script>

<template>
  <div class="page">
    <div class="page-head row wrap">
      <div><h1>{{ locale === 'en' ? 'My genome' : '我的基因组' }}</h1>
      <p>{{ locale === 'en' ? 'Local workspace' : '本地工作台' }} · {{ t('dash.jobs') }} {{ d?.completed_jobs ?? '—' }}</p></div>
      <span class="spacer"/>
      <router-link class="btn" to="/tools">{{ t('nav.tools') }}</router-link>
      <router-link class="btn primary" to="/files?import=1"><Folder :size="16"/>{{ t('banner.import') }}</router-link>
    </div>
    <div class="cols">
      <NextStep v-if="d" :files="d.recent_files"/>
      <UsageCard />
    </div>
    <div class="stats">
      <button v-for="s in stats" :key="s.label" class="card stat" @click="router.push(s.to)">
        <span class="si" :class="s.cls"><component :is="s.icon" :size="24" /></span>
        <span class="sb">
          <span class="muted small">{{ s.label }}</span>
          <b class="num">{{ loading ? '…' : s.value }}</b>
          <span class="faint small">{{ s.sub }}</span>
        </span>
        <ChevronRight :size="18" class="faint" />
      </button>
    </div>

    <div class="cols">
      <div class="stack main-col">
        <section class="card">
          <div class="card-title"><Folder :size="18" class="icon" />{{ t('dash.recentFiles') }}<span class="spacer" /><router-link class="small" to="/files">{{ t('nav.files') }} →</router-link></div>
          <div v-if="loading" class="skeleton" style="height: 120px" />
          <div v-else-if="!d?.recent_files.length" class="empty">
            <Folder :size="36" class="icon" />
            <div>{{ t('dash.noFiles') }}</div>
            <button class="btn primary" @click="router.push('/files?import=1')">{{ t('files.import') }}</button>
          </div>
          <div v-else class="table-wrap">
            <table class="table">
              <thead><tr><th>{{ t('common.name') }}</th><th>{{ t('files.format') }}</th><th>{{ t('common.size') }}</th><th>{{ t('files.reference') }}</th><th>{{ t('files.depth') }}</th><th>{{ t('files.quickcheck') }}</th></tr></thead>
              <tbody>
                <tr v-for="f in d.recent_files" :key="f.id" class="clickable" @click="router.push(`/files?open=${f.id}`)">
                  <td :title="f.path_redacted">{{ middle(f.display_name, 38) }}</td>
                  <td><FormatTag :format="f.format" /></td>
                  <td class="num">{{ bytes(f.byte_size) }}</td>
                  <td>
                    <span v-if="f.reference_id" class="tag">{{ locale==='en' ? 'Linked' : '已关联' }}</span>
                    <span v-else-if="f.build_guess && f.build_guess.build !== 'unknown'" class="tag warn">{{ f.build_guess.build }}?</span>
                    <span v-else-if="['cram', 'bam', 'sam'].includes(f.format)" class="tag gray">{{ t('common.unknown') }}</span>
                    <span v-else class="faint">—</span>
                  </td>
                  <td class="small">
                    <span v-if="f.computed_depth !== null" class="num">{{ f.computed_depth.toFixed(1) }}× <span class="faint">{{ t('files.computed') }}</span></span>
                    <span v-else-if="f.declared_depth !== null" class="num">{{ f.declared_depth }}× <span class="faint">{{ t('files.declared') }}</span></span>
                    <span v-else class="faint">{{ t('common.notComputed') }}</span>
                  </td>
                  <td><span class="tag" :class="{ ok: f.quickcheck_status === 'passed', err: f.quickcheck_status === 'failed', gray: f.quickcheck_status === 'not_run' }">{{ t(f.quickcheck_status === 'passed' ? 'common.yes' : f.quickcheck_status === 'failed' ? 'files.qcFailed' : 'files.qcNotRun') }}</span></td>
                </tr>
              </tbody>
            </table>
          </div>
        </section>

        <section class="card">
          <div class="card-title"><ArrowLeftRight :size="18" class="icon" />{{ t('dash.quickTools') }}</div>
          <div class="tools">
            <button v-for="x in tools" :key="x.label" class="tool" @click="router.push(x.to)">
              <component :is="x.icon" :size="22" /><span>{{ x.label }}</span>
            </button>
          </div>
        </section>

        <section class="card">
          <div class="card-title"><ListChecks :size="18" class="icon" />{{ t('dash.recentJobs') }}<span class="spacer" /><router-link class="small" to="/jobs">{{ t('nav.jobs') }} →</router-link></div>
          <div v-if="!jobs.length" class="empty small">{{ t('dash.noJobs') }}</div>
          <div v-else class="table-wrap">
            <table class="table">
              <thead><tr><th>{{ t('common.name') }}</th><th>{{ t('jobs.stage') }}</th><th>{{ t('jobs.progress') }}</th><th>{{ t('common.status') }}</th><th>{{ t('jobs.elapsed') }}</th></tr></thead>
              <tbody>
                <tr v-for="j in jobs" :key="j.id" class="clickable" @click="router.push(`/jobs?id=${j.id}`)">
                  <td class="ellipsis" style="max-width: 280px">{{ j.title }}</td>
                  <td class="small muted">{{ j.stage ?? '—' }}</td>
                  <td><JobProgress :job="j" /></td>
                  <td><JobStateTag :state="j.state" /></td>
                  <td class="num small">{{ elapsed(j.started_at, j.finished_at) }}</td>
                </tr>
              </tbody>
            </table>
          </div>
        </section>
      </div>

      <div class="stack side-col">
        <section v-if="!loading && !d?.file_count" class="card">
          <div class="card-title">{{ t('dash.guideTitle') }}</div>
          <ol class="guide">
            <li>{{ t('dash.guide1') }}</li>
            <li>{{ t('dash.guide2') }}</li>
            <li>{{ t('dash.guide3') }}</li>
          </ol>
        </section>
        <section class="card">
          <div class="card-title"><Download :size="18" class="icon" />{{ t('dash.dlStatus') }}</div>
          <dl class="kv">
            <dt>{{ t('dl.totalDown') }}</dt><dd class="num">{{ speed(live.downloads?.download_bps ?? d?.download_bps ?? 0) }}</dd>
            <dt>{{ t('dl.active') }}</dt><dd class="num">{{ live.downloads?.active ?? d?.active_downloads ?? 0 }}</dd>
            <dt>{{ t('dash.uploadToday') }}</dt><dd class="num">{{ bytes(live.downloads?.quota.used_bytes ?? d?.upload_today ?? 0) }}</dd>
          </dl>
        </section>
        <section class="card">
          <div class="card-title"><Database :size="18" class="icon" />{{ t('dash.refHealth') }}</div>
          <div v-if="!d?.references.length" class="small muted">{{ t('refs.empty') }} · <router-link to="/references">{{ t('refs.download') }}</router-link></div>
          <div v-for="r in d?.references ?? []" :key="r.id" class="refrow">
            <span class="ellipsis">{{ r.name }}</span><span class="spacer" />
            <span class="tag" :class="refStatus(r.validation_status)">{{ t('refs.' + r.validation_status) }}</span>
          </div>
        </section>
        <section class="card">
          <div class="card-title"><HardDrive :size="18" class="icon" />{{ t('dash.volume') }}</div>
          <dl class="kv">
            <dt>{{ t('dash.volume') }}</dt><dd class="num">{{ bytes(d?.volume_available ?? null) }} / {{ bytes(d?.volume_total ?? null) }}</dd>
            <dt>{{ t('dash.storage') }}</dt><dd class="num">{{ bytes(d?.managed_bytes ?? 0) }}</dd>
            <dt>{{ t('dash.files') }}</dt><dd class="num">{{ bytes(d?.registered_bytes ?? 0) }}</dd>
          </dl>
          <div class="small faint" style="margin-top: 8px">{{ dateTime(new Date().toISOString(), locale) }}</div>
        </section>
      </div>
    </div>
  </div>
</template>

<style scoped>
.cols > * { min-width:0 }
.stats { display: grid; grid-template-columns: repeat(4, 1fr); gap: 16px; }
.stat { display: flex; align-items: center; gap: 14px; text-align: left; cursor: pointer; font: inherit; color: var(--text); }
.stat:hover { border-color: var(--primary); }
.si { width: 52px; height: 52px; border-radius: 14px; display: flex; align-items: center; justify-content: center; flex: none; }
.si.blue { background: var(--primary-soft); color: var(--primary); }
.si.green { background: var(--success-soft); color: var(--success); }
.sb { display: flex; flex-direction: column; flex: 1; min-width: 0; }
.sb b { font-size: 26px; line-height: 1.2; }
.cols { display: grid; grid-template-columns: minmax(0, 1fr) 320px; gap: 16px; }
.tools { display: grid; grid-template-columns: repeat(4, 1fr); gap: 10px; }
.tool { display: flex; flex-direction: column; align-items: center; gap: 8px; padding: 14px 8px; border-radius: 12px; border: 1px solid var(--border); background: var(--card-2); color: var(--primary); cursor: pointer; font: inherit; }
.tool span { color: var(--text); font-size: 13px; text-align: center; }
.tool:hover { border-color: var(--primary); background: var(--primary-soft); }
.guide { margin: 0; padding-left: 20px; display: flex; flex-direction: column; gap: 8px; color: var(--text-2); }
.refrow { display: flex; align-items: center; gap: 8px; padding: 6px 0; border-bottom: 1px solid var(--border); }
@media (max-width: 1280px) { .cols { grid-template-columns: minmax(0, 1fr); } }
@media (max-width: 1100px) { .stats { grid-template-columns: repeat(2, 1fr); } }
@media (max-width: 560px) { .stats, .tools { grid-template-columns: 1fr 1fr; } .stat { flex-direction: column; align-items: flex-start; } }
</style>
