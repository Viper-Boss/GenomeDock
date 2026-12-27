<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { computed, onMounted, onBeforeUnmount, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRouter } from 'vue-router'
import {
  ArrowLeftRight,
  ChartColumn,
  Database,
  Download,
  FileCode2,
  FileSearch,
  Folder,
  HardDrive,
  ListChecks,
  ListTree,
  PieChart,
  ClipboardCheck,
  ShieldCheck,
} from 'lucide-vue-next'
import WorkspaceHelix from '../components/WorkspaceHelix.vue'
import {
  FolderPlus,
  Orbit,
  ArrowUpRight,
  Dna,
  Users,
  BookUser,
  ArrowRight,
  Activity,
  Shield,
  WifiOff,
  ListOrdered,
  LayoutGrid,
  Files,
} from 'lucide-vue-next'
import NextStep from '../components/NextStep.vue'
import UsageCard from '../components/UsageCard.vue'
import JobStateTag from '../components/JobState.vue'
import JobProgress from '../components/JobProgress.vue'
import FormatTag from '../components/FormatTag.vue'
import { api } from '../api/client'
import type { Dashboard } from '../api/types'
import { useApp } from '../stores/app'
import { latestJob, useLive } from '../stores/live'
import { bytes, elapsed, middle, speed } from '../utils/format'

const { t, locale } = useI18n()
const router = useRouter()
const app = useApp()
const live = useLive()
const d = ref<Dashboard | null>(null)
const loading = ref(true)
const failed = ref(false)
const l = (zh: string, en: string) => (locale.value === 'en' ? en : zh)
let requestId = 0
const entrances = computed(() => [
  {
    icon: ClipboardCheck,
    to: '/personal',
    label: t('nav.personal'),
    desc: l('文件验收、覆盖盲区与收藏复查', 'Check files, coverage and favorites'),
  },
  {
    icon: BookUser,
    to: '/profiles',
    label: t('nav.profiles'),
    desc: l('整理样本与研究笔记', 'Organize samples and notes'),
  },
  {
    icon: Users,
    to: '/kinship',
    label: t('nav.kinship'),
    desc: l('比较双人或三人数据', 'Compare two or three samples'),
  },
  {
    icon: Dna,
    to: '/traits',
    label: t('nav.traits'),
    desc: l('探索九项特征与证据', 'Explore nine traits and evidence'),
  },
  {
    icon: Orbit,
    to: '/studio',
    label: l('基因组影室', 'Genome studio'),
    desc: l('3D 染色体与 DNA 艺术画', '3D chromosomes and DNA art'),
  },
])

async function load() {
  const id = ++requestId
  try {
    const data = await api.get<Dashboard>('/api/v1/dashboard')
    if (id === requestId) {
      d.value = data
      failed.value = false
    }
  } catch (e) {
    if (id !== requestId) return
    if (!failed.value) app.fail(e)
    failed.value = true
  } finally {
    if (id === requestId) loading.value = false
  }
}
onMounted(load)
watch([() => live.filesTick, () => live.refsTick], () => load())

// Coalesce bursts of progress events. Row progress still uses live.jobs.
let timer: number | undefined
watch(
  () => live.jobTick,
  () => {
    if (timer !== undefined) return
    timer = window.setTimeout(() => {
      timer = undefined
      load()
    }, 800)
  },
)
onBeforeUnmount(() => {
  requestId++
  window.clearTimeout(timer)
})
const jobs = computed(() => (d.value?.recent_jobs ?? []).map((j) => latestJob(j, live.jobs[j.id])))
const stats = computed(() => [
  {
    icon: Folder,
    cls: 'blue',
    label: t('dash.files'),
    value: d.value?.file_count ?? 0,
    sub: t('dash.filesSub'),
    to: '/files',
  },
  {
    icon: Database,
    cls: 'purple',
    label: t('dash.refs'),
    value: d.value?.verified_references ?? 0,
    sub: t('dash.refsSub'),
    to: '/references',
  },
  {
    icon: ShieldCheck,
    cls: 'green',
    label: t('dash.jobs'),
    value: d.value?.completed_jobs ?? 0,
    sub: t('dash.jobsSub'),
    to: '/jobs',
  },
  {
    icon: PieChart,
    cls: 'gold',
    label: t('dash.storage'),
    value: bytes(d.value?.managed_bytes ?? 0),
    sub: t('dash.storageSub'),
    to: '/settings?tab=storage',
  },
])
const tools = computed(() => [
  { icon: ArrowLeftRight, label: t('kinds.cram_to_bam'), to: '/convert?kind=cram_to_bam' },
  { icon: Files, label: t('kinds.bam_to_cram'), to: '/convert?kind=bam_to_cram' },
  { icon: FileCode2, label: t('kinds.to_fastq'), to: '/convert?kind=to_fastq' },
  { icon: ListTree, label: t('kinds.index'), to: '/tools?kind=index' },
  { icon: FileSearch, label: t('tools.header'), to: '/files' },
  { icon: Database, label: t('nav.references'), to: '/references' },
  { icon: ChartColumn, label: locale.value === 'en' ? 'Whole-genome QC' : '全基因组质控', to: '/explorer' },
  { icon: ShieldCheck, label: t('kinds.quickcheck'), to: '/tools?kind=quickcheck' },
])
const refStatus = (s: string) => ({ verified: 'ok', validating: '', pending: 'warn', failed: 'err' })[s] ?? 'gray'
</script>

<template>
  <div class="page">
    <header class="hero">
      <WorkspaceHelix />
      <div class="intro">
        <router-link class="local" to="/settings?tab=privacy">
          <component :is="app.usage?.offline ? WifiOff : Shield" :size="15" />
          {{ app.usage?.offline ? l('完全离线', 'Offline mode') : t('banner.local') }}<span />{{
            l('原始文件只读', 'Read-only originals')
          }}</router-link
        >
        <h1>{{ l('我的基因组', 'My genome') }}</h1>
        <p>{{ l('在本地管理、检查和探索你的基因组数据。', 'Manage, check and explore your genome locally.') }}</p>
        <div class="row wrap">
          <router-link class="btn" to="/files?import=1"><FolderPlus :size="17" />{{ t('banner.import') }}</router-link>
          <router-link class="btn glass" to="/explorer"
            ><Activity :size="17" />{{ l('查看数据质量', 'Review quality') }}</router-link
          >
        </div>
      </div>
    </header>
    <div v-if="failed" role="alert" class="notice warn row wrap">
      {{ l('工作台更新失败，数据可能不是最新。', 'Refresh failed. Data may be outdated.')
      }}<button class="btn sm" @click="load">{{ t('common.retry') }}</button>
    </div>
    <div class="stats">
      <button v-for="s in stats" :key="s.label" class="card stat" :title="s.sub" @click="router.push(s.to)">
        <span class="si" :class="s.cls"><component :is="s.icon" :size="24" /></span>
        <span class="sb">
          <span class="muted small">{{ s.label }}</span>
          <b class="num">{{ loading ? '…' : d ? s.value : '—' }}</b>
        </span>
        <ArrowUpRight :size="16" class="faint" />
      </button>
    </div>

    <router-link v-if="d?.active_jobs" to="/jobs" class="notice row wrap activity">
      <Activity :size="18" /> {{ l('进行中的任务', 'Active jobs') }} · {{ d.active_jobs }} <span class="spacer" />{{
        l('查看进度', 'Check progress')
      }}
      <ArrowRight :size="16" />
    </router-link>
    <div class="cols" v-if="!failed || d">
      <div class="stack main-col">
        <NextStep v-if="d?.recent_files.length" :files="d.recent_files" />
        <section v-if="d && !d.file_count" class="card">
          <div class="card-title"><ListOrdered class="icon" :size="19" />{{ t('dash.guideTitle') }}</div>
          <ol class="steps">
            <li v-for="(url, i) in ['/files?import=1', '/references', '/convert']" :key="url">
              <router-link :to="url">
                <b>0{{ i + 1 }}</b>
                <span
                  ><strong>{{
                    [t('banner.import'), l('核对参考版本', 'Check reference'), l('转换与分析', 'Convert and analyze')][
                      i
                    ]
                  }}</strong>
                  <small>{{ t('dash.guide' + (i + 1)) }}</small></span
                >
                <ArrowRight :size="17" />
              </router-link>
            </li>
          </ol>
        </section>
        <section class="card">
          <div class="card-title">
            <LayoutGrid :size="18" class="icon" />{{ t('dash.quickTools') }}<span class="spacer" /><router-link
              class="small"
              to="/tools"
              >{{ t('nav.tools') }} →</router-link
            >
          </div>
          <div class="tools">
            <button v-for="x in tools" :key="x.label" class="tool" @click="router.push(x.to)">
              <component :is="x.icon" :size="20" /><span>{{ x.label }}</span>
            </button>
          </div>
        </section>
        <section v-if="loading || d?.file_count" class="card">
          <div class="card-title">
            <Folder :size="18" class="icon" />{{ t('dash.recentFiles') }}<span class="spacer" /><router-link
              class="small"
              to="/files"
              >{{ t('nav.files') }} →</router-link
            >
          </div>
          <div v-if="loading" class="skeleton" style="height: 120px" />
          <div v-else-if="!d?.recent_files.length" class="empty">
            <Folder :size="36" class="icon" />
            <div>{{ t('dash.noFiles') }}</div>
            <button class="btn primary" @click="router.push('/files?import=1')">{{ t('files.import') }}</button>
          </div>
          <div v-else class="table-wrap">
            <table class="table">
              <thead>
                <tr>
                  <th>{{ t('common.name') }}</th>
                  <th>{{ t('files.format') }}</th>
                  <th>{{ t('common.size') }}</th>
                  <th>{{ t('files.reference') }}</th>
                  <th>{{ t('files.depth') }}</th>
                  <th>{{ t('files.quickcheck') }}</th>
                </tr>
              </thead>
              <tbody>
                <tr
                  v-for="f in d.recent_files"
                  :key="f.id"
                  class="clickable"
                  tabindex="0"
                  @keydown.enter="router.push(`/files?open=${f.id}`)"
                  @click="router.push(`/files?open=${f.id}`)"
                >
                  <td :title="f.path_redacted">{{ middle(f.display_name, 38) }}</td>
                  <td><FormatTag :format="f.format" /></td>
                  <td class="num">{{ bytes(f.byte_size) }}</td>
                  <td>
                    <span v-if="f.reference_id" class="tag">{{ locale === 'en' ? 'Linked' : '已关联' }}</span>
                    <span v-else-if="f.build_guess && f.build_guess.build !== 'unknown'" class="tag warn"
                      >{{ f.build_guess.build }}?</span
                    >
                    <span v-else-if="['cram', 'bam', 'sam'].includes(f.format)" class="tag gray">{{
                      t('common.unknown')
                    }}</span>
                    <span v-else class="faint">—</span>
                  </td>
                  <td class="small">
                    <span v-if="f.computed_depth !== null" class="num"
                      >{{ f.computed_depth.toFixed(1) }}× <span class="faint">{{ t('files.computed') }}</span></span
                    >
                    <span v-else-if="f.declared_depth !== null" class="num"
                      >{{ f.declared_depth }}× <span class="faint">{{ t('files.declared') }}</span></span
                    >
                    <span v-else class="faint">{{ t('common.notComputed') }}</span>
                  </td>
                  <td>
                    <span
                      class="tag"
                      :class="{
                        ok: f.quickcheck_status === 'passed',
                        err: f.quickcheck_status === 'failed',
                        gray: f.quickcheck_status === 'not_run',
                      }"
                      >{{
                        t(
                          f.quickcheck_status === 'passed'
                            ? 'common.yes'
                            : f.quickcheck_status === 'failed'
                              ? 'files.qcFailed'
                              : 'files.qcNotRun',
                        )
                      }}</span
                    >
                  </td>
                </tr>
              </tbody>
            </table>
          </div>
        </section>

        <section class="card">
          <div class="card-title">
            <ListChecks :size="18" class="icon" />{{ t('dash.recentJobs') }}<span class="spacer" /><router-link
              class="small"
              to="/jobs"
              >{{ t('nav.jobs') }} →</router-link
            >
          </div>
          <div v-if="!jobs.length" class="empty small">{{ t('dash.noJobs') }}</div>
          <div v-else class="table-wrap">
            <table class="table">
              <thead>
                <tr>
                  <th>{{ t('common.name') }}</th>
                  <th>{{ t('jobs.stage') }}</th>
                  <th>{{ t('jobs.progress') }}</th>
                  <th>{{ t('common.status') }}</th>
                  <th>{{ t('jobs.elapsed') }}</th>
                </tr>
              </thead>
              <tbody>
                <tr
                  v-for="j in jobs"
                  :key="j.id"
                  class="clickable"
                  tabindex="0"
                  @keydown.enter="router.push(`/jobs?id=${j.id}`)"
                  @click="router.push(`/jobs?id=${j.id}`)"
                >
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
        <section class="card explore">
          <div class="card-title"><Dna :size="19" class="icon" />{{ l('个人研究', 'Personal research') }}</div>
          <router-link v-for="x in entrances" :key="x.to" :to="x.to" class="entry">
            <span class="si"><component :is="x.icon" :size="20" /></span>
            <span class="sb"
              ><b>{{ x.label }}</b
              ><small class="muted">{{ x.desc }}</small></span
            ><ArrowUpRight class="faint" :size="16" />
          </router-link>
        </section>
        <UsageCard />
        <section class="card">
          <div class="card-title"><Download :size="18" class="icon" />{{ t('dash.dlStatus') }}</div>
          <dl class="kv">
            <dt>{{ t('dl.totalDown') }}</dt>
            <dd class="num">{{ speed(live.downloads?.download_bps ?? d?.download_bps ?? 0) }}</dd>
            <dt>{{ t('dl.active') }}</dt>
            <dd class="num">{{ live.downloads?.active ?? d?.active_downloads ?? 0 }}</dd>
            <dt>{{ t('dash.uploadToday') }}</dt>
            <dd class="num">{{ bytes(live.downloads?.quota.used_bytes ?? d?.upload_today ?? 0) }}</dd>
          </dl>
        </section>
        <section class="card">
          <div class="card-title"><Database :size="18" class="icon" />{{ t('dash.refHealth') }}</div>
          <div v-if="!d?.references.length" class="small muted">
            {{ t('refs.empty') }} · <router-link to="/references">{{ t('refs.download') }}</router-link>
          </div>
          <div v-for="r in d?.references ?? []" :key="r.id" class="refrow">
            <span class="ellipsis">{{ r.name }}</span
            ><span class="spacer" />
            <span class="tag" :class="refStatus(r.validation_status)">{{ t('refs.' + r.validation_status) }}</span>
          </div>
        </section>
        <section class="card">
          <div class="card-title"><HardDrive :size="18" class="icon" />{{ t('dash.volume') }}</div>
          <dl class="kv">
            <dt>{{ t('dash.volume') }}</dt>
            <dd class="num">{{ bytes(d?.volume_available ?? null) }} / {{ bytes(d?.volume_total ?? null) }}</dd>
            <dt>{{ t('dash.storage') }}</dt>
            <dd class="num">{{ bytes(d?.managed_bytes ?? 0) }}</dd>
            <dt>{{ t('dash.files') }}</dt>
            <dd class="num">{{ bytes(d?.registered_bytes ?? 0) }}</dd>
          </dl>
        </section>
      </div>
    </div>
  </div>
</template>

<style scoped>
.hero {
  position: relative;
  overflow: hidden;
  border-radius: 18px;
  isolation: isolate;
  color: #fff;
  background:
    radial-gradient(ellipse at 86% 65%, #145d8c77, transparent 52%),
    linear-gradient(110deg, #101f45, #11376b 55%, #1c2765);
}
.intro {
  position: relative;
  display: grid;
  justify-items: start;
  padding: 26px clamp(22px, 3vw, 44px);
  background: linear-gradient(90deg, #0f2348 0%, transparent 67%);
}
.local {
  display: flex;
  align-items: center;
  gap: 8px;
  color: #acf4e7;
  font-size: 12px;
  letter-spacing: 0.04em;
}
.local span {
  width: 3px;
  height: 3px;
  border-radius: 50%;
  background: currentColor;
}
h1 {
  font-size: clamp(28px, 2.2vw, 38px);
  letter-spacing: -0.025em;
  margin: 10px 0 0;
}
.intro p {
  color: #d9e9ff;
  margin: 2px 0 20px;
  line-height: 1.6;
}
.intro .row {
  gap: 12px;
}
.hero .btn {
  height: 39px;
  padding-inline: 17px;
  background: #fff;
  color: #163a76;
  border-color: transparent;
  font-weight: 600;
}
.hero .glass {
  color: white;
  background: #ffffff14;
  border-color: #ffffff61;
}
.hero .btn:hover {
  background: #dbedff;
  color: #14335d;
}
.stats,
.cols,
.tools {
  display: grid;
  gap: 16px;
  grid-template-columns: repeat(4, minmax(0, 1fr));
}
.stat,
.entry {
  display: flex;
  align-items: center;
  gap: 14px;
  text-align: left;
  cursor: pointer;
  font: inherit;
  color: var(--text);
}
.stat {
  padding: 16px 18px;
}
.stat > svg {
  align-self: flex-start;
}
.stat,
.tool,
.entry {
  transition:
    border-color 0.15s,
    background 0.15s,
    box-shadow 0.15s;
}
.stat:hover,
.tool:hover {
  border-color: var(--primary);
  box-shadow: 0 6px 16px rgb(22 65 128 / 8%);
}
.si {
  width: 44px;
  height: 44px;
  border-radius: 12px;
  display: grid;
  place-items: center;
  flex: none;
  background: var(--primary-soft);
  color: var(--primary);
}
.purple,
.entry:nth-child(3) .si {
  background: var(--violet-soft);
  color: var(--violet);
}
.green,
.entry:nth-child(4) .si {
  background: var(--success-soft);
  color: var(--success);
}
.gold {
  background: var(--warning-soft);
  color: var(--warning);
}
.sb {
  display: flex;
  flex-direction: column;
  flex: 1;
  min-width: 0;
  gap: 2px;
}
.sb .num {
  font-size: clamp(20px, 1.7vw, 28px);
  line-height: 1.25;
  font-weight: 650;
  letter-spacing: -0.02em;
}
.cols {
  grid-template-columns: minmax(0, 1fr) minmax(290px, 29%);
  gap: 18px;
}
.cols > * {
  min-width: 0;
  gap: 18px;
}
.tools {
  gap: 10px;
}
.tool {
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 9px;
  min-height: 80px;
  padding: 10px 6px;
  border: 1px solid var(--border);
  border-radius: 11px;
  background: var(--card-2);
  color: var(--primary);
  cursor: pointer;
  font: inherit;
}
.tool:nth-child(3n + 2) {
  color: var(--violet);
}
.tool:nth-child(3n) {
  color: var(--success);
}
.tool span {
  font-size: 13px;
  color: var(--text);
  font-weight: 500;
}
.steps {
  padding: 0;
  margin: 0;
  list-style: none;
}
.steps a,
.entry {
  display: flex;
  gap: 14px;
  align-items: center;
  padding: 12px 2px;
  color: var(--text);
  border-top: 1px solid var(--border);
}
.steps a:hover,
.entry:hover {
  text-decoration: none;
  color: var(--primary);
  background: var(--card-2);
}
.steps b {
  font: 600 13px var(--mono);
  background: var(--primary-soft);
  color: var(--primary);
  border-radius: 10px;
  display: grid;
  place-items: center;
  height: 36px;
  width: 36px;
  flex: none;
}
.steps span {
  flex: 1;
}
.steps small {
  display: block;
  color: var(--text-2);
  font-size: 12px;
  margin-top: 3px;
}
.steps svg {
  color: var(--text-3);
  flex: none;
}
.entry .si {
  width: 36px;
  height: 36px;
  border-radius: 10px;
}
.entry:last-child,
.steps li:last-child a {
  padding-bottom: 4px;
}
.entry small {
  font-size: 12px;
}
.refrow {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 6px 0;
  border-bottom: 1px solid var(--border);
}
@media (max-width: 1250px) {
  .stat {
    gap: 9px;
    padding: 14px;
  }
  .stat > svg {
    display: none;
  }
  .stat .si {
    width: 36px;
    height: 36px;
  }
  .tools {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }
  .tool {
    flex-direction: row;
    min-height: 54px;
  }
}
@media (max-width: 900px), (min-width: 1024px) and (max-width: 1100px) {
  .cols {
    grid-template-columns: minmax(0, 1fr);
  }
  .stats {
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 10px;
  }
}
@media (max-width: 700px) {
  .intro {
    padding: 20px;
    background: linear-gradient(90deg, #0f2348, transparent);
  }
  .intro p {
    max-width: 65%;
    font-size: 13px;
  }
  .hero .btn {
    padding-inline: 10px;
  }
  .stat {
    padding: 12px;
    gap: 8px;
  }
  .stat .si {
    width: 31px;
    height: 33px;
    border-radius: 9px;
  }
  .si svg {
    width: 18px;
  }
  .sb .num {
    font-size: 18px;
  }
  .tool {
    flex-direction: column;
  }
  .stat .small {
    font-size: 12px;
  }
}
.activity {
  align-items: center;
  color: var(--deep);
  font-weight: 600;
  padding: 12px 18px;
}
</style>
