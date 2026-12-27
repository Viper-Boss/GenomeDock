<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onDeactivated, onMounted, ref, shallowRef, watch } from 'vue'
import { FileSearch } from 'lucide-vue-next'
import { useI18n } from 'vue-i18n'
import type { Job } from '../api/types'
import { api, type ApiError } from '../api/client'

type Status = 'present' | 'absent' | 'unknown'
interface Observation {
  directory: string
  output_name: string
  output_status: Status
  index_status: Status | null
}

const props = defineProps<{ job: Job }>()
const { locale } = useI18n()
const l = (zh: string, en: string) => (locale.value === 'en' ? en : zh)
const enabled = computed(
  () =>
    ['reads_zip', 'instrument_zip', 'reads_cram'].includes(props.job.kind) &&
    ['failed', 'interrupted', 'cancelled'].includes(props.job.state) &&
    typeof props.job.id === 'string' &&
    /^[A-Za-z0-9_-]{1,128}$/.test(props.job.id),
)
const cram = computed(() => props.job.kind === 'reads_cram')
const observation = shallowRef<Observation>()
const inspectButton = ref<HTMLButtonElement>()
const showing = ref(false)
const busy = ref(false)
const failure = ref<'access' | 'stale' | 'unavailable'>()
const expanded = computed(() => !!observation.value || !!failure.value || busy.value)
const statusLabel = (value: Status) =>
  value === 'present'
    ? l('有同名文件', 'File with this name found')
    : value === 'absent'
      ? l('检查时未找到', 'Not found at check time')
      : l('无法确定', 'Unknown')
const safeText = (s: unknown) =>
  typeof s === 'string' && s.length > 0 && !/[\p{Cc}\p{Cf}\p{Zl}\p{Zp}\uFFFD]/u.test(s)
function valid(row: Observation) {
  const statuses = ['present', 'absent', 'unknown']
  return (
    !!row &&
    statuses.includes(row.output_status) &&
    (cram.value ? statuses.includes(row.index_status ?? '') : row.index_status === null) &&
    safeText(row.directory) &&
    safeText(row.output_name) &&
    !/[\\/:]/.test(row.output_name) &&
    row.output_name.toLowerCase().endsWith(cram.value ? '.cram' : '.zip')
  )
}

let request: AbortController | undefined
function reset() {
  request?.abort()
  request = undefined
  busy.value = false
  observation.value = undefined
  failure.value = undefined
  showing.value = false
}
function close() {
  if (!expanded.value) return
  reset()
  void nextTick(() => inspectButton.value?.focus())
}
function visibility() {
  if (document.hidden) reset()
}
onMounted(() => document.addEventListener('visibilitychange', visibility))
onBeforeUnmount(() => {
  document.removeEventListener('visibilitychange', visibility)
  reset()
})
onDeactivated(reset)
watch([() => props.job.id, () => props.job.kind, () => props.job.state], reset, { flush: 'sync' })

async function inspect() {
  if (!enabled.value || busy.value) return
  reset()
  const controller = new AbortController()
  request = controller
  busy.value = true
  try {
    const row = await api.post<Observation>(
      '/api/v1/jobs/' + props.job.id + '/archive-inspection',
      {},
      controller.signal,
    )
    if (controller.signal.aborted) return
    if (!valid(row)) throw new Error()
    observation.value = row
  } catch (e) {
    if (controller.signal.aborted) return
    const status = (e as ApiError | null)?.status
    failure.value = status === 403 ? 'access' : status === 404 || status === 409 ? 'stale' : 'unavailable'
  } finally {
    if (!controller.signal.aborted) {
      busy.value = false
      request = undefined
    }
  }
}
</script>

<template>
  <section
    v-if="enabled"
    id="archive-inspection"
    class="inspection small"
    :aria-label="l('核对输出', 'Check outputs')"
    @keydown.esc="close"
  >
    <button
      id="archive-inspect"
      type="button"
      ref="inspectButton"
      class="btn sm"
      :aria-expanded="expanded"
      :aria-disabled="busy"
      @click="inspect"
    >
      <FileSearch :size="15" aria-hidden="true" />
      {{
        busy
          ? l('正在核对…', 'Checking…')
          : expanded
            ? l('再次核对', 'Check again')
            : l('核对输出', 'Check outputs')
      }}
    </button>
    <button v-if="expanded" type="button" class="btn sm ghost" id="archive-inspect-close" @click="close">
      {{ busy ? l('取消核对', 'Cancel check') : l('收起', 'Close') }}
    </button>
    <p>
      {{
        l(
          '只检查预定文件名是否存在，不扫描目录或删除文件。',
          'Only checks the expected file names. No directory scan or deletion.',
        )
      }}
    </p>
    <div v-if="failure" id="archive-inspect-error" class="notice err" role="alert">
      {{
        failure === 'access'
          ? l(
              '无法访问输出目录，请检查授权和读取权限。',
              'Cannot access the output folder. Check authorization and read permissions.',
            )
          : failure === 'stale'
            ? l(
                '任务不存在或状态已改变，请刷新任务列表。',
                'Task missing or its state has changed. Refresh Jobs.',
              )
            : l('未能核对输出，请稍后重试。', 'Could not check the outputs. Try again later.')
      }}
    </div>
    <div v-if="observation" id="archive-observation">
      <div role="status" aria-atomic="true">
        <dl>
          <div data-file="output" :data-status="observation.output_status">
            <dt>{{ cram ? 'CRAM' : 'ZIP' }}</dt>
            <dd>{{ statusLabel(observation.output_status) }}</dd>
          </div>
          <div v-if="observation.index_status" data-file="index" :data-status="observation.index_status">
            <dt>CRAI</dt>
            <dd>{{ statusLabel(observation.index_status) }}</dd>
          </div>
        </dl>
        <p>
          {{
            l(
              '仅反映检查时的情况。同名文件可能来自其他任务，不能据此判断归属或完整性。',
              'This is a snapshot. A matching name proves neither which task created the file nor that it is complete.',
            )
          }}
        </p>
      </div>
      <button
        id="archive-show-location"
        type="button"
        class="btn sm"
        :aria-expanded="showing"
        @click="showing = !showing"
      >
        {{
          showing
            ? l('隐藏名称与目录', 'Hide names and folder')
            : l('查看名称与目录', 'Show names and folder')
        }}
      </button>
      <div v-if="showing" class="location" translate="no">
        <bdi>{{ observation.directory }}</bdi>
        <bdi>{{ observation.output_name }}</bdi>
        <bdi v-if="cram">{{ observation.output_name }}.crai</bdi>
      </div>
    </div>
    <p v-if="expanded">
      {{
        l(
          '重试不会覆盖同名文件。请先核实，必要时另取文件名新建任务。强制退出可能留下 .reads-part-* 临时目录，请勿仅凭名字删除。',
          'Retry will not overwrite existing files. Check them first and start a new task with a different name if needed. A forced exit may leave .reads-part-* folders. Never delete by name alone.',
        )
      }}
    </p>
  </section>
</template>

<style scoped>
.inspection {
  min-width: 0;
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
  padding: 12px;
  background: var(--card-2);
  border-radius: 12px;
  line-height: 1.6;
  overflow-wrap: anywhere;
}
.inspection > :is(div, p) {
  width: 100%;
  min-width: 0;
}
.inspection p,
dl,
dd {
  margin: 0;
}
p {
  color: var(--text-2);
}
#archive-observation {
  display: grid;
  gap: 8px;
  grid-template-columns: minmax(0, 1fr);
  justify-items: start;
}
dl,
dl > div {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
}
dl {
  margin-bottom: 8px;
}
dl > div {
  background: var(--card);
  padding: 4px 8px;
  border-radius: 8px;
}
dt {
  font-weight: 650;
}
[data-status='unknown'] dd {
  color: var(--warning);
}
.location {
  display: grid;
  gap: 4px;
  min-width: 0;
  max-width: 100%;
  font-family: monospace;
  white-space: pre-wrap;
}
</style>
