<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onDeactivated, ref, useId, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRouter } from 'vue-router'
import { ChevronDown, FileJson, FolderCheck, FolderOpen } from 'lucide-vue-next'
import { api, requestId, type ApiError } from '../api/client'
import type { Job } from '../api/types'
import { bytes } from '../utils/format'
import PathPicker from './PathPicker.vue'
import { EXTRACTED_RECEIPT_MAX_BYTES, parseExtractedReceipt, type ExtractedReceipt } from './extractedReceipt'

const props = defineProps<{ job: Job }>()
const { locale } = useI18n()
const l = (zh: string, en: string) => (locale.value === 'en' ? en : zh)
const router = useRouter()
const panel = useId()
const trigger = ref<HTMLButtonElement>()
const input = ref<HTMLInputElement>()
const picker = ref<HTMLButtonElement>()
const validId = (id: unknown) => typeof id === 'string' && /^[a-zA-Z0-9_-]{1,128}$/.test(id)
const source = computed(() => {
  const { id, state, kind, params, result: r } = props.job
  if (
    !validId(id) ||
    state !== 'completed' ||
    kind !== 'pack_verify' ||
    params?.portable !== true ||
    params.recovered !== undefined ||
    params.source_job_id !== undefined ||
    r?.verified !== true ||
    r.portable !== true ||
    r.recovered !== undefined ||
    r.index_bytes !== 0 ||
    !Number.isSafeInteger(r.bytes) ||
    r.bytes < 1
  )
    return null
  return id + ':' + r.bytes
})
const expanded = ref(false)
const picking = ref(false)
const reading = ref(false)
const busy = ref(false)
const record = ref<ExtractedReceipt | null>(null)
const directory = ref('')
const confirmed = ref(false)
const ready = computed(
  () =>
    !!source.value &&
    expanded.value &&
    !!record.value &&
    !!directory.value &&
    !reading.value &&
    !picking.value &&
    !busy.value,
)
const problem = ref<'invalid' | 'conflict' | 'folder' | 'denied' | 'missing' | 'unknown'>()
const message = computed(() => {
  switch (problem.value) {
    case 'invalid':
      return l(
        '请选择原任务导出的 GenomeDock-extracted.json（最多 4 KiB），不要选择包内的 manifest.json。',
        'Select the original GenomeDock-extracted.json export (up to 4 KiB). The manifest.json inside the ZIP cannot be used.',
      )
    case 'conflict':
      return l(
        '记录与本次核验的 ZIP 不一致。请核对备份与记录，保留原件。',
        'The record does not match this ZIP. Check the backup and record. Keep your originals.',
      )
    case 'folder':
      return l(
        '请选择一个已授权的解包目录，手动输入请用绝对路径。',
        'Choose one authorized extraction folder. Use an absolute path when typing it.',
      )
    case 'denied':
      return l('请确认目录读取权限，避免使用链接。', 'Check read access to the folder and avoid links.')
    case 'missing':
      return l(
        '原核验任务、目录或文件不可用，请检查后重试。',
        'The verification task, folder or files are unavailable. Check before retrying.',
      )
    default:
      return l(
        '无法确认是否已提交，请先到任务中心查看。',
        'Submission could not be confirmed. Check Jobs before retrying.',
      )
  }
})
let version = 0
let key = ''
let request: AbortController | undefined
function clearFolder() {
  confirmed.value = false
  directory.value = ''
  problem.value = undefined
  key = ''
}
function reset() {
  version++
  request?.abort()
  request = undefined
  clearFolder()
  record.value = null
  reading.value = picking.value = busy.value = expanded.value = false
}
watch(source, reset, { flush: 'sync' })
onBeforeUnmount(reset)
onDeactivated(reset)
function close() {
  if (!expanded.value || picking.value || busy.value) return
  reset()
  trigger.value?.focus()
}
async function load(e: Event) {
  const target = e.target as HTMLInputElement
  const file = target.files?.length === 1 ? target.files[0] : undefined
  target.value = ''
  if (!source.value || !expanded.value || busy.value || picking.value) return
  const current = ++version
  clearFolder()
  record.value = null
  reading.value = true
  try {
    if (!file || !Number.isSafeInteger(file.size) || file.size < 1 || file.size > EXTRACTED_RECEIPT_MAX_BYTES)
      throw new Error()
    const data = await file.arrayBuffer()
    if (current !== version) return
    if (data.byteLength !== file.size) throw new Error()
    const parsed = parseExtractedReceipt(
      new TextDecoder('utf-8', { fatal: true, ignoreBOM: true }).decode(data),
    )
    if (!parsed) throw new Error()
    if (parsed.archive_bytes !== props.job.result.bytes) problem.value = 'conflict'
    else record.value = parsed
  } catch {
    if (current === version) problem.value = 'invalid'
  } finally {
    if (current === version) reading.value = false
  }
}
function choose() {
  if (!record.value || picking.value || busy.value) return
  clearFolder()
  picking.value = true
}
function picked(paths: string[]) {
  if (!picking.value || !record.value || !paths.length) return
  const dir = paths[0]
  if (
    paths.length !== 1 ||
    typeof dir !== 'string' ||
    !/^(?:\/(?!\/)|[A-Za-z]:[\\/])/.test(dir) ||
    /[\p{Cc}\p{Cf}\p{Zl}\p{Zp}\uFFFD]/u.test(dir) ||
    !dir.split(/[\\/]/).slice(1).some(Boolean) ||
    dir.split(/[\\/]/).some((p) => p === '..' || p === '.')
  ) {
    problem.value = 'folder'
    return
  }
  directory.value = dir
}
function closePicker() {
  picking.value = false
  void nextTick(() => picker.value?.focus())
}
async function submit() {
  if (!ready.value || !confirmed.value || !record.value) return
  const current = version
  busy.value = true
  problem.value = undefined
  request = new AbortController()
  const { signal } = request
  try {
    key ||= requestId()
    const next = await api.post<Job>(
      '/api/v1/jobs',
      {
        kind: 'pack_verify',
        client_request_id: key,
        recovered: { source_job_id: props.job.id, directory: directory.value, receipt: record.value },
      },
      signal,
    )
    if (current !== version) return
    if (next?.kind !== 'pack_verify' || !validId(next.id) || next.id === props.job.id) throw new Error()
    const failure = await router.push('/jobs?id=' + encodeURIComponent(next.id))
    if (current !== version) return
    if (failure) problem.value = 'unknown'
    else reset()
  } catch (e) {
    if (current !== version) return
    const err = e as ApiError | null
    if (err?.status === 401) return reset()
    if (err?.body?.code === 'CONFLICT') {
      clearFolder()
      record.value = null
      problem.value = 'conflict'
    } else if (err?.status && [400, 403, 404, 422].includes(err.status)) {
      clearFolder()
      problem.value = err.status === 403 ? 'denied' : err.status === 404 ? 'missing' : 'folder'
    } else problem.value = 'unknown'
  } finally {
    if (current === version) {
      request = undefined
      busy.value = false
      confirmed.value = false
    }
  }
}
</script>

<template>
  <div v-if="source" class="recovery" @keydown.esc="close">
    <button
      id="portable-extracted-toggle"
      ref="trigger"
      type="button"
      class="toggle"
      :aria-controls="panel"
      :aria-expanded="expanded"
      :disabled="busy || picking"
      @click="expanded ? close() : (expanded = true)"
    >
      <FolderCheck :size="16" aria-hidden="true" />{{ l('继续核对解包文件', 'Check extracted files')
      }}<ChevronDown :size="16" aria-hidden="true" />
    </button>
    <div :id="panel" v-show="expanded">
      <div v-if="expanded" class="body">
        <p>
          {{
            l(
              '选择从原设备单独保存的可信记录 GenomeDock-extracted.json。这里不会自动解压，也不会再次核对 ZIP。',
              'Choose the trusted GenomeDock-extracted.json saved separately on your original device. This step does not extract or recheck the ZIP.',
            )
          }}
        </p>
        <input
          hidden
          type="file"
          id="portable-extracted-file"
          ref="input"
          accept=".json,application/json"
          :disabled="busy || picking"
          @change="load"
        />
        <button class="btn sm" type="button" :disabled="busy || picking" @click="input?.click()">
          <FileJson :size="15" aria-hidden="true" />{{
            record ? l('更换记录', 'Replace record') : l('选择本机核验记录', 'Choose local record')
          }}
        </button>
        <p v-if="reading" role="status">{{ l('正在读取…', 'Reading…') }}</p>
        <template v-if="record">
          <div id="portable-extracted-ready" class="scope" role="status">
            <b>{{ l('记录已读取，尚未核对', 'Record loaded, not yet checked') }}</b>
            <p>
              {{
                l(
                  '用支持 ZIP64 的工具解到路径短的私有空目录。预计解包内容',
                  'Use a ZIP64 tool and an empty private folder with a short path. Expected extracted size',
                )
              }}
              {{ bytes(record.input_bytes) }}{{ l('，请额外留出空闲空间。', '. Leave extra disk space.') }}
            </p>
            <template v-if="record.kind === 'instrument_zip'">
              <p>
                {{
                  l(
                    '选择解包后的 data/ 目录。仅核对可识别的仪器文件及相对路径。',
                    'Select the extracted data/ folder. Only recognized instrument files and their relative paths are checked.',
                  )
                }}
              </p>
              <p>
                {{ l('预期文件', 'Expected files') }} {{ record.file_count.toLocaleString() }} ·
                {{ l('原归档跳过', 'Skipped at packing') }} {{ record.skipped.toLocaleString() }}
              </p>
              <p>
                {{
                  l(
                    '跳过的目录只计一项。无法据此确认已恢复整个运行目录。',
                    'Each skipped folder counts once. This cannot confirm recovery of the entire run.',
                  )
                }}
              </p>
            </template>
            <template v-else>
              <p>
                {{
                  l(
                    '选择直接包含以下文件的目录。只核对这些文件。',
                    'Choose the folder containing these files directly. Only these files are checked.',
                  )
                }}
              </p>
              <bdi>{{ record.files.map((f) => f.entry).join(' + ') }}</bdi>
              <p v-if="record.files.some((f) => f.entry.endsWith('.gz'))">
                {{ l('请保留内层 .gz 压缩。', 'Keep the inner .gz files compressed.') }}
              </p>
            </template>
          </div>
          <div class="row wrap">
            <button
              type="button"
              class="btn sm"
              id="portable-extracted-pick"
              ref="picker"
              :disabled="busy || picking"
              @click="choose"
            >
              <FolderOpen :size="15" aria-hidden="true" />{{
                directory ? l('重新选择', 'Choose again') : l('选择解包目录', 'Choose extracted folder')
              }}
            </button>
            <span v-if="directory" id="portable-extracted-selected" role="status">{{
              l('已选目录', 'Folder selected')
            }}</span>
          </div>
          <p>
            {{
              l(
                '只读比对所选目录与记录，不能证明文件来源或备份独立性。请保留原件。',
                'This read-only check compares the folder with your record. It cannot establish origin or prove the backup is independent. Keep the originals.',
              )
            }}
          </p>
          <label>
            <input id="portable-extracted-confirm" type="checkbox" v-model="confirmed" :disabled="!ready" />
            <span>{{
              l(
                '我信任这份独立保存的记录，允许本机或 NAS 服务用它核对所选目录。',
                'I trust this separately saved record and authorize the local or NAS service to check the selected folder against it.',
              )
            }}</span>
          </label>
        </template>
        <p v-if="problem" id="portable-extracted-error" class="notice err" role="alert">{{ message }}</p>
        <button
          v-if="record"
          class="btn primary"
          type="button"
          id="portable-extracted-start"
          :disabled="!ready || !confirmed"
          @click="submit"
        >
          {{ busy ? l('正在提交…', 'Submitting…') : l('开始核对解包文件', 'Check extracted files') }}
        </button>
      </div>
    </div>
    <PathPicker
      v-if="picking"
      mode="dir"
      :multiple="false"
      :title="
        record?.kind === 'instrument_zip'
          ? l('选择解包后的 data/ 目录', 'Choose extracted data/ folder')
          : l('选择解包后的 FASTQ 目录', 'Choose extracted FASTQ folder')
      "
      @pick="picked"
      @close="closePicker"
    />
  </div>
</template>

<style scoped>
.recovery {
  min-width: 0;
  border-top: 1px solid var(--border);
  padding-top: 8px;
  overflow-wrap: anywhere;
}
.toggle {
  display: flex;
  align-items: center;
  gap: 6px;
  background: none;
  color: var(--primary);
  font: inherit;
  font-weight: 600;
  text-align: left;
  border: 0;
  padding: 5px 0;
  width: 100%;
  cursor: pointer;
}
.toggle svg {
  flex-shrink: 0;
}
.toggle svg:last-child {
  margin-left: auto;
}
.toggle[aria-expanded='true'] svg:last-child {
  transform: rotate(180deg);
}
.body {
  display: grid;
  grid-template-columns: minmax(0, 1fr);
  justify-items: start;
  gap: 10px;
  line-height: 1.6;
  color: var(--text-2);
  margin-top: 8px;
}
.scope {
  background: var(--primary-soft);
  border-radius: 9px;
  padding: 9px 11px;
}
p {
  margin: 0;
}
b,
bdi {
  color: var(--text);
}
bdi {
  font-family: var(--mono);
}
.btn {
  max-width: 100%;
  white-space: normal;
  min-height: 34px;
  height: auto;
}
label {
  display: flex;
  align-items: flex-start;
  gap: 8px;
  cursor: pointer;
}
label input {
  flex-shrink: 0;
  margin-top: 4px;
}
</style>
