<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { computed, onBeforeUnmount, ref, useId, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRouter } from 'vue-router'
import { ChevronDown, FileCheck2, FolderOpen, ShieldCheck } from 'lucide-vue-next'
import { api, type ApiError, requestId } from '../api/client'
import type { Job } from '../api/types'
import PathPicker from './PathPicker.vue'

const props = defineProps<{ job: Job }>()
const { locale } = useI18n()
const en = computed(() => locale.value === 'en')
const router = useRouter()
const panel = useId()
const cram = computed(() => props.job.kind === 'reads_cram')
const extension = computed(() => (cram.value ? 'cram' : 'zip'))
const validHash = (hash: unknown) => typeof hash === 'string' && /^[a-f0-9]{64}$/i.test(hash)
const available = computed(() => {
  const { id, kind, state, result } = props.job
  return (
    !!id &&
    state === 'completed' &&
    ['reads_zip', 'reads_cram', 'instrument_zip'].includes(kind) &&
    validHash(result?.sha256) &&
    (!cram.value || validHash(result?.index_sha256))
  )
})
const open = ref(false)
const trigger = ref<HTMLButtonElement>()
const chooseButton = ref<HTMLButtonElement>()
const wrapper = ref<HTMLElement>()
const mode = ref<'original' | 'copy'>('original')
const copy = ref('')
const picking = ref(false)
const busy = ref(false)
const ready = computed(
  () =>
    open.value &&
    available.value &&
    !busy.value &&
    !picking.value &&
    (mode.value === 'original' || !!copy.value),
)
const problem = ref<'selection' | 'denied' | 'same' | 'missing' | 'conflict' | 'unknown' | null>(null)
let revision = 0
let key = ''
function clearChoice() {
  copy.value = ''
  problem.value = null
  picking.value = false
  key = ''
}
function reset() {
  revision++
  busy.value = false
  open.value = false
  mode.value = 'original'
  clearChoice()
}
// Job events can replace the same record during submission. Reset only on a
// changed source, never merely because the containing object was refreshed.
watch(
  [
    () => props.job.id,
    () => props.job.kind,
    () => props.job.state,
    () => props.job.result?.sha256,
    () => props.job.result?.index_sha256,
  ],
  reset,
  { flush: 'sync' },
)
watch(mode, clearChoice, { flush: 'sync' })
onBeforeUnmount(reset)
function toggle() {
  if (busy.value || picking.value) return
  if (open.value) reset()
  else open.value = true
}
function closePanel() {
  if (!open.value || picking.value || busy.value) return
  reset()
  trigger.value?.focus()
}
watch(
  picking,
  (shown) => {
    if (!open.value || mode.value !== 'copy') return
    if (shown) wrapper.value?.querySelector<HTMLButtonElement>('[role="dialog"] .mh button')?.focus()
    else chooseButton.value?.focus()
  },
  { flush: 'post' },
)
function choose() {
  if (!open.value || busy.value || mode.value !== 'copy') return
  clearChoice()
  picking.value = true
}
function picked(paths: string[]) {
  if (!picking.value || busy.value || mode.value !== 'copy' || !paths.length) return
  const path = paths[0]
  const label = path.split(/[\\/]/).pop() ?? ''
  if (
    paths.length !== 1 ||
    !/^(?:\/(?!\/)|[A-Za-z]:[\\/])/.test(path) ||
    /[\u0000-\u001f]/.test(path) ||
    path.split(/[\\/]/).includes('..') ||
    label.length <= extension.value.length + 1 ||
    !label.toLowerCase().endsWith('.' + extension.value)
  ) {
    problem.value = 'selection'
    return
  }
  copy.value = path
}
async function submit() {
  if (!ready.value) return
  const current = revision
  busy.value = true
  problem.value = null
  try {
    key ||= requestId()
    const task = await api.post<Job>('/api/v1/jobs', {
      kind: 'pack_verify',
      verification: { source_job_id: props.job.id, copy_path: mode.value === 'copy' ? copy.value : null },
      client_request_id: key,
    })
    if (current !== revision) return
    if (!task?.id) throw new Error()
    const failure = await router.push('/jobs?id=' + encodeURIComponent(task.id))
    if (current !== revision) return
    if (failure) problem.value = 'unknown'
    else reset()
  } catch (e) {
    if (current !== revision) return
    const status = (e as ApiError | null)?.status
    // Never expose server details, paths or file names. On an ambiguous
    // transport error retry the same selection with its original request ID.
    if ((e as ApiError | null)?.body?.code === 'SAME_FILE') problem.value = 'same'
    else if (status === 403) problem.value = 'denied'
    else if (status === 404) problem.value = 'missing'
    else if (status === 409) problem.value = 'conflict'
    else if (status === 400 || status === 422) problem.value = 'selection'
    else problem.value = 'unknown'
  } finally {
    if (current === revision) busy.value = false
  }
}
const message = computed(() => {
  switch (problem.value) {
    case 'same':
      return en.value
        ? 'The selected file or index points to the original. Select a separate copy or check the original output.'
        : '所选文件或索引指向原输出。请另选一份副本，或切换到“复查原输出”。'
    case 'selection':
      return en.value
        ? 'Choose one authorized local file of the required type, using an absolute path.'
        : '请选择一个格式正确的已授权本地文件，手动输入时请使用绝对路径。'
    case 'denied':
      return en.value
        ? 'Access denied. Check the authorized folders and read permissions.'
        : '无法访问，请检查授权目录和读取权限。'
    case 'missing':
      return en.value
        ? 'The original job or a required file is missing. Check the location and try again.'
        : '原任务或所需文件不存在，请核对文件位置。'
    case 'conflict':
      return en.value
        ? 'The byte count or job state does not match the original record. Check the selection before retrying.'
        : '文件字节数或任务状态与原记录不符，请核对后重试。'
    default:
      return en.value
        ? 'Submission not confirmed. Check Jobs before retrying.'
        : '无法确认提交结果，请先在任务中心核实。'
  }
})
</script>

<template>
  <div class="verify" ref="wrapper" v-if="available" @keydown.esc="closePanel">
    <button
      type="button"
      ref="trigger"
      id="verify-pack-toggle"
      class="toggle"
      :disabled="busy || picking"
      :aria-expanded="open"
      :aria-controls="panel"
      @click="toggle"
    >
      <ShieldCheck :size="16" aria-hidden="true" />
      {{ en ? 'Check backup' : '复查备份' }}
      <ChevronDown class="chevron" :size="16" aria-hidden="true" />
    </button>
    <div :id="panel" v-show="open">
      <div class="body" v-if="open">
        <p>
          {{
            en
              ? 'Read the entire file locally and compare SHA-256 with the original job. Nothing is changed, unpacked or uploaded. The reference is not checked.'
              : '在本地完整读取文件，与原任务的 SHA-256 比对。只读，不解包、不上传，也不核验参考基因组。'
          }}
        </p>
        <fieldset :disabled="busy || picking">
          <legend>{{ en ? 'File to check' : '复查对象' }} · {{ cram ? 'CRAM + CRAI' : 'ZIP' }}</legend>
          <label :class="{ active: mode === 'original' }">
            <input type="radio" :name="panel" value="original" id="verify-pack-original" v-model="mode" />
            {{ en ? 'Original output' : '复查原输出' }}
          </label>
          <label :class="{ active: mode === 'copy' }">
            <input type="radio" :name="panel" value="copy" id="verify-pack-copy" v-model="mode" />
            {{ en ? 'Backup copy' : '复查副本' }}
          </label>
        </fieldset>
        <div v-if="mode === 'copy'" class="pick">
          <button
            id="verify-pack-pick"
            ref="chooseButton"
            type="button"
            class="btn sm"
            :disabled="busy || picking"
            @click="choose"
          >
            <FolderOpen :size="15" aria-hidden="true" />
            {{ en ? (copy ? 'Reselect' : 'Select') : copy ? '重新选择' : '选择' }}
            {{ extension.toUpperCase() }}
          </button>
          <span role="status" class="muted">{{
            copy ? (en ? 'One file selected' : '已选择 1 个文件') : en ? 'No file selected' : '尚未选择文件'
          }}</span>
        </div>
        <p v-if="mode === 'copy'" class="small muted">
          {{
            en
              ? 'Checks the selected bytes only. A match does not confirm a second copy on independent storage.'
              : '仅检查所选文件的内容。校验一致无法证明已有两份文件或分别存放在不同设备。'
          }}
        </p>
        <p v-if="cram" class="index-note">
          {{
            en
              ? 'The index is also checked. Keep both files side by side, e.g. sample.cram and sample.cram.crai.'
              : '将一同核验索引。请把同名索引放在相同目录，例如 sample.cram 与 sample.cram.crai。'
          }}
        </p>
        <p v-if="problem" class="notice err small" role="alert">{{ message }}</p>
        <button
          id="verify-pack-start"
          type="button"
          class="btn primary sm"
          :disabled="!ready"
          @click="submit"
        >
          <FileCheck2 :size="15" aria-hidden="true" />
          {{ busy ? (en ? 'Submitting…' : '提交中…') : en ? 'Start check' : '开始复查' }}
        </button>
      </div>
    </div>
    <PathPicker
      v-if="picking"
      mode="files"
      :multiple="false"
      :filter-ext="[extension]"
      :title="en ? 'Select a backup copy' : '选择备份副本'"
      @pick="picked"
      @close="picking = false"
    />
  </div>
</template>

<style scoped>
.verify {
  border-top: 1px solid var(--border);
  padding-top: 8px;
  font-size: 13px;
  overflow-wrap: anywhere;
}
.toggle {
  display: flex;
  align-items: center;
  width: 100%;
  padding: 4px 0;
  gap: 6px;
  border: 0;
  background: none;
  color: var(--primary);
  font: inherit;
  font-weight: 600;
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
  margin-top: 8px;
  color: var(--text-2);
  line-height: 1.6;
}
p {
  margin: 0;
}
fieldset,
.pick {
  min-width: 0;
  border: 0;
  margin: 0;
  padding: 0;
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 8px;
}
legend {
  padding: 0 0 5px;
  font-weight: 600;
  color: var(--text);
}
label {
  display: flex;
  align-items: center;
  gap: 6px;
  cursor: pointer;
  flex: 1 1 120px;
  border: 1px solid var(--border);
  border-radius: 9px;
  padding: 7px;
}
label.active {
  background: var(--primary-soft);
  border-color: var(--primary);
  color: var(--primary);
}
label:focus-within,
.toggle:focus-visible {
  outline: 2px solid var(--primary);
  outline-offset: 2px;
}
input {
  margin: 0;
  accent-color: var(--primary);
}
.index-note {
  background: var(--primary-soft);
  padding: 8px 10px;
  border-radius: 8px;
}
</style>
