<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRoute, useRouter } from 'vue-router'
import { BarChart3, FileSearch, Fingerprint, ListTree, ShieldCheck, Sigma, Waves } from 'lucide-vue-next'
import FormatTag from '../components/FormatTag.vue'
import { api, requestId } from '../api/client'
import type { FileRecord, Job, JobKind } from '../api/types'
import { useApp } from '../stores/app'
import { bytes } from '../utils/format'

const { t } = useI18n()
const route = useRoute()
const router = useRouter()
const app = useApp()
const files = ref<FileRecord[]>([])
const filesTotal = ref(0)
const fileSearch = ref('')
const chosen = ref<Record<string, string>>({})
let listGen = 0

async function loadFiles() {
  const gen = ++listGen
  try {
    const q = new URLSearchParams({ page_size: '200' })
    if (fileSearch.value.trim()) q.set('search', fileSearch.value.trim())
    const res = await api.get<{ items: FileRecord[]; total: number }>(`/api/v1/files?${q}`)
    if (gen !== listGen) return
    files.value = res.items
    filesTotal.value = res.total
  } catch (e) {
    app.fail(e)
  }
}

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

onMounted(loadFiles)
const eligible = (tool: Tool) => files.value.filter((f) => !tool.formats.length || tool.formats.includes(f.format))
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
</script>

<template>
  <div class="page">
    <div class="page-head"><div><h1>{{ t('tools.title') }}</h1><p>{{ t('tools.subtitle') }}</p></div></div>
    <form class="row wrap" style="margin-bottom: 12px" @submit.prevent="loadFiles">
      <input v-model="fileSearch" class="input" :placeholder="t('common.search')" :aria-label="t('common.search')" />
      <button class="btn sm" type="submit">{{ t('common.search') }}</button>
      <span v-if="filesTotal > files.length" class="muted small">{{ t('vcf.listLimit') }}</span>
    </form>
    <div class="tools">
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
  </div>
</template>

<style scoped>
.tools { display: grid; grid-template-columns: repeat(auto-fill, minmax(300px, 1fr)); gap: 16px; }
.tool { display: flex; flex-direction: column; gap: 8px; }
.tool p { margin: 0; flex: 1; }
.tool.focus { border-color: var(--primary); box-shadow: 0 0 0 3px var(--primary-soft); }
</style>
