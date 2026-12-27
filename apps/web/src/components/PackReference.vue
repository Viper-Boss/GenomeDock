<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { computed, nextTick, onActivated, onBeforeUnmount, onDeactivated, ref, shallowRef, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { CircleCheck, Eye, EyeOff, FilePlus2, RefreshCw } from 'lucide-vue-next'
import { api, type ApiError } from '../api/client'
import type { Job, ReferenceRecord } from '../api/types'
import { useLive, latestJob } from '../stores/live'
import JobAction from './JobAction.vue'
import JobProgress from './JobProgress.vue'
import JobState from './JobState.vue'
import PathPicker from './PathPicker.vue'

const props = defineProps<{
  disabled?: boolean
  records: ReferenceRecord[]
  selected: string
  align?: boolean
}>()
const emit = defineEmits<{ lock: [boolean]; choose: [string]; refresh: [] }>()
const { locale } = useI18n()
const l = (zh: string, en: string) => (locale.value === 'en' ? en : zh)
const live = useLive()
const trigger = ref<HTMLButtonElement>()
const open = ref(false)
const picking = ref(false)
const path = ref('')
const revealPath = ref(false)
const replacing = ref(false)
const sending = ref(false)
const error = ref('')
const referenceId = ref('')
const job = shallowRef<Job>()
const busy = ref(false)
const fileName = computed(() => path.value.split(/[\\/]/).pop())
const record = computed(() =>
  props.records.find((r) => r.id === referenceId.value && r.validation_status === 'verified'),
)
const completed = computed(() => job.value?.state === 'completed')
const stopped = computed(() => job.value && ['failed', 'interrupted', 'cancelled'].includes(job.value.state))
const active = computed(() => !!job.value && !completed.value && !stopped.value)
const compatible = computed(
  () =>
    record.value &&
    (!props.align || (record.value.total_length > 0 && record.value.total_length <= 4_000_000_000)),
)
const canChoose = computed(() => completed.value && compatible.value && !props.disabled)
const validId = (s: unknown) => typeof s === 'string' && /^[A-Za-z0-9_-]{1,128}$/.test(s)
let polling = 0
let timer: number | undefined
let request: AbortController | undefined
let visible = true
let alive = true

function stopPolling() {
  polling++
  if (timer !== undefined) window.clearTimeout(timer)
  timer = undefined
  request?.abort()
  request = undefined
  busy.value = false
}
function setLock(value: boolean) {
  emit('lock', value)
}
function reset() {
  if (sending.value) return
  stopPolling()
  picking.value = false
  open.value = false
  path.value = ''
  replacing.value = false
  job.value = undefined
  error.value = ''
  referenceId.value = ''
  setLock(false)
  void nextTick(() => trigger.value?.focus())
}
function begin() {
  if (props.disabled || sending.value) return
  if (open.value) return reset()
  open.value = true
  setLock(true)
}
function chooseFile() {
  if (props.disabled || picking.value || sending.value || job.value) return
  // A cancelled replacement must never leave a previously staged namesake
  // ready to import. The verified reference belongs to the parent form.
  replacing.value = !!path.value
  path.value = ''
  revealPath.value = false
  error.value = ''
  picking.value = true
}
function picked(paths: string[]) {
  if (!visible || !alive || !picking.value || !open.value || !paths.length || sending.value) return
  replacing.value = false
  error.value = ''
  path.value = ''
  if (paths.length !== 1 || !paths[0] || /[\u0000-\u001f\u007f]/.test(paths[0])) {
    error.value = 'format'
    return
  }
  path.value = paths[0]
}
function accept(event: Job) {
  if (
    !visible ||
    !alive ||
    !job.value ||
    job.value.id !== event.id ||
    event.kind !== 'reference_import' ||
    event.params?.reference_id !== referenceId.value
  )
    return false
  if (completed.value || stopped.value) return true
  job.value = latestJob(job.value, event)
  error.value = ''
  if (!active.value) {
    stopPolling()
    if (completed.value) emit('refresh')
  }
  return true
}
function schedule() {
  if (!visible || !alive || !active.value || timer !== undefined || busy.value) return
  timer = window.setTimeout(
    () => {
      timer = undefined
      void refresh()
    },
    live.connected ? 8000 : 2000,
  )
}
async function refresh() {
  if (!alive || !visible || busy.value || !job.value) return
  if (completed.value) {
    emit('refresh')
    return
  }
  if (!active.value) return
  stopPolling()
  const revision = polling
  request = new AbortController()
  busy.value = true
  try {
    const response = await api.get<Job>('/api/v1/jobs/' + job.value.id, request.signal)
    if (polling === revision && !accept(response)) error.value = 'refresh'
  } catch {
    if (polling === revision) error.value = 'refresh'
  } finally {
    if (polling === revision) {
      busy.value = false
      request = undefined
      if (!error.value) schedule()
    }
  }
}
async function submit() {
  if (
    !alive ||
    !visible ||
    !open.value ||
    props.disabled ||
    picking.value ||
    sending.value ||
    !path.value ||
    job.value
  )
    return
  revealPath.value = false
  sending.value = true
  error.value = ''
  setLock(true)
  try {
    const result = await api.post<{ reference: ReferenceRecord; job: Job }>('/api/v1/references/import', {
      path: path.value,
    })
    if (!alive) return
    if (
      !validId(result?.reference?.id) ||
      !validId(result.job?.id) ||
      result.job.kind !== 'reference_import' ||
      result.job.params?.reference_id !== result.reference.id
    )
      throw Error()
    referenceId.value = result.reference.id
    job.value = result.job
    path.value = ''
    if (completed.value) emit('refresh')
    else if (visible && active.value) void refresh()
  } catch (e) {
    if (!alive) return
    const code = (e as ApiError | null)?.body?.code
    error.value =
      code === 'OUTPUT_EXISTS' || code === 'CONFLICT' || code === 'IN_USE'
        ? 'exists'
        : code === 'FORMAT_UNSUPPORTED' || code === 'INVALID_INPUT'
          ? 'format'
          : code === 'PATH_FORBIDDEN'
            ? 'denied'
            : code === 'DISK_SPACE_LOW'
              ? 'space'
              : 'uncertain'
    path.value = ''
  } finally {
    if (alive) sending.value = false
  }
}
function useImported() {
  if (!canChoose.value || !record.value) return
  emit('choose', record.value.id)
  reset()
}
watch(
  () => (job.value?.id ? live.jobs[job.value.id] : undefined),
  (e) => {
    if (e) accept(e)
  },
)
watch(
  () => live.reconnectTick,
  () => {
    if (active.value) void refresh()
  },
)
onDeactivated(() => {
  visible = false
  picking.value = false
  path.value = ''
  replacing.value = false
  stopPolling()
})
onActivated(() => {
  visible = true
  if (active.value) void refresh()
})
onBeforeUnmount(() => {
  alive = false
  stopPolling()
  path.value = ''
})
</script>
<template>
  <div class="fasta-inline">
    <button
      type="button"
      class="btn sm"
      ref="trigger"
      data-test="fasta-import"
      :disabled="disabled || sending"
      :aria-expanded="open"
      @click="begin"
    >
      <FilePlus2 :size="15" aria-hidden="true" />{{
        open ? l('收起导入', 'Close import') : l('导入本地 FASTA', 'Import local FASTA')
      }}
    </button>
    <section v-if="open" class="panel small" :aria-label="l('导入本地参考', 'Import a local reference')">
      <template v-if="!job">
        <p>
          {{
            l(
              '先登记并验证参考，不会自动开始打包。FASTA 旁可能新建 .fai 索引，压缩参考会解压到参考库。请留出空间。',
              'Import and verify the reference first. Packing stays manual. An .fai may be written beside the FASTA. Compressed references expand into the library and require extra space.',
            )
          }}
        </p>
        <div class="row wrap">
          <button
            type="button"
            class="btn sm"
            data-test="fasta-pick"
            :disabled="disabled || picking || sending"
            @click="chooseFile"
          >
            {{ path ? l('重新选择', 'Select again') : l('选择 FASTA 文件', 'Choose FASTA file') }}
          </button>
          <bdi v-if="fileName">{{ fileName }}</bdi>
          <button
            v-if="path && !sending"
            type="button"
            class="btn sm"
            data-test="fasta-path-toggle"
            :aria-expanded="revealPath"
            @click="revealPath = !revealPath"
            @keydown.esc="revealPath = false"
          >
            <component :is="revealPath ? EyeOff : Eye" :size="14" aria-hidden="true" />
            {{ revealPath ? l('隐藏路径', 'Hide path') : l('核对来源路径', 'Check source path') }}
          </button>
          <button
            v-if="path"
            type="button"
            class="btn primary sm"
            data-test="fasta-submit"
            :disabled="disabled || sending || picking"
            @click="submit"
          >
            {{ sending ? l('正在登记…', 'Submitting…') : l('导入并校验', 'Import and verify') }}
          </button>
        </div>
        <code v-if="path && revealPath" class="source-path" data-test="fasta-source-path" dir="auto">{{
          path
        }}</code>
        <p v-if="replacing && !picking" role="status">
          {{
            l(
              '已清空待导入的文件，已选参考不变。',
              'Pending file cleared. Your reference selection is unchanged.',
            )
          }}
        </p>
      </template>
      <template v-else>
        <div class="row wrap" role="status">
          <b>FASTA · #{{ referenceId.slice(-8) }}</b>
          <JobState :state="job.state" />
          <button
            v-if="active || (completed && !record)"
            type="button"
            class="btn sm"
            data-test="fasta-refresh"
            :aria-disabled="busy"
            @click="refresh"
          >
            <RefreshCw :size="13" aria-hidden="true" />{{ l('刷新', 'Refresh') }}
          </button>
          <JobAction v-if="active" :job="job" @updated="accept" />
        </div>
        <JobProgress v-if="active" :job="job" />
        <p v-if="active">
          {{
            l(
              '可在这里等待。收起后任务继续，进度可在任务中心查看。',
              'Wait here or close this panel. The task will continue in Jobs.',
            )
          }}
        </p>
        <p v-else-if="stopped" role="status">
          {{
            l(
              '参考未通过验证。请在任务中心查看情况，原有选择未变。',
              'Reference verification did not finish successfully. Review Jobs. Your previous selection is unchanged.',
            )
          }}
        </p>
        <p v-else-if="completed && !record" role="status">
          {{
            l(
              '正在核对参考库。若参考已移除，请重新导入。',
              'Checking the library. Import again if this reference has been removed.',
            )
          }}
        </p>
        <div v-else-if="completed && record" class="row wrap">
          <CircleCheck :size="16" class="success" aria-hidden="true" />
          <bdi>{{ record.name }} · {{ record.total_length.toLocaleString() }} bp</bdi>
          <button
            v-if="canChoose"
            class="btn sm primary"
            data-test="fasta-choose"
            type="button"
            @click="useImported"
          >
            {{
              selected === record.id
                ? l('保留此参考', 'Keep this reference')
                : l('使用这份参考', 'Use this reference')
            }}
          </button>
          <span v-else-if="!compatible">{{
            l(
              '超出参考压缩支持的长度，仍可用于记录 ZIP 指纹。',
              'Outside the CRAM length range. Available for ZIP metadata.',
            )
          }}</span>
        </div>
      </template>
      <p v-if="error" role="alert" class="notice err">
        {{
          error === 'exists'
            ? l(
                '参考或输出可能已存在。请在参考库核对。',
                'Reference or output may already exist. Check the library.',
              )
            : error === 'format'
              ? l('请选择一份有效的 FASTA 文件。', 'Choose one valid FASTA file.')
              : error === 'denied'
                ? l('请检查目录权限。', 'Check folder permissions.')
                : error === 'space'
                  ? l('空间不足，请先释放空间。', 'Free up disk space first.')
                  : error === 'refresh'
                    ? l(
                        '状态未能更新，请刷新或到任务中心核对。',
                        'Status unavailable. Refresh or check Jobs.',
                      )
                    : l(
                        '未确认导入结果。请先在任务中心核对，以免重复提交。',
                        'Import not confirmed. Check Jobs before trying again.',
                      )
        }}
      </p>
      <div class="row wrap">
        <button type="button" class="btn sm" :disabled="sending" data-test="fasta-close" @click="reset">
          {{
            active
              ? l('后台继续验证', 'Continue in background')
              : l('返回原选择', 'Back to previous selection')
          }}
        </button>
        <router-link v-if="job" :to="{ path: '/jobs', query: { id: job.id } }"
          >{{ l('任务详情', 'Task details') }} ↗</router-link
        >
      </div>
    </section>
    <PathPicker
      v-if="picking"
      allow-local-paths
      :allowed-suffixes="[
        'fa',
        'fna',
        'fasta',
        'fa.gz',
        'fna.gz',
        'fasta.gz',
        'fa.bgz',
        'fna.bgz',
        'fasta.bgz',
      ]"
      :multiple="false"
      :title="l('选择本地参考 FASTA', 'Choose local reference FASTA')"
      :filter-ext="['fa', 'fasta', 'fna', 'gz', 'bgz']"
      @pick="picked"
      @close="picking = false"
    />
  </div>
</template>
<style scoped>
.fasta-inline {
  display: grid;
  justify-items: start;
  gap: 8px;
  min-width: 0;
}
.panel {
  display: grid;
  gap: 10px;
  width: 100%;
  min-width: 0;
  box-sizing: border-box;
  padding: 12px;
  background: var(--primary-soft);
  border: 1px solid var(--border);
  border-radius: 12px;
  line-height: 1.65;
  overflow-wrap: anywhere;
}
.panel p {
  margin: 0;
}
.panel bdi {
  min-width: 0;
  word-break: break-word;
}
.source-path {
  min-width: 0;
  white-space: pre-wrap;
  overflow-wrap: anywhere;
}
.success {
  color: var(--success);
}
.btn[aria-disabled='true'] {
  opacity: 0.6;
  cursor: wait;
}
</style>
