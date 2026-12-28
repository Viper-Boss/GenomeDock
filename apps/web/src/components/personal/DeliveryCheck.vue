<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, reactive, ref, shallowRef, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import {
  ArrowRight,
  CornerUpLeft,
  FolderArchive,
  Files,
  ClipboardCheck,
  FileArchive,
  FolderPlus,
  Search,
  RefreshCw,
  ShieldCheck,
} from 'lucide-vue-next'
import { request } from '../../api/client'
import type { FileDetail, FileRecord, ReferenceRecord } from '../../api/types'
import { bytes } from '../../utils/format'
import FormatTag from '../FormatTag.vue'
import JobProgress from '../JobProgress.vue'
import JobState from '../JobState.vue'
import { deliveryGaps, digestState, indexState, isAlignment, referenceState, verifiedMates } from './delivery'
import DeliveryLedger from './DeliveryLedger.vue'
import DeliveryComparison from './DeliveryComparison.vue'
import DeliveryReport from './DeliveryReport.vue'
import { deliverySummary } from './deliveryReport'
import DeliveryManifestInput from './DeliveryManifestInput.vue'
import {
  countManifestIssues,
  reconcileManifest,
  type ManifestDecision,
  type ManifestError,
} from './deliveryManifest'
import { useDeliveryRecheck, type Outcome } from './deliveryRecheck'
import { useDeliveryQueue } from './deliveryQueue'
import { checkable, sameSource, manifestReasons, type DeliveryRow } from './deliveryReview'

const { locale } = useI18n()
const l = (zh: string, en: string) => (locale.value === 'en' ? en : zh)
const files = shallowRef<FileRecord[]>([])
const chosen = ref<string[]>([])
const filter = ref('')
const shown = ref<string | null>(null)
const duplicates = computed(() => {
  const groups = new Map<string, string[]>()
  for (const file of files.value) {
    const ids = groups.get(file.display_name) ?? []
    ids.push(file.id)
    groups.set(file.display_name, ids)
  }
  const labels = new Map<string, string>()
  for (const ids of groups.values()) {
    if (ids.length > 1)
      ids.forEach((id, i) => labels.set(id, l('同名 ', 'Copy ') + (i + 1) + '/' + ids.length))
  }
  return labels
})
watch(filter, () => {
  shown.value = null
})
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
const stale = ref(new Set<string>())
const inspected = ref(false)
const missedRows = computed(() => selected.value.filter((f) => !detailsById.value.has(f.id)))
const missed = computed(() => (checking.value || !inspected.value ? 0 : missedRows.value.length))
const refChecks = computed(
  () => new Map(checked.value.map((d) => [d.file.id, referenceState(d, references.value)] as const)),
)
const gap = computed(() =>
  deliveryGaps(
    checked.value.map((d) => (stale.value.has(d.file.id) ? { ...d.file, exists: false } : d.file)),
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
const manual = ref<Record<string, string>>(Object.create(null))
const manifestText = ref('')
const readError = ref<ManifestError | null>(null)
const importing = ref(false)
const ledgerLock = ref(false)
const revision = ref(0)
const detailsById = computed(() => new Map(checked.value.map((d) => [d.file.id, d.file])))
const numbers = computed(() => new Map(selected.value.map((f, i) => [f.id, i + 1])))
const batch = computed(() =>
  reconcileManifest(
    manifestText.value,
    selected.value,
    new Set(
      checked.value.filter((d) => checkable(d.file) && !stale.value.has(d.file.id)).map((d) => d.file.id),
    ),
    manual.value,
  ),
)
const manifestError = computed(() => readError.value ?? batch.value.error)
const reasons = computed(() => manifestReasons(l))
const covered = computed(() => batch.value.rows.length > 0)
// A rejected path can match a display name literally. A group of duplicate
// lines may also have several possible owners. Only the parser's unambiguous
// safe associations can be used in either direction.
const filesByLine = computed(() => {
  const links = new Map<number, number>()
  for (const { id, reason, line } of batch.value.rows) {
    if (!id || reason === 'unsafe') continue
    const number = numbers.value.get(id)
    if (number) links.set(line, number)
  }
  return links
})
function reviewDecision(id: string, number: number): ManifestDecision {
  const decision = batch.value.decisions.get(id)!
  // All lines in a group share one exact display name and the same owner.
  if (!decision.lines.length || filesByLine.value.get(decision.lines[0]) === number) return decision
  return { reason: decision.reason === 'unsafe' ? 'unsafe' : 'ambiguous', blocked: true, lines: [] }
}
const rows = computed<DeliveryRow[]>(() =>
  selected.value.map((entry, i) => {
    const file = detailsById.value.get(entry.id) ?? entry
    const decision = reviewDecision(entry.id, i + 1)
    const expected = batch.value.values.get(entry.id) ?? manual.value[entry.id] ?? ''
    const status =
      manifestError.value || decision.blocked || importing.value
        ? 'blocked'
        : digestState(expected, outcomes.value[entry.id]?.sha256 ?? null)
    return { file, number: i + 1, duplicate: duplicates.value.get(file.id), decision, expected, status }
  }),
)
const rowsById = computed(() => new Map(rows.value.map((row) => [row.file.id, row])))
const summary = computed(() => deliverySummary(rows.value, batch.value))
const mates = computed(() => {
  const matches = new Map<string, string>()
  for (const row of rows.value) {
    if (row.status === 'match') matches.set(row.file.id, row.expected)
  }
  return verifiedMates(
    rows.value.map((row) => row.file),
    matches,
  )
})
function updateManifest(text: string, problem: ManifestError | null, reading: boolean) {
  if (ledgerLock.value || singleBusy.value) return
  manifestText.value = text
  readError.value = problem
  importing.value = reading
  revision.value++
}
function clearReview() {
  stale.value.clear()
  manual.value = Object.create(null)
  manifestText.value = ''
  readError.value = null
  importing.value = false
  outcomes.value = Object.create(null)
  shown.value = null
  resetSingle()
  revision.value++
}
function editDigest(id: string, event: Event) {
  if (busy.value || batch.value.values.has(id)) return
  manual.value[id] = (event.target as HTMLInputElement).value
  revision.value++
}
function receive(id: string, actual: string, task: string) {
  outcomes.value[id] = { ...outcomes.value[id], sha256: actual, sha256Task: task }
}
function markStale(id: string) {
  stale.value.add(id)
  delete outcomes.value[id]
}
function invalidateMeasurement(id: string) {
  markStale(id)
  // A settled batch no longer describes this selection. Keep the ledger's
  // own failure notice intact when it detects a change mid-batch.
  revision.value++
}
// Keep navigation local to this review. A line number or a filtered row index
// is never a file number. Keep the actual button so two issues for the same
// file have distinct return positions, without putting anything in the URL.
const workspace = ref<HTMLElement>()
const origin = shallowRef<{ number: number; button: HTMLButtonElement; target: HTMLElement } | null>(null)
function forgetOrigin() {
  const focus = document.activeElement
  if (focus?.matches('button.back') && origin.value?.target.contains(focus))
    origin.value.target.focus({ preventScroll: true })
  origin.value = null
}
async function jump(number: number, from: EventTarget | null) {
  if (!(from instanceof HTMLButtonElement) || from.disabled || !workspace.value?.contains(from)) return
  if (rows.value[number - 1]?.number !== number) return
  const target = workspace.value.querySelector<HTMLElement>('#delivery-file-' + number)
  if (!target) return
  const point = { number, button: from, target }
  origin.value = point
  await nextTick()
  if (origin.value !== point || !target.isConnected) return
  target.focus({ preventScroll: true })
  target.scrollIntoView?.({ block: 'start' })
}
async function back() {
  const button = origin.value?.button
  origin.value = null
  await nextTick()
  if (!button?.isConnected || button.disabled || !workspace.value?.contains(button)) return
  button.focus()
  button.scrollIntoView?.({ block: 'nearest' })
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
  checked.value = []
  inspected.value = false
  clearReview()
})
async function check() {
  if (busy.value || !chosen.value.length) return
  checking.value = true
  checked.value = []
  inspected.value = false
  clearReview()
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
      if (
        data.file.id === file.id &&
        data.file.display_name === file.display_name &&
        data.file.path === file.path
      )
        results.push(data)
    } catch {
      // Missing details stay visible in the review, without server errors.
      continue
    }
  }
  checked.value = results
  inspected.value = true
  checking.value = false
}

type Kind = 'sha256' | 'quickcheck'
const outcomes = ref<Record<string, Outcome>>(Object.create(null))
const pending = ref<{ id: string; kind: Kind } | null>(null)
const {
  state: singleState,
  job,
  runSingle,
  reset: resetSingle,
} = useDeliveryQueue({
  async valid(id, signal) {
    const file = detailsById.value.get(id)
    if (!file || pending.value?.id !== id) return false
    const detail = await request<FileDetail>(
      'GET',
      '/api/v1/files/' + encodeURIComponent(id),
      undefined,
      signal,
    )
    return !signal.aborted && sameSource(file, detail.file) && sameSource(file, detailsById.value.get(id))
  },
  result(id, actual) {
    if (job.value) receive(id, actual, job.value.id)
  },
  singleResult(id, kind, value) {
    outcomes.value[id] = { ...outcomes.value[id], [kind]: value, [kind + 'Task']: job.value?.id }
  },
})
const jobError = computed(() => !['idle', 'running', 'completed', 'stopping'].includes(singleState.value))
const uncertain = computed(() => singleState.value === 'uncertain')
const singleBusy = computed(() => checking.value || pending.value !== null || uncertain.value)
const busy = computed(() => singleBusy.value || importing.value || ledgerLock.value)
const { pending: refreshing, connected } = useDeliveryRecheck(
  outcomes,
  detailsById,
  busy,
  invalidateMeasurement,
)
const reviewPaused = computed(
  () => busy.value || !connected.value || refreshing.value || !!manifestError.value,
)
watch([rows, revision, busy, refreshing, connected, locale], forgetOrigin)
function lockLedger(locked: boolean) {
  ledgerLock.value = locked
  if (locked && !singleBusy.value) resetSingle()
}
onBeforeUnmount(() => controller.abort())

async function start(id: string, kind: Kind) {
  const file = detailsById.value.get(id)
  if (busy.value || !file || !checkable(file) || stale.value.has(id)) return
  revision.value++
  pending.value = { id, kind }
  outcomes.value[id] = { ...outcomes.value[id], [kind]: undefined, [kind + 'Task']: undefined }
  await runSingle(id, kind)
  if (singleState.value === 'changed' || singleState.value === 'conflict') markStale(id)
  pending.value = null
}
function hashState(id: string) {
  return digestState(rowsById.value.get(id)?.expected ?? '', outcomes.value[id]?.sha256 ?? null)
}
function packable(file: FileRecord) {
  const state = rowsById.value.get(file.id)?.status
  return (
    file.byte_size > 0 &&
    !file.extension_mismatch &&
    ((!covered.value && state === 'empty') || state === 'match') &&
    !busy.value &&
    !refreshing.value &&
    connected.value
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
  <section ref="workspace" class="delivery stack">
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
      <nav
        v-if="!chosen.length && !filter.trim() && !loading"
        class="archive-options"
        data-test="archive-options"
        :aria-label="l('按文件类型选择归档方式', 'Archive by input type')"
      >
        <RouterLink
          class="archive-link instrument"
          to="/convert?kind=instrument_zip"
          data-test="delivery-instrument"
        >
          <span class="symbol"><FolderArchive :size="21" aria-hidden="true" /></span>
          <span class="archive-copy">
            <strong>{{ l('打包仪器目录', 'Archive an instrument folder') }}</strong>
            <small>{{
              l(
                'BCL、POD5 等 7 种格式按相对路径存入 ZIP，可附参考指纹。',
                'Keep relative paths in ZIP for seven formats including BCL and POD5. Optional reference fingerprint.',
              )
            }}</small>
          </span>
          <ArrowRight :size="17" aria-hidden="true" />
        </RouterLink>
        <RouterLink class="archive-link" to="/convert?kind=reads_pack" data-test="delivery-reads">
          <span class="symbol"><Files :size="21" aria-hidden="true" /></span>
          <span class="archive-copy">
            <strong>{{ l('压缩 FASTQ 读段', 'Pack FASTQ reads') }}</strong>
            <small>{{
              l(
                '单端或双端可原样存入 ZIP。短读段也可选参考生成 CRAM。',
                'Store single or paired reads in ZIP. For short reads, choose a reference to create CRAM.',
              )
            }}</small>
          </span>
          <ArrowRight :size="17" aria-hidden="true" />
        </RouterLink>
      </nav>
      <div class="picker">
        <div class="stack">
          <label class="search row"
            ><Search :size="16" /><input
              v-model="filter"
              :disabled="busy"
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
            <div v-for="file in visible" :key="file.id" class="pick-file">
              <label class="choice" :class="{ active: chosen.includes(file.id) }">
                <input type="checkbox" v-model="chosen" :value="file.id" :disabled="busy" />
                <bdi class="name">{{ file.display_name }}</bdi>
                <FormatTag :format="file.format" />
                <small>{{ bytes(file.byte_size) }}</small>
              </label>
              <div v-if="duplicates.has(file.id)" class="same-name">
                <div class="row wrap">
                  <small>{{ duplicates.get(file.id) }}</small>
                  <button
                    class="btn sm ghost"
                    data-test="delivery-path"
                    :aria-expanded="shown === file.id"
                    :disabled="busy"
                    @click="shown = shown === file.id ? null : file.id"
                  >
                    {{ shown === file.id ? l('隐藏路径', 'Hide path') : l('核对路径', 'Check path') }}
                  </button>
                </div>
                <bdi v-if="shown === file.id" class="name">{{ file.path }}</bdi>
              </div>
            </div>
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
            ><input type="checkbox" v-model="expected.alignment" :disabled="busy" />
            {{ l('比对文件', 'Alignments') }} · BAM / CRAM</label
          >
          <label
            ><input type="checkbox" v-model="expected.variants" :disabled="busy" />
            {{ l('变异文件', 'Variants') }} · VCF / BCF</label
          >
          <label
            ><input type="checkbox" v-model="expected.paired" :disabled="busy" />
            {{ l('双端读段', 'Paired reads') }} · FASTQ R1 + R2</label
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
      <ul v-if="missed" class="missed" data-test="delivery-missed">
        <li v-for="f in missedRows" :key="f.id" :id="'delivery-file-' + numbers.get(f.id)" tabindex="-1">
          <span class="num ordinal">#{{ numbers.get(f.id) }}</span>
          <bdi>{{ f.display_name }}</bdi>
          <small v-if="duplicates.has(f.id)">{{ duplicates.get(f.id) }}</small>
          <button
            v-if="origin && origin.number === numbers.get(f.id)"
            type="button"
            class="btn sm back"
            data-test="delivery-return"
            @click="back"
          >
            <CornerUpLeft :size="15" aria-hidden="true" />{{ l('返回原位置', 'Back to list') }}
          </button>
        </li>
      </ul>
      <p v-if="jobError && singleState !== 'changed' && singleState !== 'conflict'" class="warn" role="alert">
        {{
          uncertain
            ? l('状态不明。重试前请到任务中心核实。', 'Task status unknown. Check Tasks before retrying.')
            : l('未取得有效检查结果，请查看任务状态。', 'No usable result. Check the task status.')
        }}
        <button v-if="uncertain" data-test="delivery-single-unlock" class="btn sm" @click="resetSingle">
          {{ l('已核实任务状态', 'I checked the task status') }}
        </button>
      </p>
      <div v-if="checked.length" class="summary stack">
        <div class="row wrap">
          <strong
            >{{ l('找到源路径', 'Paths found') }}
            {{ checked.filter((d) => d.file.exists && !stale.has(d.file.id)).length }} /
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
          <RouterLink :to="job && (pending || jobError) ? { path: '/jobs', query: { id: job.id } } : '/jobs'">
            {{ l('查看或取消任务', 'View or cancel tasks')
            }}<template v-if="job && (pending || jobError)"> #{{ job.id.slice(0, 8) }}</template>
          </RouterLink>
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
              '快速检查仅筛查文件结构。SHA-256 会完整读取文件，可能耗时较长。离开本页会停止后续提交，已提交的任务将继续运行。',
              'Quick checks screen file structure only. SHA-256 reads the entire file and may take time. Leaving stops further submissions. Submitted tasks continue.',
            )
          }}
        </p>
      </div>
    </div>
    <p v-if="inspected && !busy && (!connected || refreshing)" role="status" data-test="delivery-refreshing">
      {{
        !connected
          ? l(
              '同步中断，重新连接后会核对已检查文件的登记。',
              'Updates paused. Checked files will be reviewed on reconnection.',
            )
          : l('正在确认已检查文件的登记状态…', 'Refreshing checked file records…')
      }}
    </p>
    <DeliveryLedger
      v-if="checked.length || missed"
      :rows="rows"
      :revision="revision"
      :disabled="singleBusy || importing"
      :issues="countManifestIssues(batch)"
      :error="!!manifestError"
      @result="receive"
      @stale="markStale"
      @lock="lockLedger"
      @jump="jump"
    >
      <DeliveryManifestInput
        :locked="singleBusy || ledgerLock"
        :report="batch"
        :files-by-line="filesByLine"
        @update="updateManifest"
        @jump="jump"
        @leave="forgetOrigin"
      >
        <DeliveryComparison
          :summary="summary"
          :has-list="covered"
          :paused="reviewPaused"
          @jump="jump"
          @leave="forgetOrigin"
        />
      </DeliveryManifestInput>
      <template #report>
        <DeliveryReport
          :rows="rows"
          :summary="summary"
          :outcomes="outcomes"
          :revision="revision"
          :disabled="reviewPaused"
          @stale="invalidateMeasurement"
          @jump="jump"
          @leave="forgetOrigin"
        />
      </template>
    </DeliveryLedger>
    <article
      v-for="d in checked"
      :key="d.file.id"
      class="card stack"
      :id="'delivery-file-' + numbers.get(d.file.id)"
      tabindex="-1"
    >
      <button
        v-if="origin && origin.number === numbers.get(d.file.id)"
        type="button"
        class="btn sm back"
        data-test="delivery-return"
        @click="back"
      >
        <CornerUpLeft :size="15" aria-hidden="true" />{{ l('返回原位置', 'Back to list') }}
      </button>
      <div class="row wrap">
        <span class="num ordinal">#{{ numbers.get(d.file.id) }}</span
        ><FormatTag :format="d.file.format" /><strong class="name"
          ><bdi>{{ d.file.display_name }}</bdi></strong
        >
        <small v-if="duplicates.has(d.file.id)">{{ duplicates.get(d.file.id) }}</small>
        <span class="spacer" /><small>{{ bytes(d.file.byte_size) }}</small>
        <RouterLink to="/files">{{ l('文件管理', 'Manage files') }}</RouterLink>
      </div>
      <p v-if="stale.has(d.file.id)" class="warn" role="alert" data-test="delivery-stale">
        {{
          l(
            '文件状态已变化或无法确认。请核对原件和访问权限，再点「检查所选文件」。新版文件请用新路径登记。',
            'File status changed or could not be confirmed. Check the original and permissions, then inspect the selection again. Register a new version at a different path.',
          )
        }}
      </p>
      <p v-else-if="!d.file.exists" class="warn">
        {{
          l(
            '原件不可用或与登记时不同。请检查大小、修改时间、授权和磁盘挂载。',
            'Source unavailable. Check size, modified time, permissions and mounted drives.',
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
            :disabled="busy || !checkable(d.file)"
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
          <button class="btn sm" :disabled="busy || !checkable(d.file)" @click="start(d.file.id, 'sha256')">
            <ShieldCheck :size="15" />{{ l('计算 SHA-256', 'Calculate SHA-256') }}
          </button>
          <template v-if="pending?.id === d.file.id">
            <small>{{ pending.kind === 'sha256' ? 'SHA-256' : 'Quickcheck' }}</small
            ><JobState v-if="job" :state="job.state" /><JobProgress v-if="job" :job="job" />
          </template>
        </div>
        <div
          v-if="outcomes[d.file.id]?.sha256Task || outcomes[d.file.id]?.quickcheckTask"
          class="task-links row wrap"
        >
          <RouterLink
            v-if="outcomes[d.file.id].sha256Task"
            data-test="delivery-job"
            :to="{ path: '/jobs', query: { id: outcomes[d.file.id].sha256Task } }"
          >
            {{ l('校验任务', 'Checksum task') }} #{{ outcomes[d.file.id].sha256Task?.slice(0, 8) }}
          </RouterLink>
          <RouterLink
            v-if="outcomes[d.file.id].quickcheckTask"
            :to="{ path: '/jobs', query: { id: outcomes[d.file.id].quickcheckTask } }"
          >
            {{ l('快检任务', 'Quick check') }} #{{ outcomes[d.file.id].quickcheckTask?.slice(0, 8) }}
          </RouterLink>
        </div>
        <code v-if="outcomes[d.file.id]?.sha256">{{ outcomes[d.file.id].sha256 }}</code>
        <div class="row wrap">
          <input
            class="input hash"
            :value="rowsById.get(d.file.id)?.expected"
            :readonly="batch.values.has(d.file.id) || busy"
            :disabled="!checkable(d.file)"
            autocorrect="off"
            autocapitalize="off"
            @input="editDigest(d.file.id, $event)"
            autocomplete="off"
            spellcheck="false"
            :aria-label="d.file.display_name + ' SHA-256'"
            :placeholder="l('交付方 SHA-256（可选）', 'Supplier’s SHA-256 (optional)')"
          />
          <small
            v-if="!manifestError && !importing"
            aria-live="polite"
            :class="rowsById.get(d.file.id)?.status === 'blocked' ? 'warn' : hashState(d.file.id)"
          >
            <template v-if="batch.decisions.get(d.file.id)?.blocked && manual[d.file.id]"
              >{{ l('仅与手填值比较', 'Manual entry only') }} ·
            </template>
            <template v-if="!batch.decisions.get(d.file.id)?.blocked || manual[d.file.id]">{{
              digestCopy[hashState(d.file.id)]
            }}</template>
          </small>
        </div>
        <small
          v-if="covered && !manifestError && !importing"
          :class="{ warn: rowsById.get(d.file.id)?.decision.blocked }"
          data-test="delivery-source"
        >
          {{ reasons[rowsById.get(d.file.id)!.decision.reason] }}
          <template v-if="rowsById.get(d.file.id)?.decision.lines.length">
            · {{ l('行', 'Line') }} {{ rowsById.get(d.file.id)!.decision.lines.slice(0, 3).join(', ')
            }}<span v-if="rowsById.get(d.file.id)!.decision.lines.length > 3">…</span>
          </template>
        </small>
        <div v-if="!busy && connected && !refreshing && mates.has(d.file.id)" class="verified-pair">
          <div>
            <strong>{{ l('两端校验值均一致', 'Both checksums match') }}</strong>
            <p>
              R1 · <bdi>{{ d.file.display_name }}</bdi
              ><br />R2 · <bdi>{{ mates.get(d.file.id)?.display_name }}</bdi>
            </p>
            <p>
              {{
                l(
                  '根据文件名预选两端。下一页确认配对，再选 ZIP 或指定参考压缩为 CRAM。',
                  'File names suggest a pair. Check both reads before choosing ZIP or CRAM with a reference.',
                )
              }}
            </p>
          </div>
          <RouterLink
            class="btn primary sm"
            data-test="delivery-pack-pair"
            :to="{
              path: '/convert',
              query: { kind: 'reads_pack', file: d.file.id, mate: mates.get(d.file.id)?.id },
            }"
          >
            <FileArchive :size="15" aria-hidden="true" />{{
              l('一起打包 R1 和 R2', 'Pack R1 and R2 together')
            }}
          </RouterLink>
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
          <small v-else-if="!busy && !refreshing && connected" class="warn">{{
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
.archive-options {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 12px;
}
.archive-link {
  --accent: var(--primary);
  --tint: var(--primary-soft);
  display: grid;
  grid-template-columns: auto minmax(0, 1fr) auto;
  align-items: center;
  gap: 12px;
  padding: 14px;
  border-radius: var(--radius);
  border: 1px solid var(--border);
  background: linear-gradient(115deg, var(--tint), var(--card) 76%);
  color: var(--accent);
  text-decoration: none;
}
.archive-link.instrument {
  --accent: var(--violet);
  --tint: var(--violet-soft);
}
.archive-link:hover,
.archive-link:focus-visible {
  border-color: var(--accent);
  color: var(--accent);
  text-decoration: none;
}
.archive-link:focus-visible {
  outline: 2px solid var(--accent);
  outline-offset: 2px;
}
.archive-link .symbol {
  display: grid;
  place-items: center;
  width: 40px;
  height: 40px;
  background: var(--card);
  border-radius: 12px;
  box-shadow: var(--shadow);
}
.archive-copy {
  display: grid;
  gap: 4px;
  line-height: 1.4;
  overflow-wrap: anywhere;
}
.archive-copy strong {
  color: var(--text);
  font-size: 0.96rem;
}
@container (max-width:790px) {
  .archive-options {
    grid-template-columns: 1fr;
    gap: 8px;
  }
  .archive-link {
    padding: 12px;
    gap: 10px;
  }
}
@container (max-width:400px) {
  .archive-link {
    grid-template-columns: minmax(0, 1fr) auto;
  }
  .archive-link .symbol {
    display: none;
  }
}
.missed {
  margin: 0;
  padding: 0;
  list-style: none;
  overflow-wrap: anywhere;
}
.missed li {
  display: flex;
  align-items: baseline;
  gap: 8px;
  flex-wrap: wrap;
}

.verified-pair {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 10px;
  background: var(--success-soft);
  border-radius: 12px;
  padding: 12px;
}
.verified-pair div {
  flex: 1 1 260px;
  min-width: 0;
  overflow-wrap: anywhere;
}
.verified-pair strong {
  color: var(--success);
  font-size: 0.91rem;
}
.verified-pair p {
  margin-top: 4px;
}
.verified-pair .btn {
  white-space: normal;
  height: auto;
  min-height: 34px;
  max-width: 100%;
}
.task-links a {
  font-size: 0.8rem;
}
.packing-link {
  border-top: 1px solid var(--border);
  padding-top: 12px;
}
.packing-link small {
  flex: 1 1 200px;
}
.ordinal {
  font-weight: 600;
  color: var(--primary);
}
.back {
  align-self: flex-start;
  color: var(--primary);
  background: var(--primary-soft);
  border-color: transparent;
}
.missed li,
article {
  scroll-margin-block-start: 12px;
}
.missed li:focus,
article:focus {
  outline: 2px solid var(--primary);
  outline-offset: 2px;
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
.same-name {
  padding: 0 8px 6px 30px;
  font-size: 0.8rem;
  color: var(--text-2);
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
