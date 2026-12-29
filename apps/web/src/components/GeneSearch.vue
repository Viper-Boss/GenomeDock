<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { Search, Dna } from 'lucide-vue-next'
import { api, errorText, requestId } from '../api/client'
import type { Job } from '../api/types'
import { useLive } from '../stores/live'
import { useApp } from '../stores/app'
import PathPicker from './PathPicker.vue'

const app = useApp(),
  live = useLive()
interface Edition {
  release: string
  bytes: number
  assembly: string
  sha256: string
  url: string
}
const offer = ref<Edition | null>(null)
const installed = computed(() => libraries.value.find((x) => x.sha256 === offer.value?.sha256))
function download() {
  if (!offer.value || app.usage?.offline !== false || busy.value || installed.value) return
  run(async (n) => {
    const j = await api.post<Job>('/api/v1/jobs', {
      kind: 'gencode_update',
      reference_id: props.reference,
      client_request_id: requestId(),
    })
    if (n === turn) job.value = j.id
  })
}
interface Library {
  id: string
  reference_id: string
  release: string
  assembly: string
  genes: number
  exons: number
  sha256: string
  verified_checksum: boolean
  skipped_exons: number
}
interface Hit {
  chr: string
  lo: number
  hi: number
  gid: string
  symbol: string
  strand: string
  n: number
}
const props = defineProps<{ reference: string; initialLibrary?: string }>()
const id = defineModel<string>({ required: true })
const emit = defineEmits<{ jump: [hit: Hit]; ready: [] }>()
const { locale } = useI18n()
const l = (a: string, b: string) => (locale.value === 'en' ? b : a)
const libraries = ref<Library[]>([]),
  library = computed(() => libraries.value.find((x) => x.id === id.value))
const query = ref(''),
  found = ref<{ rows: Hit[]; more: boolean }>(),
  error = ref(''),
  busy = ref(false),
  confirm = ref(false)
const picking = ref(false),
  path = ref(''),
  release = ref(''),
  assembly = ref('GRCh38'),
  sha = ref(''),
  job = ref('')
const tracked = computed(() => live.jobs[job.value])
const downloading = computed(
  () =>
    !!job.value &&
    (!tracked.value || !['failed', 'completed', 'cancelled', 'interrupted'].includes(tracked.value.state)),
)
watch(
  () => tracked.value?.state,
  (state) => {
    if (state === 'completed') {
      const selected = tracked.value?.result?.id
      run(async (n) => {
        await refresh(n)
        if (n === turn && libraries.value.some((x) => x.id === selected)) id.value = selected
      })
    }
  },
)
let turn = 0
async function run(action: (n: number) => Promise<void>) {
  const n = ++turn
  busy.value = true
  error.value = ''
  try {
    await action(n)
  } catch (e) {
    if (n === turn) error.value = errorText(e, locale.value)
  } finally {
    if (n === turn) busy.value = false
  }
}
async function refresh(n: number) {
  if (!props.reference) return
  const [list, edition] = await Promise.all([
    api.get<Library[]>('/api/v1/genes'),
    api.get<Edition | null>('/api/v1/genes/gencode/' + encodeURIComponent(props.reference)),
  ])
  if (n !== turn) return
  offer.value = edition
  libraries.value = list.filter((x) => x.reference_id === props.reference)
  if (!library.value) {
    const preferred = libraries.value.find((x) => x.id === props.initialLibrary)
    id.value = preferred?.id ?? libraries.value[0]?.id ?? ''
  }
}
watch(
  () => props.reference,
  () => {
    id.value = ''
    libraries.value = []
    offer.value = null
    job.value = ''
    void run(refresh).then(() => emit('ready'))
  },
  { immediate: true, flush: 'sync' },
)
watch([id, query], () => {
  found.value = undefined
  confirm.value = false
})
function search() {
  found.value = undefined
  run(async (n) => {
    const data = await api.post<{ rows: Hit[]; more: boolean }>('/api/v1/genes/search', {
      id: id.value,
      reference_id: props.reference,
      query: query.value.trim(),
    })
    if (n === turn) found.value = data
  })
}
function build() {
  run(async (n) => {
    const j = await api.post<Job>('/api/v1/jobs', {
      kind: 'gene_import',
      client_request_id: requestId(),
      gene_import: {
        path: path.value,
        release: release.value.trim(),
        assembly: assembly.value,
        reference_id: props.reference,
        sha256: sha.value.trim() || null,
      },
    })
    if (n === turn) job.value = j.id
  })
}
function remove() {
  run(async (n) => {
    await api.del('/api/v1/genes/' + id.value)
    if (n === turn) {
      id.value = ''
      await refresh(n)
    }
  })
}
</script>
<template>
  <section class="genes stack" v-if="reference">
    <div class="row wrap">
      <Dna :size="17" /><b>{{ l('基因注释', 'Gene annotations') }}</b>
      <select class="select" :aria-label="l('注释版本', 'Annotation release')" v-model="id" :disabled="busy">
        <option value="">{{ l('关闭轨道', 'Track off') }}</option>
        <option v-for="x in libraries" :key="x.id" :value="x.id">
          {{ x.release }} · {{ x.assembly }} · {{ x.sha256.slice(0, 8) }}
        </option>
      </select>
      <button class="btn sm" :disabled="busy" @click="run(refresh)">{{ l('刷新索引', 'Refresh indexes') }}</button>
    </div>
    <div class="row wrap small" v-if="offer">
      <b>{{ offer.release }}</b
      ><span>{{ offer.assembly }} · {{ (offer.bytes / 1048576).toFixed(1) }} MiB</span>
      <button v-if="installed" class="btn sm" @click="id = installed.id" :disabled="id === installed.id">
        {{
          id === installed.id
            ? l('已是推荐版', 'Recommended version installed')
            : l('切换到推荐版', 'Use recommended version')
        }}
      </button>
      <button
        v-else
        class="btn sm download-edition"
        :disabled="busy || downloading || app.usage?.offline !== false"
        @click="download"
      >
        {{ l('一键下载 / 更新', 'Download / update') }}
      </button>
      <small v-if="app.usage?.offline">{{ l('完全离线模式已阻止下载', 'Offline mode blocks downloads') }}</small>
      <details>
        <summary>{{ l('来源与校验', 'Source and checksum') }}</summary>
        {{ offer.url }} · SHA-256 {{ offer.sha256 }}
        <p>
          {{
            l(
              '使用应用内固定版本，仅点击后访问 EMBL-EBI。建库需预留 4 GiB，保留原索引。',
              'Pinned in this app. Contacts EMBL-EBI only on click. Reserve 4 GiB. Existing indexes are kept.',
            )
          }}
        </p>
      </details>
    </div>
    <small class="muted" v-else-if="!busy">{{
      l(
        'GENCODE 推荐下载需完整匹配 GRCh37 或 GRCh38 主染色体，可手动导入 GTF。',
        'Recommended GENCODE downloads require matching GRCh37 or GRCh38 primary chromosomes. Local GTF import is available.',
      )
    }}</small>
    <form v-if="library" class="row wrap" @submit.prevent="search">
      <input
        class="input flex"
        v-model="query"
        maxlength="160"
        :disabled="busy"
        :aria-label="l('基因名称或 ID', 'Gene name or ID')"
        :placeholder="l('基因名称或 ID，可输入前缀', 'Gene symbol or ID prefix')"
      />
      <button class="btn primary" :disabled="busy || !query.trim()">
        <Search :size="16" />{{ l('搜索基因', 'Find genes') }}
      </button>
    </form>
    <div v-if="found" class="hits" aria-live="polite">
      <button v-for="h in found.rows" :key="h.chr + h.gid" class="hit row wrap" @click="emit('jump', h)">
        <b>{{ h.symbol }}</b
        ><span>{{ h.gid }}</span
        ><span>{{ h.chr }}:{{ h.lo }}–{{ h.hi }} ({{ h.strand }})</span>
        <span class="tag">{{ h.n }} {{ l('条转录本', 'transcripts') }}</span>
        <span class="spacer" />{{
          h.hi - h.lo >= 20000 ? l('查看 5′ 端 20 kb', 'View 5′ 20 kb') : l('定位', 'Go')
        }}
        →
      </button>
      <small v-if="!found.rows.length">{{ l('本版注释中未找到匹配项。', 'No matches in this release.') }}</small>
      <small v-if="found.more">{{
        l('仅显示前 30 项，请补全名称。', 'First 30 results. Refine your search.')
      }}</small>
    </div>
    <details>
      <summary>{{ l('导入或管理本地 GTF', 'Import or manage local GTF') }}</summary>
      <div class="stack small">
        <p>
          {{
            l(
              '选择与上方参考同版本的 GTF 或 GTF.gz，按外显子建库。核对版本声明、序列名和坐标边界，无法据此证明序列完全相同。',
              'Use a GTF or GTF.gz for this reference. Exon indexing checks build labels, names and bounds. These checks cannot prove sequence identity.',
            )
          }}
        </p>
        <div class="row wrap" v-if="library">
          {{ library.genes }} {{ l('个基因', 'genes') }} · {{ library.exons }} {{ l('个外显子', 'exons') }} ·
          {{ l('跳过', 'Skipped') }} {{ library.skipped_exons }} ·
          {{ library.verified_checksum ? l('已核对', 'Verified') : l('仅记录', 'Recorded only') }} SHA-256
          {{ library.sha256 }}
          <button class="btn sm" @click="confirm = !confirm">{{ l('移除索引', 'Remove index') }}</button>
          <button v-if="confirm" class="btn sm danger" :disabled="busy" @click="remove">
            {{ l('确认仅移除索引', 'Confirm index removal') }}
          </button>
        </div>
        <form class="stack" @submit.prevent="build">
          <div class="row wrap">
            <button type="button" class="btn" @click="picking = true">
              {{ l('选择 GTF 文件', 'Choose GTF') }}</button
            >{{ path.split(/[\\/]/).pop() }}
            <select class="select" :aria-label="l('参考版本', 'Assembly')" v-model="assembly">
              <option>GRCh38</option>
              <option>GRCh37</option>
              <option value="custom">{{ l('自定义', 'Custom') }}</option>
            </select>
            <input
              class="input flex"
              required
              maxlength="96"
              v-model="release"
              :aria-label="l('来源和版本', 'Source and release')"
              :placeholder="l('来源和版本', 'Source and release')"
            />
          </div>
          <div class="row wrap">
            <input
              class="input flex"
              pattern="[A-Fa-f0-9]{64}"
              v-model="sha"
              aria-label="SHA-256"
              :placeholder="l('来源 SHA-256（可选）', 'Expected SHA-256 (optional)')"
            />
            <button class="btn" :disabled="busy || !path || !release.trim()">
              {{ l('建立索引', 'Build index') }}
            </button>
          </div>
        </form>
        <PathPicker
          v-if="picking"
          mode="files"
          :multiple="false"
          :filter-ext="['gtf', 'gz']"
          @pick="
            (p) => {
              path = p[0] ?? ''
              sha = ''
            }
          "
          @close="picking = false"
        />
      </div>
    </details>
    <small v-if="downloading" role="status"
      >{{ tracked?.stage || l('等待任务', 'Waiting for job') }}
      {{ tracked?.progress_value != null ? Math.floor(tracked.progress_value * 100) + '%' : '' }}</small
    >
    <router-link v-if="job" :to="'/jobs?id=' + job">{{ l('查看任务或取消', 'View or cancel job') }} →</router-link>
    <div class="notice" role="alert" v-if="error">{{ error }}</div>
  </section>
</template>
<style scoped>
.genes {
  padding: 14px;
  background: var(--bg);
  border-radius: 12px;
  gap: 10px;
}
.hits {
  max-height: 180px;
  overflow: auto;
}
.hit {
  width: 100%;
  border: none;
  border-radius: 8px;
  color: inherit;
  cursor: pointer;
  background: transparent;
  padding: 9px;
}
.hit b,
summary {
  color: var(--primary);
}
.hit:hover {
  background: var(--border);
}
summary {
  cursor: pointer;
  font-size: 13px;
}
input,
select {
  max-width: 100%;
  min-width: 0;
}
select {
  width: auto;
}
</style>
