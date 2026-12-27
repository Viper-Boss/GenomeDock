<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRouter } from 'vue-router'
import {
  ArrowRight,
  Archive,
  FolderOpen,
  FolderTree,
  Library,
  LockKeyholeOpen,
  Play,
  ScanSearch,
} from 'lucide-vue-next'
import { api, requestId, type ApiError } from '../api/client'
import type { Job, ReferenceRecord } from '../api/types'
import { useApp } from '../stores/app'
import { useLive } from '../stores/live'
import { bytes, num } from '../utils/format'
import PathPicker from './PathPicker.vue'
import PackPaths from './PackPaths.vue'
import PackReference from './PackReference.vue'
import ArchiveNameHint from './ArchiveNameHint.vue'
import ArchiveSpace from './ArchiveSpace.vue'
import { recordedFastaBytes, type ArchiveSpaceItem } from './archiveSpace'
import { actionId, actionReceipt } from './assistant/action'

const props = defineProps<{ embedded?: boolean; initialReference?: string }>()
const emit = defineEmits<{
  busy: [value: boolean]
  submitted: [id: string]
  context: [fileIds: string[], referenceId?: string]
}>()
let submission: AbortController | undefined
const prefix = props.embedded ? 'assistant-' : ''

const skipLabels = {
  hidden: ['隐藏或系统项', 'Hidden or system'],
  links_or_special: ['链接或特殊项', 'Links or special items'],
  unsupported: ['不支持的格式', 'Unsupported formats'],
  excluded: ['授权策略排除', 'Excluded by policy'],
}
type SkipKey = keyof typeof skipLabels
const skipKeys = Object.keys(skipLabels) as SkipKey[]
type Preview = {
  files: number
  bytes: number
  skipped: number
  skip_reasons?: Record<SkipKey, number>
  formats: Record<string, number>
  fingerprint: string
  estimated_output_bytes: number
}
const formats = ['bcl', 'bcl.gz', 'cbcl', 'fast5', 'pod5', 'blow5', 'slow5']
const compressed = ['bcl', 'fast5', 'slow5']
const { locale, t } = useI18n()
const en = computed(() => locale.value === 'en')
const live = useLive()
const app = useApp()
const router = useRouter()
const source = ref('')
const output = ref('')
const name = ref('')
const picking = ref<'source' | 'output' | null>(null)
const refs = ref<ReferenceRecord[]>([])
const refId = ref(props.embedded && actionId(props.initialReference) ? props.initialReference : '')
const choosingReference = ref(false)
const refsFailed = ref(false)
const reference = computed(() => refs.value.find((r) => r.id === refId.value))
const preview = ref<Preview | null>(null)
const agreed = ref(false)
const checking = ref(false)
const pending = ref(false)
if (props.embedded) watch(pending, value => emit('busy', value), { flush: 'sync' })
const problem = ref('')
let serial = 0,
  alive = true,
  submissionKey = ''
let controller: AbortController | undefined
const counts = computed(() =>
  formats.map((format) => ({ format, n: preview.value?.formats[format] ?? 0 })).filter((row) => row.n > 0),
)
const omitted = computed(() => {
  const reasons = preview.value?.skip_reasons
  return reasons ? skipKeys.filter(key => reasons[key] > 0).map(key => ({
    key, label: skipLabels[key][en.value ? 1 : 0], n: reasons[key],
  })) : []
})

function valid(data: Preview) {
  if (
    !data ||
    !data.formats ||
    typeof data.formats !== 'object' ||
    Array.isArray(data.formats) ||
    typeof data.fingerprint !== 'string' ||
    !/^[0-9a-f]{64}$/i.test(data.fingerprint)
  )
    return false
  const rows = Object.entries(data.formats)
  const reasons = data.skip_reasons
  // Old services return a total only. Never render keys supplied by a server.
  if (reasons !== undefined && (
    !reasons || typeof reasons !== 'object' || Array.isArray(reasons) ||
    Object.keys(reasons).length !== skipKeys.length ||
    !skipKeys.every(key => Object.prototype.hasOwnProperty.call(reasons, key) && Number.isSafeInteger(reasons[key]) && reasons[key] >= 0) ||
    skipKeys.reduce((sum, key) => sum + reasons[key], 0) !== data.skipped
  )) return false
  return (
    [data.files, data.bytes, data.skipped, data.estimated_output_bytes].every(
      (n) => Number.isSafeInteger(n) && n >= 0,
    ) &&
    data.files <= 40000 &&
    data.files + data.skipped <= 100000 &&
    data.bytes <= 8 * 1024 ** 4 &&
    rows.every(([k, n]) => formats.includes(k) && Number.isSafeInteger(n) && n > 0) &&
    rows.reduce((sum, [, n]) => sum + n, 0) === data.files
  )
}
// Catch obvious mistakes early. The server remains responsible for authorization,
// canonical paths, symlinks and verifying that the directory is still unchanged.
function normalized(raw: string) {
  const path = raw.trim().replaceAll('\\', '/')
  if (!path || /[\u0000-\u001f]/.test(path) || !/^(\/(?!\/)|[A-Za-z]:\/)/.test(path)) return null
  const windows = /^[A-Za-z]:/.test(path)
  const parts = path.split('/').filter((p) => p && p !== '.')
  if (parts.includes('..')) return null
  const base = parts.join('/') + '/'
  return windows ? base.toLowerCase() : base
}
const invalidSource = computed(() => {
  const folder = normalized(source.value)
  return !!source.value && (!folder || /^(?:[a-z]:)?\/$/.test(folder))
})
const outputInvalid = computed(() => {
  const origin = normalized(source.value),
    folder = normalized(output.value)
  if (!folder) return true
  return !!origin && (origin === '/' || folder.startsWith(origin))
})
const invalidName = computed(() => {
  const s = name.value.trim()
  return (
    !!s &&
    (!s.endsWith('.zip') ||
      s.length <= 4 ||
      new TextEncoder().encode(s).length > 200 ||
      /^-|[\\/:*?"<>|\x00-\x1f\x7f-\x9f]|^(?:con|prn|aux|nul|com[1-9]|lpt[1-9])\./i.test(s))
  )
})
const spaceItems = computed<ArchiveSpaceItem[]>(() => {
  if (!preview.value?.files || outputInvalid.value || invalidName.value) return []
  return [
    {
      kind: 'instrument_zip',
      output_dir: output.value.trim(),
      estimated_output_bytes: preview.value.estimated_output_bytes,
    },
  ]
})
const canConfirm = computed(
  () =>
    !!preview.value?.files &&
    !choosingReference.value &&
    !checking.value &&
    !pending.value &&
    !picking.value &&
    !outputInvalid.value &&
    !invalidName.value &&
    (!refId.value || !!reference.value),
)

async function loadReferences() {
  const current = ++serial
  refs.value = []
  refsFailed.value = false
  try {
    const list = await api.get<ReferenceRecord[]>('/api/v1/references')
    if (alive && current === serial) refs.value = list.filter((r) => r.validation_status === 'verified')
  } catch {
    if (alive && current === serial) refsFailed.value = true
  }
}
onMounted(loadReferences)
watch(() => live.refsTick, loadReferences)
onBeforeUnmount(() => {
  alive = false
  controller?.abort()
  submission?.abort()
})
if (props.embedded) {
  watch(reference, (value) => {
    if (alive && !pending.value && (!refId.value || value)) emit('context', [], value?.id)
  })
}
function cancel() {
  controller?.abort()
  controller = undefined
  checking.value = false
  agreed.value = false
}
watch(
  source,
  () => {
    cancel()
    preview.value = null
    problem.value = ''
    submissionKey = ''
  },
  { flush: 'sync' },
)
watch(
  [output, name, refId, reference, choosingReference],
  () => {
    agreed.value = false
    submissionKey = ''
    problem.value = ''
  },
  { flush: 'sync' },
)
function picked(paths: string[]) {
  if (!paths[0]) return
  if (picking.value === 'source') source.value = paths[0]
  if (picking.value === 'output') output.value = paths[0]
}
async function inspect() {
  const directory = source.value.trim()
  if (!directory || invalidSource.value || checking.value || pending.value || picking.value) return
  agreed.value = false
  preview.value = null
  submissionKey = ''
  problem.value = ''
  const active = new AbortController()
  controller = active
  checking.value = true
  try {
    const summary = await api.post<Preview>('/api/v1/instrument/preview', { directory }, active.signal)
    if (!alive || active.signal.aborted) return
    if (!valid(summary)) throw new Error()
    preview.value = summary
  } catch (error) {
    if (alive && !active.signal.aborted) {
      preview.value = null
      agreed.value = false
      problem.value = (error as ApiError | null)?.body?.code === 'PATH_FORBIDDEN' ? 'denied' : 'scan'
    }
    return
  } finally {
    if (controller === active) {
      checking.value = false
      controller = undefined
    }
  }
}
async function submit() {
  const previous = preview.value
  if (!alive || !agreed.value || !canConfirm.value || !previous) return
  const directory = source.value.trim()
  problem.value = ''
  pending.value = true
  const owner = submission = props.embedded ? new AbortController() : undefined
  const timer = owner && setTimeout(() => owner.abort(), 60000)
  try {
    submissionKey ||= requestId()
    const payload = {
      kind: 'instrument_zip',
      instrument: { directory, fingerprint: previous.fingerprint, confirmed: true },
      reference_id: reference.value?.id ?? null,
      output_dir: output.value.trim(),
      output_name: name.value.trim() || null,
      client_request_id: submissionKey,
    }
    const job = owner
      ? await api.post<Job>('/api/v1/jobs', payload, owner.signal)
      : await api.post<Job>('/api/v1/jobs', payload)
    if (owner?.signal.aborted || !job?.id) throw new Error()
    if (!alive) return
    if (props.embedded) {
      if (
        !actionReceipt(job, 'instrument_zip', null, payload.client_request_id) ||
        job.params?.reference_id !== payload.reference_id
      ) throw new Error()
      emit('context', [], payload.reference_id ?? undefined)
      emit('submitted', job.id)
      return
    }
    app.toast(t('convert.started'), 'ok')
    if (!document.querySelector('.manual-surface[inert]')) router.push('/jobs?id=' + encodeURIComponent(job.id))
  } catch (error) {
    if (!alive) return
    const code = (error as ApiError | null)?.body?.code
    agreed.value = false
    switch (code) {
      case 'IN_USE':
        problem.value = 'inUse'
        break
      case 'OUTPUT_EXISTS':
        problem.value = 'exists'
        break
      case 'DISK_SPACE_LOW':
        problem.value = 'space'
        break
      case 'PATH_TOO_LONG':
        problem.value = 'length'
        break
      case 'PATH_FORBIDDEN':
        problem.value = 'denied'
        break
      case 'CONFLICT':
      case 'CHECKSUM_FAILED':
      case 'NOT_FOUND':
        preview.value = null
        submissionKey = ''
        problem.value = 'rescan'
        break
      case 'INVALID_INPUT':
        problem.value = 'invalid'
        break
      default:
        problem.value = 'unknown'
    }
  } finally {
    clearTimeout(timer)
    submission = undefined
    pending.value = false
  }
}
const message = computed(() => {
  switch (problem.value) {
    case 'inUse':
      return en.value
        ? 'Another task is using this output. Check Jobs or choose a different output name.'
        : '同一输出已有任务在处理。请到任务中心查看进度，或更换输出文件名。'
    case 'length':
      return en.value
        ? 'Choose a shorter local output path or file name.'
        : '请缩短本地输出目录路径或文件名。'
    case 'denied':
      return en.value ? 'Choose authorized folders and check access.' : '请选择已授权的目录，检查读写权限。'
    case 'space':
      return en.value ? 'Not enough space. Choose another drive.' : '磁盘空间不足，请更换输出磁盘。'
    case 'exists':
      return en.value
        ? 'That ZIP already exists. Choose a different name.'
        : '同名 ZIP 已存在，请更换文件名。'
    case 'rescan':
      return en.value
        ? 'The selection is no longer current. Scan the source again.'
        : '预览已失效，请重新扫描来源目录。'
    case 'invalid':
      return en.value ? 'Check the folders, file name and reference.' : '请核对来源、输出目录、文件名和参考。'
    case 'scan':
      return en.value
        ? 'Cannot preview. Check access, paths and scan limits.'
        : '无法预览，请核对目录权限、路径和扫描限制。'
    default:
      return en.value
        ? 'Submission not confirmed. Check Jobs before retrying.'
        : '无法确认提交结果，请先在任务中心核实。'
  }
})
</script>

<template>
  <section class="instrument" :aria-labelledby="prefix + 'instrument-title'">
    <div class="intro card">
      <div class="badge"><FolderTree :size="24" aria-hidden="true" /></div>
      <div class="intro-copy">
        <h2 :id="prefix + 'instrument-title'">{{ en ? 'Archive instrument files' : '仪器原始目录归档' }}</h2>
        <p>
          {{
            en
              ? 'Keep original bytes and relative paths for seven file types. No signal interpretation or biological analysis.'
              : '按原始字节和相对路径保存以下七类文件，不解析信号，不做生物分析。'
          }}
        </p>
        <div class="row wrap">
          <span class="tag" v-for="format in formats" :key="format">.{{ format }}</span>
        </div>
      </div>
      <ArrowRight :size="19" class="arrow" aria-hidden="true" />
      <div class="badge zip"><Archive :size="24" aria-hidden="true" />ZIP</div>
    </div>
    <div class="body-grid">
      <section class="card stack">
        <h3><span>1</span>{{ en ? 'Preview the source folder' : '预览来源目录' }}</h3>
        <form class="field" @submit.prevent="inspect">
          <label :for="prefix + 'instrument-source'">{{ en ? 'Authorized source folder' : '已授权的来源目录' }}</label>
          <div class="row">
            <input
              :id="prefix + 'instrument-source'"
              class="input"
              v-model="source"
              autocomplete="off"
              spellcheck="false"
              :disabled="pending"
              :aria-invalid="invalidSource"
              :placeholder="en ? 'Choose or enter an absolute folder path' : '选择目录或填写绝对路径'"
            />
            <button
              type="button"
              class="btn icon-only"
              :disabled="pending"
              :aria-label="en ? 'Browse source folder' : '浏览来源目录'"
              @click="picking = 'source'"
            >
              <FolderOpen :size="16" />
            </button>
          </div>
          <small v-if="invalidSource" class="bad" role="alert">{{
            en
              ? 'Choose a local folder below the drive root. Avoid UNC paths and parent traversal.'
              : '请选择本机或 NAS 上的子目录，不支持盘符根目录、UNC 路径及上级跳转。'
          }}</small>
          <div class="row wrap scan-row">
            <small>{{
              en ? 'Scans metadata only, including subfolders.' : '含子目录，预览仅读取文件元数据。'
            }}</small>
            <button
              v-if="!checking"
              type="submit"
              class="btn scan"
              :disabled="!source || invalidSource || pending || !!picking"
              :id="prefix + 'instrument-scan'"
            >
              <ScanSearch :size="16" />{{
                preview ? (en ? 'Rescan' : '重新扫描') : en ? 'Scan folder' : '扫描目录'
              }}
            </button>
            <button v-else type="button" class="btn" :id="prefix + 'instrument-cancel'" @click="cancel">
              {{ en ? 'Cancel preview' : '取消预览' }}
            </button>
          </div>
        </form>
        <div aria-live="polite" :aria-busy="checking">
          <p v-if="checking" class="empty-state">
            {{ en ? 'Scanning folder metadata…' : '正在扫描目录元数据…' }}
          </p>
          <div v-else-if="preview" :id="prefix + 'instrument-summary'" class="stack">
            <dl class="summary">
              <div>
                <dt>{{ en ? 'Included' : '将归档' }}</dt>
                <dd>{{ num(preview.files) }}</dd>
              </div>
              <div>
                <dt>{{ en ? 'Skipped' : '已跳过' }}</dt>
                <dd>{{ num(preview.skipped) }}</dd>
              </div>
              <div>
                <dt>{{ en ? 'Source size' : '入选大小' }}</dt>
                <dd>{{ bytes(preview.bytes) }}</dd>
              </div>
            </dl>
            <div v-if="omitted.length" class="omissions">
              <strong>{{ en ? 'Skipped in this preview' : '本次预览跳过的项目' }}</strong>
              <dl class="reasons">
                <div v-for="row in omitted" :key="row.key">
                  <dt>{{ row.label }}</dt>
                  <dd>{{ num(row.n) }}</dd>
                </div>
              </dl>
              <p>
                {{ en
                  ? 'Each entry counts once. Skipped folders were not opened. These preview counts are not a full inventory.'
                  : '每项只计一次。跳过的目录未展开，内部文件未计数。以上是预览时的分类，不是完整清单。'
                }}
                {{ en ? 'All names of a hard-linked file are skipped.' : '硬链接文件的所有名称都会跳过。' }}
              </p>
            </div>
            <p v-else class="small muted">
              {{
                en
                  ? 'The scan skips hidden entries, links and unsupported formats. All names of a hard-linked file are skipped. Each skipped folder counts once.'
                  : '来源目录中的隐藏项、链接和不支持的格式会跳过。存在硬链接的文件，其所有名称都会跳过。每个跳过的目录只计 1 项。'
              }}
            </p>
            <ul v-if="preview.files" class="formats">
              <li v-for="row in counts" :key="row.format">
                <b>.{{ row.format }}</b>
                <span aria-hidden="true"><i :style="{ width: (row.n / preview.files) * 100 + '%' }" /></span>
                <strong>{{ num(row.n) }}</strong>
              </li>
            </ul>
            <p v-else class="notice warn small">
              {{
                en
                  ? 'No supported files found. Choose another source.'
                  : '没有找到支持的文件，请更换来源目录。'
              }}
            </p>
          </div>
          <p v-else class="empty-state">
            <ScanSearch :size="23" aria-hidden="true" />{{
              en ? 'Preview file counts and space before archiving.' : '先扫描目录，查看格式分布和空间估算。'
            }}
          </p>
        </div>
        <p class="notice warn small">
          {{
            en
              ? 'Other file types are excluded. This ZIP is not a complete run backup. Keep the source directory and back up other important files separately.'
              : '其他格式不会打包，不能用作完整运行备份。请保留原始目录，另行备份其他重要文件。'
          }}
        </p>
        <details class="small muted">
          <summary>{{ en ? 'Compression and scan limits' : '压缩方式与扫描限制' }}</summary>
          <p>
            {{ compressed.map((f) => '.' + f).join(' / ') }}
            {{
              en
                ? 'use DEFLATE. The other four formats are stored as-is.'
                : '使用 DEFLATE，其余四种格式直接存入。'
            }}
          </p>
          <p>
            {{
              en
                ? 'Up to 100,000 entries scanned, 40,000 archived files, depth 12 and relative paths of 240 UTF-8 bytes. At most 1 TiB per file and 8 TiB total.'
                : '最多扫描 100,000 项，归档 40,000 份文件，深度 12 层，相对路径 240 个 UTF-8 字节。单文件最多 1 TiB，合计最多 8 TiB。'
            }}
          </p>
        </details>
      </section>
      <fieldset class="card stack" :disabled="pending">
        <h3><span>2</span>{{ en ? 'Create a ZIP' : '创建 ZIP' }}</h3>
        <div class="row space">
          <span>{{ en ? 'Estimated space needed' : '预计预留空间' }}</span
          ><b>{{ bytes(preview?.estimated_output_bytes) }}</b>
        </div>
        <div class="field">
          <label :for="prefix + 'instrument-output'">{{ t('convert.outDir') }}</label>
          <div class="row">
            <input
              :id="prefix + 'instrument-output'"
              v-model="output"
              class="input"
              :placeholder="en ? 'Outside the source folder' : '请选择来源目录以外的位置'"
              :aria-invalid="!!output && outputInvalid"
              autocomplete="off"
              spellcheck="false"
            />
            <button
              type="button"
              class="btn icon-only"
              :aria-label="en ? 'Browse output folder' : '浏览输出目录'"
              @click="picking = 'output'"
            >
              <FolderOpen :size="16" />
            </button>
          </div>
          <small v-if="output && outputInvalid" role="alert" class="bad">{{
            en
              ? 'Choose an authorized local folder outside the source. UNC paths are unsupported.'
              : '请选择来源目录以外的已授权本地目录，不支持 UNC 路径。'
          }}</small>
        </div>
        <div class="field">
          <label :for="prefix + 'instrument-name'">{{ t('convert.outName') }} · .zip</label>
          <input
            :id="prefix + 'instrument-name'"
            v-model="name"
            autocomplete="off"
            spellcheck="false"
            class="input"
            placeholder="instrument.zip"
            :aria-invalid="invalidName"
          />
          <small v-if="invalidName" role="alert" class="bad">{{
            en ? 'Use a file name ending in .zip without a directory.' : '仅填写文件名，使用小写 .zip 后缀。'
          }}</small>
          <ArchiveNameHint
            :name="name.trim() || 'instrument.zip'"
            :directory="output"
            :cram="false"
            @choose="name = $event"
          />
          <ArchiveSpace
            v-if="spaceItems.length"
            :items="spaceItems"
            :id-prefix="prefix"
            :preview-key="preview?.fingerprint"
            :disabled="pending || checking || !!picking || choosingReference"
          />
        </div>
        <div class="field">
          <div class="row wrap">
            <label :for="prefix + 'instrument-ref'">{{ en ? 'Reference · optional' : '参考基因组 · 可选' }}</label>
            <span class="spacer" />
            <router-link v-if="!embedded" to="/references" class="row small"
              ><Library :size="14" />{{ en ? 'Library' : '参考库' }}</router-link
            >
          </div>
          <select :id="prefix + 'instrument-ref'" v-model="refId" :disabled="choosingReference" class="select">
            <option value="">{{ en ? 'No reference metadata' : '不记录参考信息' }}</option>
            <option v-if="refId && !reference" disabled :value="refId">
              {{ en ? 'Reference unavailable' : '参考不可用' }}
            </option>
            <option v-for="r in refs" :key="r.id" :value="r.id">
              {{ r.name }} · {{ r.release_id || bytes(recordedFastaBytes(r)) }} · #{{ r.id.slice(-8) }}
            </option>
          </select>
          <PackReference
            v-if="!embedded"
            :records="refs"
            :selected="refId"
            :disabled="pending || !!picking || checking"
            @lock="choosingReference = $event"
            @choose="refId = $event"
            @refresh="loadReferences"
          />
          <PackPaths v-if="reference" :reference="reference" />
          <span v-if="refsFailed || (refId && !reference)" class="small muted"
            >{{ en ? 'Reference unavailable.' : '参考不可用。' }}
            <button class="btn sm" @click="loadReferences">{{ en ? 'Refresh' : '刷新' }}</button></span
          >
          <small>{{
            en
              ? 'Records only a verified FASTA summary in the manifest. The reference is neither included nor matched to the files.'
              : '仅在清单中记录已验证的参考摘要，不打包 FASTA，不判断参考是否匹配。'
          }}</small>
        </div>
        <label class="consent small">
          <input :id="prefix + 'instrument-confirm'" type="checkbox" v-model="agreed" :disabled="!canConfirm" />
          <span
            ><LockKeyholeOpen :size="14" aria-hidden="true" />
            {{
              en
                ? 'I understand that this ZIP is unencrypted. Relative paths, file names and contents may identify a person. I will keep it private.'
                : '我了解 ZIP 未加密，相对路径、文件名和内容可能包含身份信息，会妥善保管归档。'
            }}</span
          >
        </label>
        <p v-if="problem" role="alert" class="notice small err">
          {{ message }}
          <router-link v-if="!embedded && (problem === 'unknown' || problem === 'inUse')" to="/jobs">{{
            en ? 'Jobs' : '任务中心'
          }}</router-link>
        </p>
        <button :id="prefix + 'instrument-start'" class="btn primary" :disabled="!canConfirm || !agreed" @click="submit">
          <Play :size="16" />{{
            pending ? (en ? 'Submitting…' : '正在提交…') : en ? 'Create archive' : '开始归档'
          }}
        </button>
      </fieldset>
    </div>
    <PathPicker
      v-if="picking"
      mode="dir"
      :title="picking === 'source' ? (en ? 'Source folder' : '来源目录') : t('convert.outDir')"
      @pick="picked"
      @close="picking = null"
    />
  </section>
</template>
<style scoped>
.instrument {
  display: grid;
  gap: 16px;
  overflow-wrap: anywhere;
}
.intro {
  display: flex;
  align-items: center;
  gap: 18px;
  background: linear-gradient(112deg, var(--card) 55%, var(--primary-soft));
}
.intro-copy {
  flex: 1;
}
h2 {
  font-size: 19px;
}
p,
dl,
dd,
ul,
fieldset {
  margin: 0;
}
.intro p {
  font-size: 13px;
  color: var(--text-2);
  margin: 4px 0 9px;
}
.badge {
  display: flex;
  align-items: center;
  justify-content: center;
  width: 56px;
  height: 56px;
  border-radius: 16px;
  color: var(--primary);
  background: var(--primary-soft);
}
.arrow {
  color: var(--text-3);
}
.zip {
  flex-direction: column;
  font-weight: 700;
  font-size: 11px;
  color: var(--violet);
  background: var(--violet-soft);
}
.body-grid {
  display: grid;
  grid-template-columns: minmax(0, 1.45fr) minmax(335px, 1fr);
  align-items: start;
  gap: 16px;
}
.stack {
  gap: 16px;
}
#instrument-name,
#assistant-instrument-name {
  flex: none;
  min-height: 36px;
}
h3 {
  display: flex;
  align-items: center;
  gap: 9px;
  font-size: 17px;
}
h3 span {
  display: grid;
  place-items: center;
  width: 26px;
  height: 26px;
  background: var(--primary-soft);
  border-radius: 50%;
  color: var(--primary);
  font-size: 13px;
}
.input {
  flex: 1;
}
.select {
  max-width: 100%;
}
small {
  font-size: 12.5px;
  color: var(--text-2);
}
.bad {
  color: var(--danger);
}
.scan-row,
.space {
  justify-content: space-between;
}
.scan-row {
  margin-top: 5px;
}
.scan {
  color: var(--primary);
  background: var(--primary-soft);
  border-color: transparent;
}
.empty-state {
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 9px;
  padding: 22px;
  border: 1px dashed var(--border-strong);
  background: var(--card-2);
  border-radius: 12px;
  min-height: 120px;
  font-size: 13px;
  color: var(--text-2);
}
.summary {
  display: grid;
  grid-template-columns: repeat(3, minmax(0, 1fr));
  gap: 8px;
}
.summary div {
  padding: 13px 10px;
  background: var(--card-2);
  border-radius: 11px;
}
.summary div:first-child {
  background: var(--primary-soft);
  color: var(--primary);
}
.omissions {
  display: grid;
  gap: 8px;
  padding: 12px;
  font-size: 13px;
  border-radius: 11px;
  background: var(--warning-soft);
}
.reasons {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 6px;
}
.reasons div {
  display: flex;
  justify-content: space-between;
  align-items: center;
  gap: 10px;
  padding: 6px 10px;
  border-radius: 7px;
  background: var(--card);
}
.reasons dt { font-size: 13px; }
.reasons dd { font-size: 14px; }
dt {
  font-size: 12px;
  color: var(--text-2);
}
dd,
.space b {
  font-weight: 650;
  font-size: 18px;
  font-variant-numeric: tabular-nums;
}
.formats {
  display: grid;
  gap: 10px;
  list-style: none;
  padding: 0;
}
.formats li {
  display: grid;
  grid-template-columns: 72px 1fr 52px;
  gap: 10px;
  align-items: center;
  font-size: 13px;
}
.formats span {
  height: 7px;
  border-radius: 5px;
  overflow: hidden;
  background: var(--grid);
}
.formats i {
  height: 100%;
  display: block;
  min-width: 2px;
  border-radius: 5px;
  background: linear-gradient(90deg, var(--primary), var(--violet));
}
.formats strong {
  text-align: right;
  font-variant-numeric: tabular-nums;
}
summary {
  color: var(--primary);
  cursor: pointer;
}
details p {
  margin-top: 7px;
}
.space {
  padding: 12px;
  background: var(--card-2);
  border-radius: 10px;
}
.consent {
  display: flex;
  align-items: flex-start;
  gap: 9px;
  padding: 12px;
  border-radius: 10px;
  background: var(--warning-soft);
}
.consent input {
  width: 16px;
  height: 16px;
  flex-shrink: 0;
}
.consent svg {
  vertical-align: middle;
}
button:focus-visible,
summary:focus-visible,
.consent:focus-within {
  outline: 2px solid var(--primary);
  outline-offset: 2px;
}
@media (max-width: 1050px) {
  .body-grid {
    grid-template-columns: minmax(0, 1fr);
  }
}
@media (max-width: 630px) {
  .reasons { grid-template-columns: minmax(0, 1fr); }
  .badge,
  .arrow {
    display: none;
  }
  .summary div {
    padding: 10px 7px;
  }
  dd {
    font-size: 15px;
  }
}
</style>
