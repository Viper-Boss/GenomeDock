<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { computed, onMounted, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRoute, useRouter } from 'vue-router'
import {
  BarChart3,
  Cpu,
  Download,
  FileSearch,
  Fingerprint,
  ListTree,
  Play,
  RotateCcw,
  ShieldCheck,
  Sigma,
  Square,
  Trash2,
  Waves,
  Workflow,
} from 'lucide-vue-next'
import FormatTag from '../components/FormatTag.vue'
import ResearchSpace from '../components/ResearchSpace.vue'
import ToolRunnerModal from '../components/ToolRunnerModal.vue'
import { api, requestId } from '../api/client'
import { searchError, useFileSearch } from '../api/fileSearch'
import type {
  FileRecord,
  Job,
  JobKind,
  ToolCatalogItem,
  ToolCatalogView,
  WorkflowRecord,
  WorkflowTemplate,
} from '../api/types'
import { useApp } from '../stores/app'
import { useLive } from '../stores/live'
import { bytes } from '../utils/format'

const { t, locale } = useI18n()
const route = useRoute()
const router = useRouter()
const app = useApp()
const live = useLive()

const isEn = computed(() => locale.value === 'en')
const activeTab = ref<'plugins' | 'builtin' | 'workflows' | 'research'>((route.query.tab as any) || (route.query.kind ? 'builtin' : 'plugins'))
const files = ref<FileRecord[]>([])
const filesTotal = ref(0)
const fileSearch = ref('')
const chosen = ref<Record<string, string>>({})
const catalog = ref<ToolCatalogView | null>(null)
const runningTool = ref<ToolCatalogItem | null>(null)
const installingId = ref<string | null>(null)
const templates = ref<WorkflowTemplate[]>([])
const workflows = ref<WorkflowRecord[]>([])
const wfFileChosen = ref<Record<string, string>>({})
const beginSearch = useFileSearch(fileSearch)

interface Tool { kind: JobKind; icon: any; formats: string[]; cost: 'low' | 'medium' | 'high'; output: string }
const TOOLS: Tool[] = [
  { kind: 'quickcheck', icon: ShieldCheck, formats: ['cram', 'bam', 'sam'], cost: 'low', output: 'OK / FAIL' },
  { kind: 'sha256', icon: Fingerprint, formats: [], cost: 'medium', output: 'SHA-256' },
  { kind: 'index', icon: ListTree, formats: ['bam', 'cram', 'vcf_gz'], cost: 'medium', output: '.bai/.csi/.crai/.tbi' },
  { kind: 'faidx', icon: ListTree, formats: ['fasta', 'fasta_gz'], cost: 'low', output: '.fai' },
  { kind: 'flagstat', icon: Sigma, formats: ['cram', 'bam', 'sam'], cost: 'high', output: 'JSON' },
  { kind: 'stats', icon: BarChart3, formats: ['cram', 'bam', 'sam'], cost: 'high', output: 'SN summary' },
  { kind: 'coverage', icon: Waves, formats: ['cram', 'bam'], cost: 'high', output: 'mean depth' },
]
const focus = computed(() => route.query.kind as string | undefined)

async function loadFiles() {
  const { list, signal } = beginSearch()
  try {
    const res = await list({ page_size: 200 })
    if (signal.aborted) return
    files.value = res.items
    filesTotal.value = res.total
    for (const selected of [chosen.value, wfFileChosen.value]) {
      for (const [key, id] of Object.entries(selected)) {
        if (!res.items.some(f => f.id === id && f.exists)) delete selected[key]
      }
    }
    const id = route.query.file
    const task = TOOLS.find(t => t.kind === focus.value)
    if (typeof id === 'string' && task && eligible(task).some(f => f.id === id && f.exists)) chosen.value[task.kind] ??= id
  } catch {
    if (!signal.aborted) app.toast(searchError(locale.value), 'err')
  }
}

async function loadCatalog() {
  try {
    catalog.value = await api.get<ToolCatalogView>('/api/v1/tools/catalog')
  } catch (e) {
    app.fail(e)
  }
}

async function loadWorkflows() {
  try {
    ;[templates.value, workflows.value] = await Promise.all([
      api.get<WorkflowTemplate[]>('/api/v1/workflows/templates'),
      api.get<WorkflowRecord[]>('/api/v1/workflows'),
    ])
  } catch (e) {
    app.fail(e)
  }
}

function loadWorkspace() {
  if (activeTab.value === 'research') return
  loadFiles()
  loadCatalog()
  loadWorkflows()
}
onMounted(loadWorkspace)
watch(() => live.enginesTick, () => { if (activeTab.value !== 'research') loadCatalog() })
watch(() => live.workflowsTick, () => { if (activeTab.value !== 'research') loadWorkflows() })
watch(activeTab, (v, old) => {
  router.replace({ query: { ...route.query, tab: v } })
  if (old === 'research') loadWorkspace()
})

const eligible = (tool: Tool) => files.value.filter((f) => !tool.formats.length || tool.formats.includes(f.format))
const eligibleForFormats = (formats: string[]) => files.value.filter((f) => f.exists && formats.includes(f.format))

async function run(tool: Tool) {
  const id = chosen.value[tool.kind]
  if (!id) return
  try {
    const j = await api.post<Job>('/api/v1/jobs', { kind: tool.kind, file_id: id, client_request_id: requestId() })
    app.toast(t('convert.started'), 'ok')
    router.push(`/jobs?id=${j.id}`)
  } catch (e) {
    app.fail(e)
  }
}

async function installPkg(id: string) {
  installingId.value = id
  try {
    const j = await api.post<Job>(`/api/v1/tools/${id}/install`)
    app.toast(t('tools.installStarted'), 'ok')
    router.push(`/jobs?id=${j.id}`)
  } catch (e) {
    app.fail(e)
  } finally {
    installingId.value = null
  }
}

async function uninstallPkg(id: string) {
  if (!confirm(t('tools.uninstallConfirm'))) return
  try {
    await api.del(`/api/v1/tools/${id}/install`)
    app.toast(t('common.saved'), 'ok')
    loadCatalog()
  } catch (e) {
    app.fail(e)
  }
}

async function startWf(tpl: WorkflowTemplate) {
  const fid = wfFileChosen.value[tpl.id]
  if (!fid) return
  try {
    await api.post<WorkflowRecord>('/api/v1/workflows', { template_id: tpl.id, file_id: fid })
    app.toast(t('tools.wfStarted'), 'ok')
    loadWorkflows()
  } catch (e) {
    app.fail(e)
  }
}

async function cancelWf(id: string) {
  try {
    await api.post(`/api/v1/workflows/${id}/cancel`)
    loadWorkflows()
  } catch (e) {
    app.fail(e)
  }
}

async function resumeWf(id: string) {
  try {
    await api.post(`/api/v1/workflows/${id}/resume`)
    loadWorkflows()
  } catch (e) {
    app.fail(e)
  }
}

function tierLabel(tier: string) {
  return t('tools.tier_' + tier)
}
</script>

<template>
  <div class="page">
    <div class="page-head"><div><h1>{{ t('tools.title') }}</h1><p>{{ t('tools.subtitle') }}</p></div></div>

    <div class="notice small" v-if="app.usage?.offline && activeTab==='plugins'">{{ isEn ? 'Offline · Installed local tools only' : '已离线，仅可运行已安装的本地工具' }}</div>
    <div class="tabs">
      <button :class="{ active: activeTab === 'plugins' }" @click="activeTab = 'plugins'">{{ t('tools.tabPlugins') }}</button>
      <button :class="{ active: activeTab === 'builtin' }" @click="activeTab = 'builtin'">{{ t('tools.tabBuiltin') }}</button>
      <button :class="{ active: activeTab === 'workflows' }" @click="activeTab = 'workflows'">{{ t('tools.tabWorkflows') }}</button>
      <button :class="{active:activeTab==='research'}" @click="activeTab='research'">{{ isEn ? 'Research preview' : '研究预览' }}</button>
    </div>
    <ResearchSpace v-if="activeTab==='research'" />
    <form v-else class="row wrap" style="margin: 12px 0" @submit.prevent="loadFiles">
      <input v-model="fileSearch" autocomplete="off" spellcheck="false" class="input" :placeholder="t('common.search')" :aria-label="t('common.search')" />
      <button class="btn sm" type="submit">{{ t('common.search') }}</button>
      <span v-if="filesTotal > files.length" class="muted small">{{ t('vcf.listLimit') }}</span>
    </form>

    <template v-if="activeTab === 'plugins' && catalog">
      <section class="card stack" style="margin-bottom: 16px">
        <div class="row wrap">
          <Cpu :size="18" class="icon" />
          <b>{{ t('tools.runtimesTitle') }}</b>
          <span class="muted small">{{ catalog.platform }}</span>
          <span class="spacer" />
          <span class="tag small">JVM -Xmx {{ catalog.backends.recommended_jvm_heap_mb }} MB</span>
          <span class="tag small" :class="catalog.backends.wsl.available ? 'ok' : ''">WSL2: {{ catalog.backends.wsl.available ? t('onboard.ready') : '—' }}</span>
          <span class="tag small" :class="catalog.backends.docker?.ok ? 'ok' : ''">Docker: {{ catalog.backends.docker?.ok ? (catalog.backends.docker.version ?? t('onboard.ready')) : '—' }}</span>
        </div>
        <div class="rt-grid">
          <div v-for="rt in catalog.runtimes" :key="rt.package.id" class="rt-item row wrap">
            <div style="flex: 1; min-width: 180px">
              <b>{{ rt.package.name }}</b>
              <span class="small faint"> · {{ rt.package.version }} · {{ rt.package.license }}</span>
              <div class="small muted">{{ isEn ? rt.package.description_en : rt.package.description_zh }}</div>
            </div>
            <span class="tag" :class="rt.engine?.ok ? 'ok' : ''">
              {{ rt.engine?.ok ? (rt.engine.version ?? t('onboard.ready')) : t('onboard.missing') }}
            </span>
            <button
              v-if="!rt.engine?.ok && rt.available_for_platform"
              class="btn sm primary"
              :disabled="app.usage?.offline || installingId === rt.package.id"
              @click="installPkg(rt.package.id)"
            >
              <Download :size="14" />{{ t('tools.install') }}{{ rt.size_mb ? ` (${rt.size_mb} MB)` : '' }}
            </button>
            <button v-if="rt.package.id === 'picard' && rt.managed_installed" class="btn sm" @click="uninstallPkg(rt.package.id)">
              <Trash2 :size="14" />{{ t('tools.uninstall') }}
            </button>
          </div>
        </div>
      </section>

      <div class="tools">
        <article v-for="item in catalog.tools" :key="item.descriptor.id" class="card tool">
          <div class="row wrap">
            <b style="font-size: 16px">{{ item.descriptor.name }}</b>
            <span class="spacer" />
            <span class="tag small">{{ tierLabel(item.descriptor.tier) }}</span>
            <span class="tag small" :class="item.engine?.ok ? 'ok' : ''">{{ item.engine?.ok ? (item.engine.version ?? t('onboard.ready')) : t('onboard.missing') }}</span>
          </div>
          <p class="muted small">{{ isEn ? item.descriptor.description_en : item.descriptor.description_zh }}</p>
          <dl class="kv small">
            <dt>{{ t('tools.formats') }}</dt>
            <dd class="row wrap"><FormatTag v-for="f in item.descriptor.input_formats" :key="f" :format="f" /></dd>
            <dt>{{ t('tools.output') }}</dt>
            <dd>{{ isEn ? item.descriptor.output_summary_en : item.descriptor.output_summary_zh }}</dd>
            <dt>{{ isEn ? 'Installation' : '安装方式' }}</dt>
            <dd>{{ item.available_for_platform ? item.package.version + ' · SHA-256' : (isEn ? 'Local only' : '仅本地提供') }}</dd>
            <dt>{{ isEn ? 'Licence' : '许可证' }}</dt>
            <dd>{{ item.package.license }} <span v-if="item.descriptor.produces_html_report" class="tag ok small" style="margin-left: 6px">HTML Report</span></dd>
          </dl>
          <div class="row wrap">
            <button
              v-if="item.engine?.ok"
              class="btn primary sm"
              :disabled="app.usage?.offline && item.package.id === 'snpeff'" @click="runningTool = item"
            >
              <Play :size="14" />{{ t('tools.run') }}
            </button>
            <button
              v-else-if="item.available_for_platform"
              class="btn primary sm"
              :disabled="app.usage?.offline || installingId === item.package.id"
              @click="installPkg(item.package.id)"
            >
              <Download :size="14" />{{ t('tools.install') }}{{ item.size_mb ? ` (${item.size_mb} MB)` : '' }}
            </button>
            <span v-else class="small faint">{{ t('tools.manualHint', { env: 'GENOMEDOCK_' + item.package.binary_name.toUpperCase() }) }}</span>
            <span class="spacer" />
            <button
              v-if="item.managed_installed"
              class="btn sm ghost"
              @click="uninstallPkg(item.package.id)"
            >
              <Trash2 :size="14" />{{ t('tools.uninstall') }}
            </button>
          </div>
        </article>
      </div>
    </template>

    <div v-else-if="activeTab === 'builtin'" class="tools">
      <article class="card tool">
        <div class="card-title"><ListTree :size="18" class="icon" />{{ t('vcf.title') }}</div>
        <p class="muted small">{{ t('vcf.subtitle') }}</p>
        <button class="btn primary sm" @click="router.push('/vcf')">{{ t('vcf.open') }} →</button>
      </article>
      <article class="card tool">
        <div class="card-title"><FileSearch :size="18" class="icon" />{{ t('tools.header') }}</div>
        <p class="muted small">{{ t('tools.headerDesc') }}</p>
        <button class="btn sm" @click="router.push('/files')">{{ t('nav.files') }} →</button>
      </article>
      <article v-for="tool in TOOLS" :key="tool.kind" class="card tool" :class="{ focus: focus === tool.kind }">
        <div class="card-title"><component :is="tool.icon" :size="18" class="icon" />{{ t('kinds.' + tool.kind) }}</div>
        <p class="muted small">{{ t('kindDesc.' + tool.kind) }}</p>
        <dl class="kv small">
          <dt>{{ t('tools.formats') }}</dt><dd class="row wrap"><FormatTag v-for="f in tool.formats" :key="f" :format="f" /><span v-if="!tool.formats.length">{{ t('common.all') }}</span></dd>
          <dt>{{ t('tools.resource') }}</dt><dd>{{ t('tools.' + tool.cost) }}</dd>
          <dt>{{ t('tools.output') }}</dt><dd>{{ tool.output }}</dd>
        </dl>
        <div class="row">
          <select v-model="chosen[tool.kind]" class="select" style="flex: 1; min-width: 0">
            <option value="">{{ t('convert.chooseFile') }}</option>
            <option v-for="f in eligible(tool)" :key="f.id" :value="f.id">{{ f.display_name }} · {{ bytes(f.byte_size) }}</option>
          </select>
          <button class="btn primary sm" :disabled="!chosen[tool.kind]" @click="run(tool)">{{ t('tools.run') }}</button>
        </div>
      </article>
    </div>

    <div v-else-if="activeTab === 'workflows'" class="stack">
      <div class="tools">
        <article v-for="tpl in templates" :key="tpl.id" class="card tool">
          <div class="card-title"><Workflow :size="18" class="icon" />{{ isEn ? tpl.name_en : tpl.name_zh }}</div>
          <p class="muted small">{{ isEn ? tpl.description_en : tpl.description_zh }}</p>
          <ol class="wf-steps small">
            <li v-for="(s, i) in tpl.steps" :key="i">{{ isEn ? s.label_en : s.label_zh }}</li>
          </ol>
          <div class="row">
            <select v-model="wfFileChosen[tpl.id]" class="select" style="flex: 1; min-width: 0">
              <option value="">{{ t('convert.chooseFile') }}</option>
              <option v-for="f in eligibleForFormats(tpl.input_formats)" :key="f.id" :value="f.id">{{ f.display_name }}</option>
            </select>
            <button class="btn primary sm" :disabled="!wfFileChosen[tpl.id]" @click="startWf(tpl)"><Play :size="14" />{{ t('tools.run') }}</button>
          </div>
        </article>
      </div>

      <section v-if="workflows.length" class="card stack">
        <div class="card-title">{{ t('tools.wfHistory') }}</div>
        <div v-for="wf in workflows" :key="wf.id" class="wf-row stack">
          <div class="row wrap">
            <router-link v-if="wf.template_id==='genome_qc'" :to="'/explorer?run='+wf.id">{{ wf.title }} →</router-link>
            <b v-else>{{ wf.title }}</b>
            <span class="tag small" :class="wf.state === 'completed' ? 'ok' : wf.state === 'failed' ? 'err' : ''">{{ wf.state }}</span>
            <span class="spacer" />
            <button v-if="wf.state === 'running' || wf.state === 'pending'" class="btn sm danger" @click="cancelWf(wf.id)"><Square :size="13" />{{ t('common.cancel') }}</button>
            <button v-if="wf.state === 'failed' || wf.state === 'cancelled'" class="btn sm" @click="resumeWf(wf.id)"><RotateCcw :size="13" />{{ t('common.resume') }}</button>
          </div>
          <div class="row wrap small">
            <span v-for="st in wf.steps" :key="st.id" class="tag small" :class="st.state === 'completed' ? 'ok' : st.state === 'failed' ? 'err' : ''">
              {{ st.step_index + 1 }}. {{ st.label }} · {{ st.state }}
            </span>
          </div>
          <div v-if="wf.error_message" class="small muted">{{ wf.error_message }}</div>
        </div>
      </section>
    </div>

    <ToolRunnerModal v-if="runningTool" :item="runningTool" :initial-file="String(route.query.file || '')" :files="files" @close="runningTool = null" />
  </div>
</template>

<style scoped>
@media (max-width:650px) {
  .tabs {display:grid;grid-template-columns:1fr 1fr}
  .tabs button {padding:10px 4px;white-space:normal}
}
.tools { display: grid; grid-template-columns: repeat(auto-fill, minmax(min(100%,320px), 1fr)); gap: 16px; }
.tool { display: flex; flex-direction: column; gap: 10px; }
.tool p { margin: 0; flex: 1; }
.tool.focus { border-color: var(--primary); box-shadow: 0 0 0 3px var(--primary-soft); }
.rt-grid { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(100%,300px), 1fr)); gap: 12px; }
.rt-item { border: 1px solid var(--border); border-radius: 10px; padding: 10px 12px; gap: 10px; }
.wf-steps { margin: 0; padding-left: 18px; display: flex; flex-direction: column; gap: 4px; }
.wf-row { border-top: 1px solid var(--border); padding-top: 10px; }
</style>
