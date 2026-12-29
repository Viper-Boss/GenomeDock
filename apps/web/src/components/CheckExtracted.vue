<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onDeactivated, ref, useId, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRouter } from 'vue-router'
import { ChevronDown, FolderCheck, FolderOpen } from 'lucide-vue-next'
import { api, requestId, type ApiError } from '../api/client'
import type { Job } from '../api/types'
import { bytes } from '../utils/format'
import PathPicker from './PathPicker.vue'

const props = defineProps<{ job: Job }>()
const router = useRouter()
const { locale } = useI18n()
const l = (zh: string, en: string) => (locale.value === 'en' ? en : zh)
const panel = useId()
const trigger = ref<HTMLButtonElement>()
const picker = ref<HTMLButtonElement>()
const instrument = computed(() => props.job.kind === 'instrument_zip')
const validHash = (s: unknown) => typeof s === 'string' && /^[0-9a-f]{64}$/i.test(s)
const validId = (s: unknown) => typeof s === 'string' && /^[a-zA-Z0-9_-]{1,128}$/.test(s)
const source = computed(() => {
  const { id, state, kind, result: r } = props.job
  if (
    state !== 'completed' ||
    !validId(id) ||
    !r ||
    !Number.isSafeInteger(r.input_bytes) ||
    r.input_bytes < 0
  )
    return null
  if (kind === 'instrument_zip') {
    if (
      !validHash(r.inventory_sha256) ||
      !Number.isSafeInteger(r.file_count) ||
      r.file_count < 1 ||
      r.file_count > 40000 ||
      r.input_bytes > 8 * 1024 ** 4
    )
      return null
    return { names: [], stamp: [id, kind, r.inventory_sha256, r.input_bytes, r.file_count].join(':') }
  }
  if (
    kind !== 'reads_zip' ||
    !Array.isArray(r.files) ||
    typeof r.paired !== 'boolean' ||
    r.files.length !== (r.paired ? 2 : 1)
  )
    return null
  const names: string[] = []
  const stamp = [id, kind]
  let size = 0
  for (const [i, file] of r.files.entries()) {
    const base = 'R' + (i + 1) + '.fastq'
    if (
      !file ||
      (file.entry !== base && file.entry !== base + '.gz') ||
      !validHash(file.sha256) ||
      !Number.isSafeInteger(file.bytes) ||
      file.bytes < 1
    )
      return null
    names.push(file.entry)
    stamp.push(file.entry, file.sha256, String(file.bytes))
    size += file.bytes
  }
  return size === r.input_bytes ? { names, stamp: stamp.join(':') } : null
})

const expanded = ref(false)
const picking = ref(false)
const busy = ref(false)
const directory = ref('')
const ready = computed(
  () => !!source.value && expanded.value && !!directory.value && !busy.value && !picking.value,
)
const problem = ref<'selection' | 'denied' | 'missing' | 'changed' | 'same' | 'record' | 'unknown'>()
const message = computed(() => {
  switch (problem.value) {
    case 'denied':
      return l(
        '请检查目录授权和读取权限，避免使用链接。',
        'Check folder authorization and read permissions. Avoid links.',
      )
    case 'selection':
      return l(
        '请选择一个已授权的解包目录，手动输入请用绝对路径。',
        'Select one authorized extraction folder. Use an absolute path if entering it manually.',
      )
    case 'missing':
      return l(
        '原任务、目录或预期文件不存在，请核对所选位置。',
        'The original task, folder or an expected file is missing. Check the location.',
      )
    case 'changed':
      return l(
        '目录内容或任务状态与记录不符，请检查后再试。',
        'Folder contents or task state differ from the record. Check before retrying.',
      )
    case 'same':
      return l(
        '请选择新解包的目录，避免指向原件。',
        'Choose a newly extracted folder separate from the originals.',
      )
    case 'record':
      return l(
        '请核对解包目录和原任务登记。如原登记不再可用，可改用“复查备份”核对 ZIP 文件。',
        'Check the extracted folder and original registration. If the registration is unavailable, use Check backup to verify the ZIP itself.',
      )
    default:
      return l(
        '无法确认提交结果，请先到任务中心查看。',
        'Submission could not be confirmed. Check Jobs before retrying.',
      )
  }
})
let version = 0
let key = ''
function clearSelection() {
  directory.value = ''
  problem.value = undefined
  key = ''
}
function reset() {
  version++
  clearSelection()
  picking.value = false
  expanded.value = false
  busy.value = false
}
watch([() => source.value?.stamp, () => props.job.result?.sha256], reset, { flush: 'sync' })
onBeforeUnmount(reset)
onDeactivated(reset)

function close() {
  if (picking.value || busy.value || !expanded.value) return
  reset()
  trigger.value?.focus()
}
function choose() {
  if (!expanded.value || picking.value || busy.value) return
  clearSelection()
  picking.value = true
}
function picked(paths: string[]) {
  if (!picking.value || !source.value || !paths.length) return
  const dir = paths[0]
  if (
    paths.length !== 1 ||
    typeof dir !== 'string' ||
    !/^(?:\/(?!\/)|[A-Za-z]:[\\/])/.test(dir) ||
    /[\p{Cc}\p{Cf}\p{Zl}\p{Zp}]/u.test(dir) ||
    !dir.split(/[\\/]/).slice(1).some(Boolean) ||
    dir.split(/[\\/]/).some((p) => p === '..' || p === '.')
  ) {
    problem.value = 'selection'
    return
  }
  directory.value = dir
}
function closePicker() {
  picking.value = false
  void nextTick(() => picker.value?.focus())
}
async function submit() {
  if (!ready.value) return
  const current = version
  busy.value = true
  problem.value = undefined
  try {
    key ||= requestId()
    const task = await api.post<Job>('/api/v1/jobs', {
      kind: 'pack_verify',
      recovered: { source_job_id: props.job.id, directory: directory.value },
      client_request_id: key,
    })
    if (current !== version) return
    if (task?.kind !== 'pack_verify' || !validId(task.id) || task.id === props.job.id) throw new Error()
    const failure = await router.push('/jobs?id=' + encodeURIComponent(task.id))
    if (current !== version) return
    if (failure) problem.value = 'unknown'
    else reset()
  } catch (e) {
    if (current !== version) return
    const err = e as ApiError | null
    if (err?.status === 401) return reset()
    if (err?.status && [400, 403, 404, 409, 422].includes(err.status)) {
      clearSelection()
      if (err.body?.code === 'SAME_FILE') problem.value = 'same'
      else if (err.status === 403) problem.value = 'denied'
      else if (err.status === 404) problem.value = 'missing'
      else if (err.status === 409 || err.body?.code === 'CHECKSUM_FAILED') problem.value = 'changed'
      else if (err.body?.code === 'INVALID_INPUT') problem.value = 'record'
      else problem.value = 'selection'
    } else problem.value = 'unknown'
  } finally {
    if (current === version) busy.value = false
  }
}
</script>

<template>
  <div v-if="source" class="extracted" @keydown.esc="close">
    <button
      type="button"
      ref="trigger"
      id="extract-toggle"
      class="toggle"
      :aria-expanded="expanded"
      :aria-controls="panel"
      :disabled="picking || busy"
      @click="expanded ? close() : (expanded = true)"
    >
      <FolderCheck :size="16" aria-hidden="true" />
      {{ l('核对解包文件', 'Check extracted files') }}
      <ChevronDown :size="16" class="chevron" aria-hidden="true" />
    </button>
    <div :id="panel" v-show="expanded">
      <div v-if="expanded" class="body">
        <p>
          {{
            l(
              '用支持 ZIP64 的工具解到路径短的私有空目录。请预留约',
              'Use a ZIP64 tool and an empty private folder with a short path. Allow about',
            )
          }}
          <b>{{ bytes(job.result.input_bytes) }}</b> {{ l('及额外开销。', 'plus overhead.') }}
        </p>
        <p v-if="instrument" class="scope">
          {{
            l(
              '选择解包后的 data/ 目录。仅核对可识别文件的相对路径、大小和 SHA-256，其他项不核对。',
              'Choose the extracted data/ folder. Only recognized files are checked by relative path, size and SHA-256. Other entries are skipped.',
            )
          }}
        </p>
        <p v-else class="scope">
          {{
            l(
              '选择直接包含以下文件的目录，仅核对这些文件的大小和 SHA-256。',
              'Select the folder directly containing these files. Only their sizes and SHA-256 values are checked.',
            )
          }}
          <bdi>{{ source.names.join(' + ') }}</bdi>
          <span v-if="source.names.some((n) => n.endsWith('.gz'))">{{
            l('保留内层 .gz，不要继续解压。', 'Keep the inner .gz files compressed.')
          }}</span>
        </p>
        <p>
          {{
            l(
              '只读核对，不自动解压或覆盖。结果不能证明备份独立，请保留原件。',
              'Read-only. No automatic extraction or overwrite. A match cannot prove the backup is independent. Keep the originals.',
            )
          }}
        </p>
        <div class="row wrap">
          <button
            type="button"
            class="btn sm"
            id="extract-pick"
            ref="picker"
            :disabled="busy || picking"
            @click="choose"
          >
            <FolderOpen :size="15" aria-hidden="true" />{{
              directory ? l('重新选择', 'Choose again') : l('选择解包目录', 'Choose extracted folder')
            }}
          </button>
          <span role="status"
            ><span v-if="directory" data-test="extract-selected">{{
              l('已选目录，尚未核对', 'Folder selected, not yet checked')
            }}</span></span
          >
        </div>
        <p v-if="problem" role="alert" id="extract-error" class="notice err">{{ message }}</p>
        <button type="button" class="btn primary" id="extract-start" :disabled="!ready" @click="submit">
          {{ busy ? l('正在提交…', 'Submitting…') : l('开始核对解包文件', 'Check extracted files') }}
        </button>
      </div>
    </div>
    <PathPicker
      v-if="picking"
      mode="dir"
      :multiple="false"
      :title="
        instrument
          ? l('选择解包后的 data/ 目录', 'Choose extracted data/ folder')
          : l('选择解包后的 FASTQ 目录', 'Choose extracted FASTQ folder')
      "
      @pick="picked"
      @close="closePicker"
    />
  </div>
</template>

<style scoped>
.extracted {
  min-width: 0;
  border-top: 1px solid var(--border);
  padding-top: 8px;
  font-size: 13px;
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
  border: 0;
  padding: 5px 0;
  width: 100%;
  cursor: pointer;
}
.chevron {
  margin-left: auto;
}
.toggle[aria-expanded='true'] .chevron {
  transform: rotate(180deg);
}
.body {
  display: grid;
  grid-template-columns: minmax(0, 1fr);
  gap: 10px;
  color: var(--text-2);
  line-height: 1.6;
  margin-top: 8px;
}
p {
  margin: 0;
}
.scope {
  background: var(--primary-soft);
  padding: 9px 11px;
  border-radius: 8px;
}
bdi {
  display: block;
  color: var(--text);
  margin-top: 4px;
  font-family: var(--mono);
}
.btn {
  max-width: 100%;
  white-space: normal;
  min-height: 34px;
  height: auto;
}
</style>
