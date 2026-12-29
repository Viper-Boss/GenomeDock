<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onDeactivated, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { Check, Clipboard, FileText, FolderOpen, ScanLine, ShieldCheck } from 'lucide-vue-next'
import { api, requestId, type ApiError } from '../api/client'
import type { Job, ReferenceRecord } from '../api/types'
import { useLive } from '../stores/live'
import { parseReferenceReceipt, REFERENCE_RECEIPT_MAX_BYTES, type ReferenceReceipt } from './referenceReceipt'
import PathPicker from './PathPicker.vue'
import { MAX_SUMS_BYTES, parseSums, readSums, selectedOutput, type PortableSums } from './portableCheck'

const emit = defineEmits<{ created: [job: Job] }>()
const { locale } = useI18n()
const live = useLive()
const l = (zh: string, en: string) => (locale.value === 'en' ? en : zh)
const root = ref<HTMLElement>()
const input = ref<HTMLInputElement>()
const chooseFile = ref<HTMLButtonElement>()
const textarea = ref<HTMLTextAreaElement>()
const chooseOutput = ref<HTMLButtonElement>()
const pasted = ref('')
const editing = ref(false)
const reading = ref(false)
const picking = ref(false)
const submitting = ref(false)
const consent = ref(false)
const reveal = ref(false)
const path = ref('')
const sums = ref<PortableSums | null>(null)
const cram = computed(() => !!sums.value?.index_sha256)
const locked = computed(() => picking.value || submitting.value)
const withReference = ref(false)
const jsonFile = ref<HTMLInputElement>()
const readingReference = ref(false)
const detail = ref<ReferenceReceipt | null>(null)
const refs = ref<ReferenceRecord[]>([])
const refId = ref('')
const reference = computed(() => refs.value.find((r) => r.id === refId.value))
const readyInputs = computed(
  () =>
    !!sums.value &&
    !!path.value &&
    !locked.value &&
    (!withReference.value || (!!detail.value && !!reference.value && !readingReference.value)),
)
const ready = computed(() => readyInputs.value && consent.value)
const refFailure = ref<'format' | 'different' | 'library'>()
let jsonVersion = 0
let refRequest: AbortController | undefined
const errors = {
  format: [
    '清单无效。请使用原始 UTF-8 清单，仅含一个 ZIP，或一对 CRAM 和同名 .cram.crai。',
    'Invalid list. Use the original UTF-8 list for one ZIP or a CRAM and its matching .cram.crai.',
  ],
  size: [
    '清单不能超过 2 KiB。请选择文本清单，不要选备份本身。',
    'The list must be at most 2 KiB. Choose the text list, not the backup itself.',
  ],
  selection: [
    '请选择一份对应格式的文件，手填时使用已授权的绝对路径。',
    'Choose one matching file. Enter an authorized absolute path if typing manually.',
  ],
  renamed: [
    '文件名与清单不一致。请恢复原名和大小写，或在任务中心从原归档任务复查副本。',
    'File name differs. Restore its exact spelling and case, or check the copy from the original task in Jobs.',
  ],
  denied: ['无法读取文件，请检查授权目录和读取权限。', 'Check the authorized folder and read permissions.'],
  missing: [
    '文件、必要的索引或所选参考不存在，请重新选择。',
    'The file, its index or the selected reference is missing. Choose again.',
  ],
  reference: [
    '所选参考不可用，请刷新参考库并重新选择已验证的 FASTA。',
    'The selected reference is unavailable. Refresh the library and choose a verified FASTA.',
  ],
  changed: [
    '文件状态已变化或任务冲突，请核对任务中心后重新选择。',
    'The file changed or a task conflicts. Check Jobs and choose again.',
  ],
  unknown: [
    '未能确认提交结果，请先到任务中心查看。',
    'Submission could not be confirmed. Check Jobs before retrying.',
  ],
} as const
const error = ref<keyof typeof errors>()
let version = 0
let key = ''

function resetConsent() {
  consent.value = false
  error.value = undefined
  key = ''
}
function clearReference() {
  jsonVersion++
  refRequest?.abort()
  readingReference.value = false
  refFailure.value = undefined
  detail.value = null
  refs.value = []
  refId.value = ''
  reveal.value = false
  resetConsent()
}
watch(withReference, clearReference, { flush: 'sync' })
watch(refId, resetConsent, { flush: 'sync' })
watch([() => live.refsTick, () => live.reconnectTick], () => {
  if (detail.value && !submitting.value) void loadReferences()
})
async function loadReferences() {
  if (!detail.value || submitting.value) return
  refRequest?.abort()
  const request = new AbortController()
  refRequest = request
  refFailure.value = undefined
  readingReference.value = true
  refId.value = ''
  refs.value = []
  resetConsent()
  try {
    const records = await api.get<ReferenceRecord[]>('/api/v1/references', request.signal)
    if (request.signal.aborted) return
    refs.value = records.filter(
      (r) => r.validation_status === 'verified' && /^[a-zA-Z0-9_-]{1,128}$/.test(r.id),
    )
  } catch {
    if (!request.signal.aborted) refFailure.value = 'library'
  } finally {
    if (!request.signal.aborted) readingReference.value = false
  }
}
async function readReference() {
  const file = jsonFile.value?.files?.[0]
  if (!file || !withReference.value || !sums.value || locked.value) return
  if (jsonFile.value) jsonFile.value.value = ''
  clearReference()
  const current = jsonVersion
  readingReference.value = true
  try {
    if (!file.size || file.size > REFERENCE_RECEIPT_MAX_BYTES) throw new Error()
    const bytes = await file.arrayBuffer()
    if (current !== jsonVersion) return
    if (bytes.byteLength !== file.size) throw new Error()
    const info = parseReferenceReceipt(
      new TextDecoder('utf-8', { fatal: true, ignoreBOM: true }).decode(bytes),
    )
    if (!info) throw new Error()
    if (info.sha256 !== sums.value.sha256 || info.index_sha256 !== sums.value.index_sha256) {
      refFailure.value = 'different'
      return
    }
    detail.value = info
    await loadReferences()
  } catch {
    if (current === jsonVersion) refFailure.value = 'format'
  } finally {
    if (current === jsonVersion && !detail.value) readingReference.value = false
  }
}
function clearOutput() {
  path.value = ''
  reveal.value = false
  resetConsent()
}
function reset() {
  version++
  withReference.value = false
  clearOutput()
  sums.value = null
  pasted.value = ''
  editing.value = false
  reading.value = false
  picking.value = false
  submitting.value = false
  if (input.value) input.value.value = ''
}
onBeforeUnmount(reset)
onDeactivated(reset)
function clear() {
  if (locked.value) return
  reset()
  void nextTick(() => chooseFile.value?.focus())
}
function edit() {
  if (locked.value) return
  if (editing.value) return clear()
  reset()
  editing.value = true
  void nextTick(() => textarea.value?.focus())
}
function accept(value: PortableSums | null) {
  if (!value) {
    error.value = 'format'
    return
  }
  sums.value = value
  editing.value = false
  void nextTick(() => chooseOutput.value?.focus())
}
function parse() {
  if (locked.value || !editing.value) return
  const text = pasted.value
  pasted.value = ''
  if (text.length > MAX_SUMS_BYTES || new TextEncoder().encode(text).length > MAX_SUMS_BYTES)
    error.value = 'size'
  else accept(parseSums(text))
}
function guardPaste(event: ClipboardEvent) {
  const text = event.clipboardData?.getData('text/plain')
  if (text && (text.length > MAX_SUMS_BYTES || new TextEncoder().encode(text).length > MAX_SUMS_BYTES)) {
    event.preventDefault()
    pasted.value = ''
    error.value = 'size'
  }
}
async function fromFile() {
  if (locked.value) return
  const file = input.value?.files?.[0]
  if (!file) return
  reset()
  if (file.size > MAX_SUMS_BYTES) {
    error.value = 'size'
    return
  }
  const current = version
  reading.value = true
  try {
    const value = await readSums(file)
    if (current === version) accept(value)
  } catch {
    if (current === version) error.value = 'format'
  } finally {
    if (current === version) reading.value = false
  }
}
function pick() {
  if (locked.value || !sums.value) return
  clearOutput()
  picking.value = true
}
watch(
  picking,
  (open) => {
    if (open) root.value?.querySelector<HTMLButtonElement>('[role=dialog] .mh button')?.focus()
    else if (sums.value) chooseOutput.value?.focus()
  },
  { flush: 'post' },
)
function picked(paths: string[]) {
  if (!picking.value || !sums.value || !paths.length) return
  const problem = paths.length !== 1 ? 'selection' : selectedOutput(paths[0], sums.value)
  if (problem) error.value = problem
  else path.value = paths[0]
}
async function submit() {
  if (!ready.value || !sums.value) return
  const current = version
  const { sha256, index_sha256 } = sums.value
  submitting.value = true
  error.value = undefined
  try {
    key ||= requestId()
    const refHash = withReference.value ? detail.value?.reference.sha256 : null
    const job = await api.post<Job>('/api/v1/jobs', {
      kind: 'pack_verify',
      portable: { path: path.value, sha256, index_sha256, ...(refHash ? { reference_sha256: refHash } : {}) },
      ...(refHash ? { reference_id: refId.value } : {}),
      client_request_id: key,
    })
    if (current !== version) return
    if (job?.kind !== 'pack_verify' || typeof job.id !== 'string' || !/^[a-zA-Z0-9_-]{1,128}$/.test(job.id))
      throw new Error()
    reset()
    emit('created', job)
  } catch (e) {
    if (current !== version) return
    const status = (e as ApiError | null)?.status
    const code = (e as ApiError | null)?.body?.code
    consent.value = false
    if (status === 401) return reset()
    if (withReference.value && (code === 'REFERENCE_MISMATCH' || code === 'REFERENCE_MISSING')) {
      refId.value = ''
      error.value = 'reference'
      return
    }
    if (status === 403 || status === 404 || status === 409 || status === 400 || status === 422) {
      clearOutput()
      error.value =
        status === 403 ? 'denied' : status === 404 ? 'missing' : status === 409 ? 'changed' : 'selection'
    } else error.value = 'unknown'
  } finally {
    if (current === version) submitting.value = false
  }
}
</script>

<template>
  <section id="portable-check" class="card portable" ref="root" aria-labelledby="portable-title">
    <header>
      <span class="icon"><ScanLine :size="22" aria-hidden="true" /></span>
      <div>
        <h2 id="portable-title">{{ l('换机复查', 'Check a transferred backup') }}</h2>
        <p>
          {{
            l(
              '无需原任务记录。用可信的 SHA256SUMS.txt 核对备份，仅读取，不解压。',
              'Verify against a trusted SHA256SUMS.txt without the original task. Read-only, no extraction.',
            )
          }}
        </p>
      </div>
      <button
        v-if="sums || editing || reading || error"
        id="portable-clear"
        type="button"
        class="btn sm ghost"
        :disabled="locked"
        @click="clear"
      >
        {{ l('清空', 'Clear') }}
      </button>
    </header>
    <div class="steps">
      <div class="step">
        <h3><span>1</span>{{ l('读取校验清单', 'Read checksum list') }}</h3>
        <p>
          {{
            l(
              '在浏览器内解析，不上传清单。仅限一份 ZIP，或 CRAM 和索引。',
              'Parsed in this browser only. One ZIP, or a CRAM with its index.',
            )
          }}
        </p>
        <input
          hidden
          id="portable-file"
          ref="input"
          type="file"
          accept=".txt,text/plain"
          :disabled="locked"
          @change="fromFile"
        />
        <div class="row wrap">
          <button type="button" class="btn sm" ref="chooseFile" :disabled="locked" @click="input?.click()">
            <FileText :size="15" aria-hidden="true" />{{ l('选择本机清单', 'Choose local list') }}
          </button>
          <button
            type="button"
            class="btn sm ghost"
            id="portable-paste"
            :aria-expanded="editing"
            :disabled="locked"
            @click="edit"
          >
            <Clipboard :size="15" aria-hidden="true" />{{
              editing ? l('取消粘贴', 'Cancel paste') : l('粘贴文本', 'Paste text')
            }}
          </button>
          <small>≤ 2 KiB</small>
        </div>
        <template v-if="editing">
          <label for="portable-text">{{
            l('仅粘贴清单内容，解析后自动清空', 'Paste list contents only. Cleared after parsing.')
          }}</label>
          <textarea
            id="portable-text"
            ref="textarea"
            v-model="pasted"
            rows="3"
            class="input"
            autocomplete="off"
            autocapitalize="none"
            autocorrect="off"
            spellcheck="false"
            translate="no"
            @paste="guardPaste"
            @input="error = undefined"
            @keydown.esc="clear"
          />
          <button type="button" id="portable-parse" class="btn sm" :disabled="!pasted" @click="parse">
            {{ l('解析清单', 'Parse list') }}
          </button>
        </template>
        <div role="status">
          <span v-if="reading">{{ l('正在读取…', 'Reading…') }}</span>
          <span v-if="sums" class="tag blue" data-test="portable-ready"
            >{{ cram ? 'CRAM + CRAI' : 'ZIP' }} · {{ l('清单已解析', 'List parsed') }}</span
          >
        </div>
      </div>
      <div class="step">
        <h3><span>2</span>{{ l('选择要复查的文件', 'Choose the backup') }}</h3>
        <p>
          {{
            l(
              '请从本机或 NAS 授权目录选择同名文件。不会打开清单中指定的路径。',
              'Choose the same file name in an authorized local or NAS folder. Paths in the list are never opened.',
            )
          }}
        </p>
        <p v-if="cram">
          {{
            l(
              '选择 CRAM 主文件，旁边应有在完整文件名后加 .crai 的索引。',
              'Choose the CRAM. Its index must be beside it with .crai appended to the full name.',
            )
          }}
        </p>
        <div class="row wrap">
          <button
            type="button"
            id="portable-pick"
            ref="chooseOutput"
            class="btn sm"
            :disabled="!sums || locked"
            @click="pick"
          >
            <FolderOpen :size="15" aria-hidden="true" />{{
              path ? l('重新选择', 'Choose again') : l('选择备份', 'Choose backup')
            }}
          </button>
          <button
            v-if="sums"
            type="button"
            id="portable-reveal"
            class="btn sm ghost"
            :aria-expanded="reveal"
            :disabled="locked"
            @click="reveal = !reveal"
          >
            {{
              reveal ? l('隐藏名称与路径', 'Hide name and path') : l('核对名称与路径', 'Show name and path')
            }}
          </button>
        </div>
        <div v-if="sums && reveal" class="private" translate="no">
          <bdi>{{ sums.name }}</bdi>
          <bdi v-if="path">{{ path }}</bdi>
        </div>
        <div role="status">
          <span v-if="path" class="tag blue"
            ><Check :size="14" aria-hidden="true" />{{
              l('文件名一致，尚未核对内容', 'Name matches, contents unchecked')
            }}</span
          >
        </div>
      </div>
    </div>
    <div v-if="sums" class="optional">
      <label>
        <input type="checkbox" id="portable-reference" v-model="withReference" :disabled="locked" />
        <b>{{ l('也核对参考原件', 'Also check the original reference') }}</b>
        <small>{{ l('可选', 'Optional') }}</small>
      </label>
      <template v-if="withReference">
        <p>
          {{
            l(
              '选择和清单一同导出的 GenomeDock-reference.json，再从参考库选已验证的 FASTA。需要与原始未压缩 FASTA 逐字节一致，改名无妨，重新换行也会不同。',
              'Choose the matching GenomeDock-reference.json and a verified FASTA from the library. The uncompressed FASTA must match byte for byte. Renaming is fine, changing line breaks is not.',
            )
          }}
        </p>
        <div class="row wrap">
          <input
            type="file"
            ref="jsonFile"
            id="portable-json"
            accept=".json,application/json"
            hidden
            :disabled="locked"
            @change="readReference"
          />
          <button type="button" class="btn sm" :disabled="locked" @click="jsonFile?.click()">
            <FileText :size="15" aria-hidden="true" />{{ l('选择本机 JSON', 'Choose local JSON') }}
          </button>
          <small>≤ 2 KiB</small>
          <router-link to="/references">{{ l('前往参考库', 'Reference library') }} ↗</router-link>
        </div>
        <div v-if="detail" data-test="portable-reference-ready" role="status">
          {{ l('清单与 JSON 已关联', 'List and JSON linked') }} ·
          {{ detail.reference.sequence_count.toLocaleString() }} {{ l('条序列', 'sequences') }} ·
          {{ detail.reference.bases.toLocaleString() }} bp
        </div>
        <div v-if="detail" class="row wrap">
          <label for="portable-reference-id">{{ l('已验证参考', 'Verified FASTA') }}</label>
          <select
            id="portable-reference-id"
            class="select"
            v-model="refId"
            :disabled="locked || readingReference"
          >
            <option value="">{{ l('选择参考', 'Choose a reference') }}</option>
            <option v-for="r in refs" :key="r.id" :value="r.id">
              {{ reveal ? r.name : r.release_id || 'FASTA' }} · {{ r.total_length.toLocaleString() }} bp · #{{
                r.id.slice(-8)
              }}
            </option>
          </select>
          <button
            type="button"
            id="portable-reference-refresh"
            class="btn sm"
            :disabled="locked || readingReference"
            @click="loadReferences"
          >
            {{ l('刷新', 'Refresh') }}
          </button>
        </div>
        <bdi v-if="reveal && reference" class="private" translate="no">{{ reference.fasta_path }}</bdi>
        <p v-if="readingReference" role="status">{{ l('正在读取…', 'Reading…') }}</p>
        <p v-else-if="refFailure" id="portable-reference-error" role="alert" class="notice err">
          {{
            refFailure === 'format'
              ? l('请选择有效的参考 JSON 文件，限 2 KiB。', 'Choose a valid reference JSON file up to 2 KiB.')
              : refFailure === 'different'
                ? l(
                    '文件或索引的校验值不一致。请使用与清单配套的 JSON。',
                    'File or index hash differs. Use the JSON paired with this list.',
                  )
                : l('无法读取参考库，请刷新重试。', 'Cannot load the library. Refresh to try again.')
          }}
        </p>
        <p v-else-if="detail && !refs.length">
          {{
            l(
              '没有已验证的参考，请先导入参考库。',
              'No verified FASTA. Import one in the reference library first.',
            )
          }}
        </p>
      </template>
    </div>
    <div v-if="error" role="alert" id="portable-error" class="notice err">
      {{ errors[error][locale === 'en' ? 1 : 0] }}
    </div>
    <footer>
      <label>
        <input type="checkbox" id="portable-consent" v-model="consent" :disabled="!readyInputs" />
        <span
          >{{
            withReference
              ? l(
                  '我信任此清单和参考记录，同意当前服务使用所选路径、参考编号和校验值进行核对。',
                  'I trust both records and authorize this service to check the chosen path and reference ID against their hashes.',
                )
              : l(
                  '我信任此清单，同意将所选路径和校验值交给当前服务读取核对。',
                  'I trust this list and authorize this service to check the selected path against its hashes.',
                )
          }}
          <small>{{
            l(
              '一致仅表示文件字节与清单相符，不能证明来源可靠或文件可用。大文件需完整读取，可在任务中心取消。',
              'A match only checks bytes against the list, not origin or usability. Large files require a full read. Cancel in Jobs.',
            )
          }}</small>
        </span>
      </label>
      <button class="btn primary" id="portable-start" type="button" :disabled="!ready" @click="submit">
        <ShieldCheck :size="17" aria-hidden="true" />{{
          submitting ? l('正在提交…', 'Submitting…') : l('开始复查', 'Start check')
        }}
      </button>
    </footer>
    <PathPicker
      v-if="picking"
      :multiple="false"
      :filter-ext="[cram ? 'cram' : 'zip']"
      :title="l('选择备份文件', 'Choose backup file')"
      @pick="picked"
      @close="picking = false"
    />
  </section>
</template>

<style scoped>
.portable {
  display: grid;
  gap: 16px;
  min-width: 0;
  grid-template-columns: minmax(0, 1fr);
  font-size: 13px;
  overflow-wrap: anywhere;
}
header,
footer,
h3,
label {
  display: flex;
  align-items: center;
  gap: 10px;
}
header > div,
footer > label {
  flex: 1;
}
.icon,
h3 span {
  display: grid;
  place-items: center;
  flex: none;
  color: var(--primary);
  background: var(--primary-soft);
}
.icon {
  height: 42px;
  width: 42px;
  border-radius: 14px;
}
h2,
h3,
p {
  margin: 0;
}
h2 {
  font-size: 17px;
}
h3 {
  font-size: 14px;
}
h3 span {
  width: 23px;
  height: 23px;
  border-radius: 50%;
  font-size: 12px;
}
p,
small {
  color: var(--text-2);
  line-height: 1.6;
}
small {
  font-size: 12px;
  display: block;
}
.steps {
  display: grid;
  gap: 12px;
  grid-template-columns: repeat(auto-fit, minmax(min(100%, 310px), 1fr));
}
.step {
  min-width: 0;
  background: var(--card-2);
  display: flex;
  flex-direction: column;
  align-items: flex-start;
  gap: 10px;
  border-radius: 12px;
  padding: 14px;
}
.step > * {
  max-width: 100%;
}
.step textarea {
  width: 100%;
  height: auto;
  resize: vertical;
  font-family: monospace;
}
.step [role='status']:empty {
  display: none;
}
.step .tag {
  white-space: normal;
  height: auto;
  min-height: 22px;
  padding-block: 3px;
}
.optional {
  display: grid;
  gap: 10px;
  grid-template-columns: minmax(0, 1fr);
  border-bottom: 1px solid var(--border);
  padding-bottom: 13px;
}
.optional select {
  flex: 1 1 180px;
  max-width: 100%;
  min-width: 0;
}
.private {
  display: grid;
  gap: 5px;
  font-family: monospace;
  font-size: 12px;
}
label {
  align-items: flex-start;
  line-height: 1.6;
}
label input {
  margin: 4px 0 0;
}
@media (max-width: 650px) {
  header {
    align-items: flex-start;
  }
  footer {
    flex-direction: column;
    align-items: stretch;
  }
  .icon {
    display: none;
  }
}
</style>
