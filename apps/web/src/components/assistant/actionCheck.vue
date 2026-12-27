<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, shallowRef, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { CheckCheck, FileCheck2, Fingerprint, Search } from 'lucide-vue-next'
import { api, requestId, type ApiError } from '../../api/client'
import { searchError, useFileSearch } from '../../api/fileSearch'
import type { FileDetail, FileRecord, Job } from '../../api/types'
import { useLive } from '../../stores/live'
import { bytes } from '../../utils/format'
import { isAlignment } from '../personal/delivery'
import { checkable, sameSource } from '../personal/deliveryReview'
import { actionId, actionReceipt, type CheckKind } from './action'

const props = defineProps<{ kind: CheckKind; fileIds: string[] }>()
const emit = defineEmits<{ busy: [value: boolean]; submitted: [id: string]; context: [fileIds: string[]] }>()
const { locale } = useI18n()
const en = computed(() => locale.value === 'en')
const hash = computed(() => props.kind === 'sha256')
const live = useLive()
const term = ref('')
const beginSearch = useFileSearch(term)
const records = shallowRef<FileRecord[]>([])
const picked = shallowRef<FileRecord>()
const page = ref(1)
const pages = ref(1)
const loading = ref(false)
const failed = ref(false)
const revealed = ref(false)
const agreed = ref(false)
const sending = ref(false)
watch(sending, (value) => emit('busy', value), { flush: 'sync' })
const error = ref<'stale' | 'unknown' | 'unavailable' | 'ambiguous' | ''>('')
let ticket = ''
let alive = true
let submission: AbortController | undefined
const canSubmit = computed(
  () => !!picked.value && agreed.value && !sending.value && !loading.value && !failed.value,
)
const problem = computed(() => {
  switch (error.value) {
    case 'unknown':
      return en.value
        ? 'Submission uncertain. Check Tasks first. Retrying this selection uses the same request ID.'
        : '无法确认提交结果。请先核对任务中心，原选择重试会复用同一请求编号。'
    case 'ambiguous':
      return en.value ? 'Choose one of the files for this check.' : '一次检查一份文件，请明确选择。'
    case 'unavailable':
      return en.value
        ? 'Could not start the check. Check permissions and local tools.'
        : '无法开始检查，请核对权限和本地工具。'
    default:
      return en.value
        ? 'File unavailable, changed or incompatible. Choose again.'
        : '文件不可用、已变更或格式不符，请重新选择。'
  }
})
function usable(file?: FileRecord): file is FileRecord {
  return !!file && checkable(file) && (hash.value || isAlignment(file.format))
}
function select(file?: FileRecord) {
  revealed.value = agreed.value = false
  if (file?.id !== picked.value?.id) ticket = ''
  error.value = ''
  picked.value = file
  emit('context', file ? [file.id] : [])
}
async function load(next = 1, initial = false) {
  if (!alive || sending.value) return
  const { list, signal } = beginSearch()
  loading.value = true
  failed.value = false
  agreed.value = false
  records.value = []
  try {
    const options = { page: next, page_size: 75 }
    const formats = hash.value ? [undefined] : ['bam', 'cram', 'sam']
    const batches = await Promise.all(formats.map((format) => list({ ...options, format })))
    if (signal.aborted) return
    page.value = next
    pages.value = Math.max(1, ...batches.map((batch) => Math.ceil(batch.total / options.page_size)))
    records.value = batches.flatMap((batch) => batch.items).filter(usable)
    if (initial && props.fileIds.length) {
      if (props.fileIds.length !== 1) {
        error.value = 'ambiguous'
        return
      }
      const id = props.fileIds[0]
      if (!actionId(id)) {
        error.value = 'stale'
        return
      }
      const { file } = await api.get<FileDetail>('/api/v1/files/' + id, signal)
      if (signal.aborted) return
      if (!usable(file) || file.id !== id) {
        error.value = 'stale'
        return
      }
      records.value = [file, ...records.value.filter((f) => f.id !== id)]
      select(file)
    }
  } catch {
    if (!signal.aborted) {
      if (records.value.length) error.value = 'stale'
      else failed.value = true
    }
  } finally {
    if (!signal.aborted) loading.value = false
  }
}
onMounted(() => load(1, true))
watch(
  term,
  () => {
    loading.value = false
    failed.value = false
    records.value = []
    page.value = pages.value = 1
    select()
  },
  { flush: 'sync' },
)
watch(
  () => live.filesTick,
  () => {
    if (sending.value) return
    if (picked.value) {
      select()
      error.value = 'stale'
    }
    load()
  },
)
onBeforeUnmount(() => {
  alive = false
  submission?.abort()
})
function choose(event: Event) {
  const id = (event.target as HTMLSelectElement).value
  select(records.value.find((file) => file.id === id))
}
function search(next = 1) {
  if (sending.value) return
  select()
  load(next)
}
async function submit() {
  const selected = picked.value
  if (!alive || !canSubmit.value || !selected) return
  sending.value = true
  agreed.value = false
  error.value = ''
  const owner = (submission = new AbortController())
  const timer = setTimeout(() => owner.abort(), 30000)
  const version = live.filesTick
  let dispatched = false
  try {
    const current = await api.get<FileDetail>('/api/v1/files/' + selected.id, owner.signal)
    if (!alive) return
    if (
      owner.signal.aborted ||
      version !== live.filesTick ||
      picked.value !== selected ||
      !sameSource(selected, current.file)
    ) {
      select()
      error.value = 'stale'
      return
    }
    ticket ||= requestId()
    dispatched = true
    const job = await api.post<Job>(
      '/api/v1/jobs',
      {
        kind: props.kind,
        file_id: selected.id,
        client_request_id: ticket,
      },
      owner.signal,
    )
    if (!alive) return
    if (!actionReceipt(job, props.kind, selected.id, ticket)) throw new Error()
    emit('submitted', job.id)
  } catch (cause) {
    if (!alive) return
    const code = (cause as ApiError | undefined)?.body?.code
    if (code === 'CONFLICT' || code === 'NOT_FOUND' || code === 'PATH_FORBIDDEN') {
      select()
      error.value = 'stale'
    } else error.value = dispatched ? 'unknown' : 'unavailable'
  } finally {
    clearTimeout(timer)
    sending.value = false
    if (alive && error.value === 'stale') load()
  }
}
</script>

<template>
  <fieldset class="check card" :disabled="sending" :aria-busy="sending">
    <legend class="row">
      <component :is="hash ? Fingerprint : FileCheck2" :size="19" aria-hidden="true" />
      {{ hash ? (en ? 'Calculate SHA-256' : '计算 SHA-256') : en ? 'Quick file check' : '快速检查文件' }}
    </legend>
    <p class="small muted">
      {{
        hash
          ? en
            ? 'Reads the whole file locally. Compare the result with your provider’s checksum.'
            : '会在本地完整读取文件。请把结果与交付方提供的校验值核对。'
          : en
            ? 'Checks BAM, CRAM or SAM structure. It cannot rule out internal damage.'
            : '检查 BAM、CRAM 或 SAM 的基本结构，不能排除中间内容损坏。'
      }}
    </p>
    <form class="search" @submit.prevent="search()">
      <input
        v-model="term"
        class="input"
        type="search"
        autocomplete="off"
        spellcheck="false"
        :placeholder="en ? 'Find a registered file' : '查找已登记文件'"
        :aria-label="en ? 'File name' : '文件名'"
      />
      <button type="submit" class="btn"><Search :size="15" />{{ en ? 'Find' : '查找' }}</button>
    </form>
    <label class="select-file">
      {{ en ? 'File to check' : '待检查文件' }}
      <select
        class="select"
        data-test="assistant-file"
        :disabled="loading"
        :value="picked?.id ?? ''"
        @change="choose"
      >
        <option value="">
          {{ loading ? (en ? 'Loading…' : '读取中…') : en ? 'Choose a file' : '选择一份文件' }}
        </option>
        <option v-for="f in records" :key="f.id" :value="f.id">
          {{ f.display_name }} · {{ bytes(f.byte_size) }} · #{{ f.id.slice(-8) }}
        </option>
      </select>
    </label>
    <div v-if="pages > 1" class="row wrap small">
      <button type="button" class="btn sm" :disabled="page === 1 || loading" @click="search(page - 1)">
        {{ en ? 'Back' : '上一页' }}
      </button>
      {{ page }} / {{ pages }}
      <button type="button" class="btn sm" :disabled="page === pages || loading" @click="search(page + 1)">
        {{ en ? 'Next' : '下一页' }}
      </button>
    </div>
    <div v-if="picked" class="picked">
      <bdi>{{ picked.display_name }}</bdi>
      <div class="row wrap small">
        {{ bytes(picked.byte_size) }} · {{ picked.format.toUpperCase() }}
        <button type="button" class="btn sm ghost" :aria-expanded="revealed" @click="revealed = !revealed">
          {{ revealed ? (en ? 'Hide path' : '隐藏路径') : en ? 'Check path' : '核对路径' }}
        </button>
      </div>
      <bdi v-if="revealed" class="small">{{ picked.path }}</bdi>
    </div>
    <p v-if="failed || error" class="notice warn small" data-test="assistant-error" role="alert">
      {{ failed ? searchError(locale) : problem }}
    </p>
    <p v-else-if="!loading && !records.length" class="small muted" role="status">
      {{
        en
          ? 'No available matches. Try another search or register the file first.'
          : '没有可用的匹配文件。请调整搜索条件或先登记文件。'
      }}
    </p>
    <label class="consent">
      <input type="checkbox" data-test="assistant-confirm" v-model="agreed" :disabled="!picked || loading" />
      {{
        en ? 'I checked the selection and authorize this local read.' : '我已核对所选文件，允许本次本地读取。'
      }}
    </label>
    <button
      type="button"
      class="btn primary"
      data-test="assistant-submit"
      :disabled="!canSubmit"
      @click="submit"
    >
      <CheckCheck :size="16" />{{
        sending ? (en ? 'Submitting…' : '正在提交…') : en ? 'Start check' : '开始检查'
      }}
    </button>
  </fieldset>
</template>

<style scoped>
.check,
.select-file,
.picked {
  display: grid;
  grid-template-columns: minmax(0, 1fr);
  gap: 10px;
  min-width: 0;
}
.check {
  margin: 0;
  padding: 14px;
}
legend {
  color: var(--primary);
  font-weight: 650;
  padding: 0 6px;
}
.search {
  display: grid;
  grid-template-columns: minmax(0, 1fr) auto;
  gap: 8px;
  min-width: 0;
}
.select-file {
  font-size: 13px;
  font-weight: 600;
  gap: 5px;
}
.picked {
  gap: 3px;
  border-radius: 9px;
  padding: 9px 12px;
  background: var(--primary-soft);
}
.consent {
  display: flex;
  align-items: flex-start;
  gap: 8px;
  font-size: 13px;
  line-height: 1.6;
}
.consent input {
  margin-top: 3px;
}
p {
  margin: 0;
}
</style>
