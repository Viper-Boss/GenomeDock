<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { computed, onBeforeUnmount, onDeactivated, ref, shallowRef, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { Activity, CheckCircle2, Play, RefreshCw } from 'lucide-vue-next'
import { api, type ApiError } from '../../api/client'
import type { FileDetail, FileRecord, ReferenceRecord, WorkflowRecord } from '../../api/types'
import { useApp } from '../../stores/app'
import { useLive } from '../../stores/live'
import { bytes } from '../../utils/format'
import { actionId } from './action'
import { alignment, qcPayload, qcPlanStatus, qcReceipt, sameInputs, verified, type QcPlan } from './qcAction'

const props = defineProps<{ active: boolean; fileIds?: string[]; referenceId?: string }>()
const emit = defineEmits<{
  busy: [value: boolean]
  context: [fileIds: string[], referenceId?: string]
  submitted: [id: string]
}>()
const initialIds = [...(props.fileIds ?? [])]
const initialRef = props.referenceId
const app = useApp()
const live = useLive()
const { locale } = useI18n()
const l = (zh: string, en: string) => (locale.value === 'en' ? en : zh)
const workflows = '/api/v1/workflows'
const references = '/api/v1/references'
const files = shallowRef<FileRecord[]>([])
const refs = shallowRef<ReferenceRecord[]>([])
const file = shallowRef<FileRecord>()
const reference = shallowRef<ReferenceRecord>()
const plan = shallowRef<QcPlan>()
const page = ref(1)
const pages = ref(1)
const phase = ref<'loading' | 'checking' | 'preflight' | 'sending' | 'done' | 'uncertain' | ''>('')
// Keep the parent on this card through the final validation AND the write.
watch(
  () => phase.value === 'preflight' || phase.value === 'sending',
  (value) => emit('busy', value),
  { flush: 'sync' },
)
const stopped = ref(false)
const active = computed(() => props.active && !stopped.value && !!app.auth?.authenticated)
const confirmed = ref(false)
const paths = ref(false)
const locked = computed(() => ['preflight', 'sending', 'done', 'uncertain'].includes(phase.value))
const canStart = computed(
  () => active.value && phase.value === '' && !!plan.value && !issue.value && confirmed.value,
)
const messages = {
  load: ['暂时无法读取文件库或参考库，请刷新。', 'Could not read the local libraries. Refresh to try again.'],
  changed: [
    '文件、参考或预览已变化，请重新选择并核对。',
    'File, reference or preview changed. Choose and review again.',
  ],
  choose: ['一次只能对一份文件做质控，请重新选择。', 'Choose a single file for this check.'],
  sort: ['请先按坐标排序，再登记文件。', 'Register a coordinate-sorted alignment first.'],
  mismatch: [
    '参考与文件未精确匹配，请核对序列名称、长度和 M5。',
    'Check the reference. Sequence names, lengths and M5 must all match.',
  ],
  engine: ['需要可用的 samtools，请到设置中检查。', 'Check samtools availability in Settings.'],
  busy: [
    '此文件已有综合质控在运行或排队，请先查看进度。',
    'This file already has a queued or running QC workflow. Check progress first.',
  ],
  space: [
    '原文件所在卷空间不足，请腾出空间后刷新。',
    'Not enough space on the source volume. Free space and refresh.',
  ],
  unknownSpace: [
    '需要写入索引，但无法确认剩余空间。请检查存储后刷新。',
    'Creating an index requires a space check. Verify storage and refresh.',
  ],
  preview: [
    '检查未通过，请核对文件、参考索引和目录权限。',
    'Check the file, reference index and folder permissions.',
  ],
  uncertain: [
    '无法确认提交结果。请先查看质控记录，避免重复提交。',
    'Submission unconfirmed. Check QC history before trying again.',
  ],
} as const
const issue = ref<keyof typeof messages | ''>('')
const problem = computed(() => (issue.value ? messages[issue.value][locale.value === 'en' ? 1 : 0] : ''))

let owner: AbortController | undefined
function clearSelection() {
  owner?.abort()
  owner = undefined
  paths.value = confirmed.value = false
  reference.value = plan.value = undefined
  issue.value = phase.value = ''
}
function retire() {
  stopped.value = true
  clearSelection()
  file.value = undefined
  files.value = []
  refs.value = []
}
onBeforeUnmount(retire)
onDeactivated(retire)
watch(() => app.auth, retire, { flush: 'sync' })
watch(
  () => props.active,
  (value) => {
    if (!value) retire()
    else if (!stopped.value) void load(1, true)
  },
  { flush: 'sync' },
)
watch([() => live.filesTick, () => live.refsTick, () => live.enginesTick], () => {
  if (!active.value || ['done', 'uncertain', 'sending'].includes(phase.value)) return
  const hadFile = !!file.value
  void load(page.value, false, hadFile)
})

type Batch = { items: FileRecord[]; total: number }
async function load(next = 1, initial = false, stale = false) {
  if (!active.value || ['done', 'uncertain', 'sending'].includes(phase.value)) return
  clearSelection()
  const ctrl = (owner = new AbortController())
  const { signal } = ctrl
  files.value = []
  refs.value = []
  file.value = undefined
  if (!initial) emit('context', [])
  phase.value = 'loading'
  const timer = setTimeout(() => ctrl.abort(), 30000)
  try {
    const batch = (format: string) =>
      api.post<Batch>('/api/v1/files/search', { format, page: next, page_size: 75 }, signal)
    const [bam, cram, library] = await Promise.all([
      batch('bam'),
      batch('cram'),
      api.get<ReferenceRecord[]>(references, signal),
    ])
    if (ctrl !== owner) return
    if (signal.aborted) throw Error()
    page.value = next
    pages.value = Math.max(1, Math.ceil(Math.max(bam.total, cram.total) / 75))
    files.value = [...bam.items, ...cram.items].filter(alignment)
    refs.value = library.filter(verified)
    if (stale) issue.value = 'changed'
    if (!initial || !initialIds.length) return
    if (initialIds.length > 1) {
      issue.value = 'choose'
      emit('context', [])
      return
    }
    const id = initialIds[0]
    if (!actionId(id)) throw Error()
    const hit =
      files.value.find((f) => f.id === id) ?? (await api.get<FileDetail>('/api/v1/files/' + id, signal)).file
    if (ctrl !== owner) return
    if (signal.aborted || !alignment(hit) || hit.id !== id) throw Error()
    if (!files.value.includes(hit)) files.value = [hit, ...files.value]
    chooseFile(id)
    if (initialRef && !issue.value) {
      if (refs.value.some((r) => r.id === initialRef)) chooseReference(initialRef)
      else issue.value = 'changed'
    }
  } catch {
    if (ctrl !== owner) return
    issue.value = files.value.length ? 'changed' : 'load'
    emit('context', [])
  } finally {
    clearTimeout(timer)
    if (ctrl === owner) phase.value = ''
  }
}
function chooseFile(id: string) {
  if (!active.value || locked.value) return
  clearSelection()
  file.value = files.value.find((f) => f.id === id)
  if (file.value && file.value.sort_order !== 'coordinate') issue.value = 'sort'
  emit('context', file.value ? [file.value.id] : [])
}
function chooseReference(id: string) {
  if (!active.value || locked.value || file.value?.sort_order !== 'coordinate') return
  clearSelection()
  reference.value = refs.value.find((r) => r.id === id)
  emit('context', [file.value.id])
  if (reference.value) void check(false)
}
function previewIssue(e: unknown) {
  switch ((e as ApiError | undefined)?.body?.code) {
    case 'REFERENCE_MISMATCH':
    case 'REFERENCE_MISSING':
      return 'mismatch'
    case 'ENGINE_NOT_FOUND':
      return 'engine'
    case 'DISK_SPACE_LOW':
      return 'space'
    case 'CONFLICT':
    case 'NOT_FOUND':
      return 'changed'
    default:
      return 'preview'
  }
}
async function check(start: boolean) {
  const src = file.value,
    ref = reference.value,
    previous = plan.value
  if (!active.value || locked.value || !src || !ref || (start && !canStart.value)) return
  const ctrl = (owner = new AbortController())
  const { signal } = ctrl
  const timer = setTimeout(() => ctrl.abort(), 30000)
  phase.value = start ? 'preflight' : 'checking'
  confirmed.value = false
  issue.value = ''
  const payload = qcPayload(src, ref)
  let dispatched = false
  try {
    const [detail, library, history] = await Promise.all([
      api.get<FileDetail>('/api/v1/files/' + src.id, signal),
      api.get<ReferenceRecord[]>(references, signal),
      api.get<WorkflowRecord[]>(workflows, signal),
    ])
    if (owner !== ctrl || !active.value) return
    if (
      signal.aborted ||
      !sameInputs(
        src,
        detail.file,
        ref,
        library.find((r) => r.id === ref.id),
      )
    ) {
      issue.value = 'changed'
      return
    }
    if (
      history.some(
        (w) =>
          w.template_id === 'genome_qc' &&
          w.input_file_id === src.id &&
          ['pending', 'running'].includes(w.state),
      )
    ) {
      issue.value = 'busy'
      return
    }
    // The preview requires a verified source with exact sequence name, length
    // and M5, even for BAM, because reference_id is always supplied.
    const result = await api.post<QcPlan>(workflows + '/genome/preview', payload, signal)
    if (owner !== ctrl || !active.value) return
    if (signal.aborted) throw Error()
    issue.value = qcPlanStatus(result, src, ref)
    if (issue.value === 'changed') return
    plan.value = result
    if (issue.value) return
    if (!start) {
      emit('context', [src.id], ref.id)
      return
    }
    if (previous?.bytes !== result.bytes) {
      issue.value = 'changed'
      return
    }
    dispatched = true
    phase.value = 'sending'
    const receipt = await api.post<WorkflowRecord>(workflows, payload, signal)
    if (owner !== ctrl || !active.value) return
    if (signal.aborted || !qcReceipt(receipt, src, result) || history.some((w) => w.id === receipt.id))
      throw Error()
    phase.value = 'done'
    emit('submitted', receipt.id)
  } catch (e) {
    if (owner !== ctrl || !active.value) return
    if (dispatched) {
      phase.value = 'uncertain'
      issue.value = 'uncertain'
    } else issue.value = previewIssue(e)
  } finally {
    clearTimeout(timer)
    if (ctrl === owner && !dispatched) {
      if (issue.value && !['space', 'unknownSpace'].includes(issue.value)) plan.value = undefined
      if (issue.value) emit('context', [src.id])
      phase.value = ''
    }
  }
}
void load(1, true)
</script>

<template>
  <section v-if="active" class="qc-action">
    <fieldset
      class="card qc"
      :disabled="locked"
      :aria-busy="!!phase && !['uncertain', 'done'].includes(phase)"
    >
      <legend><Activity :size="18" aria-hidden="true" />{{ l('新建综合质控', 'New quality check') }}</legend>
      <p class="small muted">
        {{
          l(
            '在本地读取整份文件，检查结构、比对和覆盖度。保留原件，不重新比对。',
            'Read the full file locally to check structure, mapping and coverage. No changes to the original or realignment.',
          )
        }}
      </p>
      <div class="choices">
        <label
          >{{ l('已登记的 BAM / CRAM', 'Registered BAM / CRAM') }}
          <select
            class="select"
            data-test="assistant-qc-file"
            :disabled="phase === 'loading'"
            :value="file?.id ?? ''"
            @change="chooseFile(($event.target as HTMLSelectElement).value)"
          >
            <option value="">
              {{ phase === 'loading' ? l('读取中…', 'Loading…') : l('选择一份文件', 'Choose a file') }}
            </option>
            <option v-for="f in files" :key="f.id" :value="f.id">
              {{ f.display_name }} · {{ bytes(f.byte_size) }} · #{{ f.id.slice(-8) }}
            </option>
          </select>
        </label>
        <label
          >{{ l('已验证的参考基因组', 'Verified reference') }}
          <select
            class="select"
            data-test="assistant-qc-reference"
            :disabled="file?.sort_order !== 'coordinate'"
            :value="reference?.id ?? ''"
            @change="chooseReference(($event.target as HTMLSelectElement).value)"
          >
            <option value="">{{ l('选择并核对参考', 'Choose and check reference') }}</option>
            <option v-for="r in refs" :key="r.id" :value="r.id">{{ r.name }} · #{{ r.id.slice(-8) }}</option>
          </select>
        </label>
      </div>
      <div class="row wrap small">
        <template v-if="pages > 1">
          <button
            type="button"
            class="btn sm"
            :disabled="page === 1 || phase === 'loading'"
            @click="load(page - 1)"
          >
            {{ l('上一页', 'Back') }}
          </button>
          {{ page }} / {{ pages }}
          <button
            type="button"
            class="btn sm"
            :disabled="page >= pages || phase === 'loading'"
            @click="load(page + 1)"
          >
            {{ l('下一页', 'Next') }}
          </button>
        </template>
        <button
          v-if="file"
          type="button"
          class="btn sm ghost"
          :aria-expanded="paths"
          data-test="assistant-qc-paths"
          @click="paths = !paths"
        >
          {{ paths ? l('隐藏路径', 'Hide paths') : l('核对路径', 'Check paths') }}
        </button>
        <button
          type="button"
          class="btn sm ghost"
          :disabled="phase === 'loading'"
          data-test="assistant-qc-refresh"
          @click="load()"
        >
          <RefreshCw :size="14" aria-hidden="true" />{{ l('刷新', 'Refresh') }}
        </button>
      </div>
      <div v-if="paths && file" class="paths small">
        <bdi>{{ file.path }}</bdi
        ><bdi v-if="reference">{{ reference.fasta_path }}</bdi>
      </div>
      <p v-if="!issue && !phase && !files.length" class="small muted" role="status">
        {{
          l(
            '本页没有可用的比对文件。可回到手动模式，在「基因组文件」登记原件。',
            'No available alignments on this page. Register a file in manual mode under Files.',
          )
        }}
      </p>
      <p v-else-if="!issue && !phase && !refs.length" class="small muted" role="status">
        {{
          l(
            '请先回到手动模式，在「参考基因组」中验证 FASTA。',
            'Verify a FASTA in manual mode under References first.',
          )
        }}
      </p>
      <div v-if="plan" class="preview small" data-test="assistant-qc-preview">
        <strong
          ><CheckCircle2 :size="16" aria-hidden="true" />{{
            l('序列名、长度和 M5 逐条匹配', 'Sequence names, lengths and M5 match')
          }}</strong
        >
        <bdi>{{ file?.display_name }} · {{ reference?.name }}</bdi>
        <div class="sizes">
          <span
            >{{ l('读取原件', 'Source') }}<b>{{ bytes(plan.input_bytes) }}</b></span
          >
          <span
            >{{ l('索引预计新增', 'Extra index space') }}<b>{{ bytes(plan.bytes) }}</b></span
          >
          <span
            >{{ l('原卷可用', 'Free on source volume')
            }}<b>{{ plan.available === null ? l('未知', 'Unknown') : bytes(plan.available) }}</b></span
          >
        </div>
        <span>{{
          plan.bytes
            ? l('将在原文件旁新建索引。', 'A new index will be written beside the source.')
            : l('将使用现有索引。', 'Uses the existing index.')
        }}</span>
      </div>
      <p v-if="issue" role="alert" class="notice warn small" data-test="assistant-qc-error">
        {{ problem }}
        <span v-if="issue === 'busy' || issue === 'uncertain'">{{
          l('可回到手动模式查看综合质控记录。', 'Check QC history in manual mode.')
        }}</span>
      </p>
      <p v-else-if="phase === 'checking' || phase === 'preflight'" role="status" class="small">
        {{ l('正在核对参考、索引和空间…', 'Checking reference, index and space…') }}
      </p>
      <label class="consent small">
        <input
          v-model="confirmed"
          data-test="assistant-qc-confirm"
          type="checkbox"
          :disabled="!plan || !!issue || !!phase"
        />
        {{
          l(
            '我已核对原件、参考和空间，同意运行本地质控。大文件可能需要较长时间。',
            'I checked the source, reference and space. Start local QC, which may take a while for large files.',
          )
        }}
      </label>
      <button
        type="button"
        class="btn primary"
        data-test="assistant-qc-start"
        :disabled="!canStart"
        @click="check(true)"
      >
        <Play :size="15" aria-hidden="true" />
        {{
          phase === 'done'
            ? l('已提交', 'Submitted')
            : phase === 'sending'
              ? l('正在提交…', 'Submitting…')
              : l('开始综合质控', 'Start quality check')
        }}
      </button>
    </fieldset>
  </section>
</template>

<style scoped>
.qc-action {
  min-width: 0;
  width: 100%;
  container-type: inline-size;
  overflow-wrap: anywhere;
}
.qc,
.choices,
.choices label,
.preview,
.paths {
  display: grid;
  grid-template-columns: minmax(0, 1fr);
  min-width: 0;
  gap: 10px;
}
.qc {
  margin: 0;
  padding: 14px;
  box-shadow: none;
}
.qc p {
  margin: 0;
}
legend,
.preview strong {
  display: flex;
  align-items: center;
  gap: 7px;
  color: var(--primary);
  font-weight: 650;
}
legend {
  padding: 0 5px;
}
.choices {
  grid-template-columns: repeat(2, minmax(0, 1fr));
}
.choices label {
  gap: 5px;
  font-weight: 600;
  font-size: 13px;
}
select {
  width: 100%;
  min-width: 0;
  text-overflow: ellipsis;
}
.preview {
  padding: 12px;
  gap: 6px;
  background: linear-gradient(125deg, var(--primary-soft), var(--card-2));
  border-radius: 12px;
}
.sizes {
  display: grid;
  grid-template-columns: repeat(3, minmax(0, 1fr));
  gap: 7px;
  margin: 4px 0;
  color: var(--text-2);
}
.sizes b {
  display: block;
  font-size: 15px;
  color: var(--text);
  font-variant-numeric: tabular-nums;
}
.consent {
  display: flex;
  align-items: flex-start;
  gap: 8px;
  line-height: 1.6;
}
.consent input {
  margin-top: 3px;
  flex: none;
}
.btn {
  height: auto;
  min-height: 34px;
  white-space: normal;
}
@container (max-width: 510px) {
  .choices,
  .sizes {
    grid-template-columns: minmax(0, 1fr);
  }
  .sizes span {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: 2px 8px;
  }
  .qc {
    padding: 12px;
  }
}
</style>
