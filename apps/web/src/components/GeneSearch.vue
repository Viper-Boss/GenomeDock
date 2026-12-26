<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { Search, Dna } from 'lucide-vue-next'
import { api, errorText, requestId } from '../api/client'
import type { Job } from '../api/types'
import PathPicker from './PathPicker.vue'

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
const props = defineProps<{ reference: string }>()
const id = defineModel<string>({ required: true })
const emit = defineEmits<{ jump: [hit: Hit] }>()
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
  const list = await api.get<Library[]>('/api/v1/genes')
  if (n !== turn) return
  libraries.value = list.filter((x) => x.reference_id === props.reference)
  if (!library.value) id.value = libraries.value[0]?.id ?? ''
}
watch(
  () => props.reference,
  () => {
    id.value = ''
    libraries.value = []
    job.value = ''
    run(refresh)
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
    <router-link v-if="job" :to="'/jobs?id=' + job"
      >{{
        l('查看任务或取消，完成后刷新索引', 'View or cancel job. Refresh indexes when complete.')
      }}
      →</router-link
    >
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
