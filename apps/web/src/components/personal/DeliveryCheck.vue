<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, reactive, ref, shallowRef, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { ClipboardCheck, FileArchive, FolderPlus, Search, RefreshCw, ShieldCheck } from 'lucide-vue-next'
import { api, request, requestId } from '../../api/client'
import type { FileDetail, FileRecord, Job, ReferenceRecord } from '../../api/types'
import { bytes } from '../../utils/format'
import FormatTag from '../FormatTag.vue'
import JobProgress from '../JobProgress.vue'
import JobState from '../JobState.vue'
import {
  deliveryGaps,
  digestState,
  indexState,
  inspectJob,
  isAlignment,
  parseManifest,
  referenceState,
} from './delivery'

const { locale } = useI18n()
const l = (zh: string, en: string) => (locale.value === 'en' ? en : zh)
const files = shallowRef<FileRecord[]>([])
const chosen = ref<string[]>([])
const filter = ref('')
const selected = computed(() => files.value.filter((f) => chosen.value.includes(f.id)))
const visible = computed(() =>
  files.value.filter((f) =>
    [f.display_name, f.format].some((text) => text.toLowerCase().includes(filter.value.trim().toLowerCase())),
  ),
)
const expected = reactive({ alignment: false, variants: false, paired: false })
const checked = shallowRef<FileDetail[]>([])
const references = shallowRef<Set<string> | null>(null)
const loading = ref(false),
  checking = ref(false),
  failed = ref(false)
const missed = ref(0)
const refChecks = computed(
  () => new Map(checked.value.map((d) => [d.file.id, referenceState(d, references.value)] as const)),
)
const gap = computed(() =>
  deliveryGaps(
    checked.value.map((d) => d.file),
    expected,
  ),
)
const missing = computed(() =>
  [
    gap.value.alignment ? 'BAM / CRAM' : '',
    gap.value.variants ? 'VCF / BCF' : '',
    gap.value.noReads ? 'FASTQ' : '',
  ]
    .filter(Boolean)
    .join(' · '),
)
const manifest = ref<Record<string, string>>({})
const pasted = ref('')
const batch = computed(() =>
  parseManifest(
    pasted.value,
    selected.value,
    new Set(checked.value.filter((d) => d.file.exists && !manifest.value[d.file.id]).map((d) => d.file.id)),
  ),
)
function editDigest(id: string, event: Event) {
  manifest.value[id] = (event.target as HTMLInputElement).value
}
const controller = new AbortController()
const get = <T,>(url: string) => request<T>('GET', url, undefined, controller.signal)

async function load() {
  loading.value = true
  failed.value = false
  chosen.value = []
  filter.value = ''
  files.value = []
  try {
    const pageSize = 200
    const list: FileRecord[] = []
    for (let p = 1; ; p++) {
      const page = await get<{ items: FileRecord[]; total: number }>(
        '/api/v1/files?page=' + p + '&page_size=' + pageSize,
      )
      list.push(...page.items)
      if (!page.items.length || list.length >= page.total) break
    }
    files.value = Array.from(new Map(list.map((f) => [f.id, f])).values())
  } catch {
    failed.value = true
  } finally {
    loading.value = false
  }
}
onMounted(load)
watch(chosen, () => {
  jobError.value = false
  checked.value = []
  missed.value = 0
  manifest.value = {}
  pasted.value = ''
  outcomes.value = {}
})
async function check() {
  jobError.value = false
  checking.value = true
  checked.value = []
  missed.value = 0
  outcomes.value = {}
  const results: FileDetail[] = []
  try {
    references.value = new Set(
      (await get<ReferenceRecord[]>('/api/v1/references'))
        .filter((r) => r.validation_status === 'verified')
        .map((r) => r.id),
    )
  } catch {
    references.value = null
  }
  for (const file of selected.value) {
    if (controller.signal.aborted) break
    try {
      const data = await get<FileDetail>('/api/v1/files/' + encodeURIComponent(file.id))
      if (data.file.id === file.id) results.push(data)
      else missed.value++
    } catch {
      missed.value++
    }
  }
  checked.value = results
  checking.value = false
}

type Kind = 'sha256' | 'quickcheck'
type Outcome = { sha256?: string; quickcheck?: boolean }
const outcomes = ref<Record<string, Outcome>>({})
const pending = ref<{ id: string; kind: Kind } | null>(null)
const busy = computed(() => checking.value || pending.value !== null)
const job = shallowRef<Job | null>(null)
const jobError = ref(false)
let timer: number | undefined
onBeforeUnmount(() => {
  controller.abort()
  window.clearTimeout(timer)
})

async function track(current: Job, id: string, kind: Kind) {
  if (controller.signal.aborted) return
  job.value = current
  if (!['completed', 'failed', 'cancelled', 'interrupted'].includes(current.state)) {
    timer = window.setTimeout(async () => {
      try {
        await track(await get<Job>('/api/v1/jobs/' + encodeURIComponent(current.id)), id, kind)
      } catch {
        jobError.value = true
        pending.value = null
      }
    }, 1800)
    return
  }
  const value = inspectJob(current, id, kind)
  if (value === null) jobError.value = true
  else outcomes.value[id] = { ...outcomes.value[id], [kind]: value }
  pending.value = null
}
async function start(id: string, kind: Kind) {
  if (busy.value) return
  pending.value = { id, kind }
  jobError.value = false
  job.value = null
  outcomes.value[id] = { ...outcomes.value[id], [kind]: undefined }
  try {
    await track(
      await api.post<Job>('/api/v1/jobs', { kind, file_id: id, client_request_id: requestId() }),
      id,
      kind,
    )
  } catch {
    jobError.value = true
    pending.value = null
  }
}
function hashState(id: string) {
  return digestState(
    batch.value.values.get(id) ?? manifest.value[id] ?? '',
    outcomes.value[id]?.sha256 ?? null,
  )
}
function packable(file: FileRecord) {
  const state = hashState(file.id)
  return (
    file.exists &&
    file.byte_size > 0 &&
    !file.extension_mismatch &&
    /^[a-zA-Z0-9_-]{1,128}$/.test(file.id) &&
    (state === 'empty' || state === 'match') &&
    !busy.value
  )
}
const digestCopy = computed(() => ({
  empty: l('可粘贴交付方提供的 SHA-256', 'Paste the supplier’s SHA-256 if available'),
  pending: l('待计算文件 SHA-256', 'File digest pending'),
  invalid: l('应为 64 位十六进制值', 'Expected 64 hexadecimal characters'),
  match: l('与提供值一致', 'Matches supplied digest'),
  mismatch: l('不一致，请暂停使用并核对交付原件', 'Mismatch. Check the original delivery before use.'),
}))
const indexes = computed(() => ({
  unknown: l('未检查', 'Not checked'),
  na: l('无需或不支持直接索引', 'Not needed or not directly indexable'),
  missing: l('未找到同目录索引', 'No adjacent index'),
  candidate: l('发现索引，未验证', 'Index found, unchecked'),
  recompress: l('索引前需转 BGZF', 'Convert to BGZF before indexing'),
}))
const refs = computed(() => ({
  na: l('未评估参考', 'Reference not assessed'),
  unknown: l('参考待核对', 'Reference unconfirmed'),
  exact: l('已有全序列 MD5 匹配记录', 'Recorded full sequence MD5 match'),
  multiple: l('多个参考匹配，待选择', 'Multiple matches, choose one'),
  mismatch: l('已选参考不匹配', 'Selected reference mismatch'),
}))
</script>

<template>
  <section class="delivery stack">
    <div class="card stack">
      <div class="row wrap">
        <span class="seal"><ClipboardCheck :size="23" /></span>
        <h2>{{ l('测序交付验收', 'Delivery check') }}</h2>
        <span class="spacer" />
        <RouterLink class="btn sm" to="/files?import=1"
          ><FolderPlus :size="15" />{{ l('登记文件', 'Register files') }}</RouterLink
        >
        <button
          class="btn sm ghost"
          :aria-label="l('重新加载文件并清空选择', 'Reload files and clear selection')"
          :disabled="busy || loading"
          @click="load"
        >
          <RefreshCw :size="15" />
        </button>
      </div>
      <div class="picker">
        <div class="stack">
          <label class="search row"
            ><Search :size="16" /><input
              v-model="filter"
              type="search"
              autocomplete="off"
              :placeholder="l('按文件名或格式查找', 'Find by filename or format')"
              :aria-label="l('搜索登记文件', 'Search registered files')"
          /></label>
          <div class="choices">
            <p v-if="loading">{{ l('正在读取文件库…', 'Reading library…') }}</p>
            <p v-else-if="failed" role="alert">
              {{ l('文件库读取失败，请重新加载。', 'Library unavailable. Try reloading.') }}
            </p>
            <p v-else-if="!files.length">
              {{
                l('请先登记测序机构交付的原文件。', 'Register the original files from your provider first.')
              }}
            </p>
            <p v-else-if="!visible.length">{{ l('没有匹配的文件', 'No matching files') }}</p>
            <label
              v-for="file in visible"
              :key="file.id"
              class="choice"
              :class="{ active: chosen.includes(file.id) }"
            >
              <input type="checkbox" v-model="chosen" :value="file.id" :disabled="busy" />
              <span class="name">{{ file.display_name }}</span>
              <FormatTag :format="file.format" />
              <small>{{ bytes(file.byte_size) }}</small>
            </label>
          </div>
        </div>
        <div class="scope stack">
          <strong>{{ l('这批文件应包含什么？', 'What did you order?') }}</strong>
          <p>
            {{
              l(
                '只勾选约定交付的类型。留空时仅检查所选文件。',
                'Choose only promised formats. Leave empty to inspect individual files.',
              )
            }}
          </p>
          <label
            ><input type="checkbox" v-model="expected.alignment" /> {{ l('比对文件', 'Alignments') }} · BAM /
            CRAM</label
          >
          <label
            ><input type="checkbox" v-model="expected.variants" /> {{ l('变异文件', 'Variants') }} · VCF /
            BCF</label
          >
          <label
            ><input type="checkbox" v-model="expected.paired" /> {{ l('双端读段', 'Paired reads') }} · FASTQ
            R1 + R2</label
          >
          <div class="row wrap">
            <button class="btn primary" :disabled="busy || !chosen.length" @click="check">
              {{ checking ? l('检查中…', 'Checking…') : l('检查所选文件', 'Check selected') }}
            </button>
            <span class="small"
              >{{ chosen.length }} {{ l('项', 'selected') }} ·
              {{ bytes(selected.reduce((n, f) => n + f.byte_size, 0)) }}</span
            >
            <button v-if="chosen.length" class="btn sm ghost" :disabled="busy" @click="chosen = []">
              {{ l('清空', 'Clear') }}
            </button>
          </div>
        </div>
      </div>
      <p>
        {{
          l(
            '检查文件路径和同目录索引。格式、大小、参考匹配取自登记记录。快速检查和全文哈希需单独启动。',
            'Checks paths and adjacent indexes. Format, size and reference matches come from records. Quick checks and hashing run only on request.',
          )
        }}
      </p>
    </div>
    <div role="status" class="stack" v-if="missed || checked.length || jobError">
      <strong v-if="missed" class="warn"
        >{{ missed }}
        {{
          l('项无法读取详情，请重新检查。清单可能不完整。', 'unavailable. Retry to complete the inventory.')
        }}</strong
      >
      <p v-if="jobError" class="warn">
        {{ l('未取得有效检查结果，请查看任务状态。', 'No usable result. Check the task status.') }}
      </p>
      <div v-if="checked.length" class="summary stack">
        <div class="row wrap">
          <strong
            >{{ l('找到源路径', 'Paths found') }} {{ checked.filter((d) => d.file.exists).length }} /
            {{ checked.length }}</strong
          >
          <span v-if="missing" class="tag warn">{{ l('未找到', 'Not found') }} · {{ missing }}</span>
          <span v-if="gap.paired || expected.paired" class="tag"
            >{{ gap.paired }} {{ l('组 R1 / R2', 'R1 / R2 sets') }}</span
          >
          <span v-if="expected.paired && gap.incomplete" class="tag warn"
            >{{ gap.incomplete }} {{ l('组缺少另一端', 'missing mates') }}</span
          >
          <span v-if="expected.paired && gap.ambiguous" class="tag warn"
            >{{ gap.ambiguous }} {{ l('项需人工配对', 'require manual pairing') }}</span
          >
          <span class="spacer" />
          <RouterLink to="/jobs">{{ l('查看或取消任务', 'View or cancel tasks') }}</RouterLink>
        </div>
        <p v-if="expected.paired || gap.paired">
          {{
            l(
              '仅按同目录、同名前缀与分块的 R1 / R2 标记配对，无法确认样本身份或读段同步。',
              'Pairing uses directory, filename stem, chunk and R1 / R2 tags only. Sample identity and read order are unchecked.',
            )
          }}
        </p>
        <p>
          {{
            l(
              '快速检查仅筛查文件结构。SHA-256 会完整读取文件，可能耗时较长。离开本页任务会继续，粘贴的校验值不会保存。',
              'Quick checks screen file structure only. SHA-256 reads the entire file and may take time. Tasks continue after leaving. Pasted digests are not saved.',
            )
          }}
        </p>
      </div>
    </div>
    <details v-if="checked.length" class="card">
      <summary>{{ l('批量粘贴 SHA-256 清单', 'Paste a SHA-256 manifest') }}</summary>
      <div class="stack batch">
        <p>
          {{
            l(
              '粘贴 sha256sum 输出，仅按已选文件名精确填入空白项。跳过路径、重名、重复和非法行。清单只在本页使用，仍需手动启动计算。',
              'Paste sha256sum output. Only blank fields for exact selected filenames are filled. Paths, ambiguous names, duplicates and invalid lines are ignored. The list stays on this page. Start hashing separately.',
            )
          }}
        </p>
        <textarea
          v-model="pasted"
          class="input"
          rows="4"
          spellcheck="false"
          autocomplete="off"
          autocorrect="off"
          autocapitalize="off"
          :aria-label="l('粘贴 SHA-256 清单', 'Paste SHA-256 list')"
          :placeholder="l('64 位十六进制值  文件名', '64 hex digits  filename')"
        />
        <div class="row wrap">
          <small role="status"
            >{{ l('填入', 'Filled') }} {{ batch.values.size }} · {{ l('跳过行数', 'Lines skipped') }}
            {{ batch.rejected }}</small
          >
          <button class="btn sm" :disabled="!pasted" @click="pasted = ''">
            {{ l('清空清单', 'Clear list') }}
          </button>
        </div>
      </div>
    </details>
    <article v-for="d in checked" :key="d.file.id" class="card stack">
      <div class="row wrap">
        <FormatTag :format="d.file.format" /><strong class="name">{{ d.file.display_name }}</strong>
        <span class="spacer" /><small>{{ bytes(d.file.byte_size) }}</small>
        <RouterLink to="/files">{{ l('文件管理', 'Manage files') }}</RouterLink>
      </div>
      <p v-if="!d.file.exists" class="warn">
        {{
          l(
            '找不到源路径，请检查硬盘或 NAS 挂载并重新登记。',
            'Source unavailable. Check the drive or NAS mount and register again.',
          )
        }}
      </p>
      <template v-else>
        <div class="row wrap">
          <span v-if="d.file.extension_mismatch" class="tag warn">{{
            l('扩展名与内容不符', 'Extension mismatch')
          }}</span>
          <span v-if="!d.file.byte_size" class="tag warn">{{
            l('登记大小为零', 'Recorded size is zero')
          }}</span>
          <span class="tag" :class="['missing', 'recompress'].includes(indexState(d)) ? 'warn' : 'gray'">{{
            indexes[indexState(d)]
          }}</span>
          <span
            v-if="isAlignment(d.file.format)"
            class="tag"
            :class="refChecks.get(d.file.id) === 'exact' ? 'ok' : 'warn'"
            >{{ refs[refChecks.get(d.file.id) ?? 'unknown'] }}</span
          >
          <RouterLink v-if="isAlignment(d.file.format)" to="/references">{{
            l('核对参考', 'Review references')
          }}</RouterLink>
        </div>
        <div class="row wrap">
          <button
            v-if="isAlignment(d.file.format)"
            class="btn sm"
            :disabled="busy"
            @click="start(d.file.id, 'quickcheck')"
          >
            {{ l('快速检查', 'Run quick check') }}
          </button>
          <span
            v-if="outcomes[d.file.id]?.quickcheck !== undefined"
            class="tag"
            :class="outcomes[d.file.id].quickcheck ? 'ok' : 'err'"
            >{{
              outcomes[d.file.id].quickcheck
                ? l('快速检查通过', 'Quick check passed')
                : l('快速检查失败', 'Quick check failed')
            }}</span
          >
          <small v-else-if="isAlignment(d.file.format)">{{
            l('本次未获得快速检查结果', 'No quick check result this session')
          }}</small>
          <button class="btn sm" :disabled="busy" @click="start(d.file.id, 'sha256')">
            <ShieldCheck :size="15" />{{ l('计算 SHA-256', 'Calculate SHA-256') }}
          </button>
          <template v-if="pending?.id === d.file.id">
            <small>{{ pending.kind === 'sha256' ? 'SHA-256' : 'Quickcheck' }}</small
            ><JobState v-if="job" :state="job.state" /><JobProgress v-if="job" :job="job" />
          </template>
        </div>
        <code v-if="outcomes[d.file.id]?.sha256">{{ outcomes[d.file.id].sha256 }}</code>
        <div class="row wrap">
          <input
            class="input hash"
            :value="batch.values.get(d.file.id) ?? manifest[d.file.id] ?? ''"
            :readonly="batch.values.has(d.file.id)"
            @input="editDigest(d.file.id, $event)"
            autocomplete="off"
            spellcheck="false"
            :aria-label="d.file.display_name + ' SHA-256'"
            :placeholder="l('交付方 SHA-256（可选）', 'Supplier’s SHA-256 (optional)')"
          />
          <span v-if="batch.values.has(d.file.id)" class="tag">{{ l('来自清单', 'From list') }}</span>
          <small aria-live="polite" :class="hashState(d.file.id)">{{
            digestCopy[hashState(d.file.id)]
          }}</small>
        </div>
        <div v-if="d.file.format === 'fastq' || d.file.format === 'fastq_gz'" class="row wrap packing-link">
          <RouterLink
            v-if="packable(d.file)"
            class="btn sm"
            :to="{ path: '/convert', query: { kind: 'reads_pack', file: d.file.id } }"
          >
            <FileArchive :size="15" aria-hidden="true" />{{ l('打开 FASTQ 打包', 'Open FASTQ packing') }}
          </RouterLink>
          <small v-if="packable(d.file)">{{
            hashState(d.file.id) === 'match'
              ? l(
                  '仅预选此文件，下一页确认读段类型和输出。',
                  'Only this file is preselected. Review the layout and output next.',
                )
              : l(
                  '未核对交付方校验值。仅预选此文件，不会自动运行。',
                  'Supplier checksum not verified. Only preselects this file, without starting a task.',
                )
          }}</small>
          <small v-else-if="!busy" class="warn">{{
            l(
              '请先检查文件登记和校验值，再进行打包。',
              'Check registration and the supplied checksum before packing.',
            )
          }}</small>
        </div>
      </template>
    </article>
  </section>
</template>

<style scoped>
.packing-link {
  border-top: 1px solid var(--border);
  padding-top: 12px;
}
.packing-link small {
  flex: 1 1 200px;
}
summary {
  cursor: pointer;
  font-weight: 600;
}
.batch {
  margin-top: 12px;
}
.batch textarea {
  font-family: var(--mono);
  resize: vertical;
  min-height: 92px;
  width: 100%;
}
.delivery,
.picker,
.picker > * {
  min-width: 0;
}
h2,
p {
  margin: 0;
}
h2 {
  font-size: 1.12rem;
}
p,
small {
  color: var(--text-2);
  line-height: 1.55;
  font-size: 0.83rem;
}
.seal {
  display: grid;
  place-items: center;
  width: 42px;
  height: 42px;
  border-radius: 14px;
  background: var(--primary-soft);
  color: var(--primary);
}
.picker {
  display: grid;
  grid-template-columns: 1.12fr 1fr;
  gap: 18px;
}
.search {
  border: 1px solid var(--border);
  border-radius: 11px;
  padding: 10px;
  color: var(--text-2);
}
.search:focus-within {
  outline: 2px solid var(--primary);
}
.search input {
  min-width: 0;
  flex: 1;
  border: 0;
  outline: none;
  background: transparent;
  color: var(--text);
  font: inherit;
}
.choices {
  max-height: 208px;
  overflow: auto;
}
.choice {
  display: grid;
  align-items: center;
  gap: 9px;
  grid-template-columns: auto minmax(0, 1fr) auto auto;
  padding: 10px 8px;
  border-radius: 10px;
}
.choice:hover {
  background: var(--card-2);
}
.choice.active {
  background: var(--primary-soft);
}
label {
  cursor: pointer;
  font-size: 0.9rem;
}
input[type='checkbox'] {
  accent-color: var(--primary);
  width: 16px;
  height: 16px;
  vertical-align: middle;
}
.name,
code {
  overflow-wrap: anywhere;
  min-width: 0;
}
.hash {
  flex: 1 1 245px;
  min-width: 0;
}
.scope,
.summary {
  padding: 16px;
  border-radius: 14px;
  background: var(--card-2);
  border: 1px solid var(--border);
}
.summary {
  background: linear-gradient(115deg, var(--primary-soft), var(--card));
}
.warn:not(.tag),
.invalid,
.mismatch {
  color: var(--danger);
}
.match {
  color: var(--success);
}
a {
  font-size: 0.87rem;
}
.delivery {
  container-type: inline-size;
}
@container (max-width:700px) {
  .picker {
    grid-template-columns: 1fr;
  }
  .choice {
    grid-template-columns: auto minmax(0, 1fr) auto;
  }
  .choice small {
    grid-column: 2/-1;
  }
  .scope {
    padding: 12px;
  }
}
</style>
