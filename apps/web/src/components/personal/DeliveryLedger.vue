<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, ref, shallowRef, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import {
  ArrowDown,
  CircleCheck,
  CircleX,
  Clock3,
  FileQuestion,
  ListChecks,
  Pause,
  ShieldCheck,
} from 'lucide-vue-next'
import { request } from '../../api/client'
import type { FileDetail } from '../../api/types'
import { bytes } from '../../utils/format'
import JobProgress from '../JobProgress.vue'
import JobState from '../JobState.vue'
import { DELIVERY_QUEUE_LIMIT, useDeliveryQueue } from './deliveryQueue'
import { sameSource, type DeliveryRow } from './deliveryReview'

const props = defineProps<{
  rows: DeliveryRow[]
  revision: number
  disabled: boolean
  issues: number
  error: boolean
}>()
const emit = defineEmits<{
  lock: [value: boolean]
  result: [id: string, actual: string, task: string]
  jump: [number: number, from: EventTarget | null]
  stale: [id: string]
}>()
const { locale } = useI18n()
const l = (zh: string, en: string) => (locale.value === 'en' ? en : zh)
const ready = computed(() => props.rows.filter((r) => r.status === 'pending'))
const matches = computed(() => props.rows.filter((r) => r.status === 'match'))
const mismatches = computed(() => props.rows.filter((r) => r.status === 'mismatch'))
const unresolved = computed(
  () => props.rows.length - ready.value.length - matches.value.length - mismatches.value.length,
)
const cards = computed(() => [
  { key: 'pending', count: ready.value.length, title: l('待核对', 'Ready'), icon: Clock3 },
  { key: 'match', count: matches.value.length, title: l('一致', 'Matched'), icon: CircleCheck },
  { key: 'mismatch', count: mismatches.value.length, title: l('不一致', 'Mismatch'), icon: CircleX },
  { key: 'missing', count: unresolved.value, title: l('需补充', 'Needs review'), icon: FileQuestion },
])
const plan = computed(() => ready.value.slice(0, DELIVERY_QUEUE_LIMIT))
const size = computed(() => plan.value.reduce((s, r) => s + r.file.byte_size, 0))
const review = shallowRef<DeliveryRow[]>([])
const reviewing = computed(() => review.value.length > 0)
const confirmed = ref(false)
const button = ref<HTMLButtonElement>()
const question = ref<HTMLInputElement>()
const message = ref<HTMLElement>()
const { state, busy, currentId, job, total, matched, run, stop, reset } = useDeliveryQueue({
  async valid(id, signal) {
    const row = props.rows.find((r) => r.file.id === id)
    if (!row || row.status !== 'pending') return false
    const now = await request<FileDetail>('GET', '/api/v1/files/' + encodeURIComponent(id), undefined, signal)
    const latest = props.rows.find((r) => r.file.id === id)
    return (
      !signal.aborted &&
      latest?.status === 'pending' &&
      latest.expected === row.expected &&
      sameSource(row.file, latest.file) &&
      sameSource(row.file, now?.file)
    )
  },
  result(id, actual) {
    if (job.value) emit('result', id, actual, job.value.id)
  },
})
const locked = computed(() => busy.value || reviewing.value || state.value === 'uncertain')
watch(locked, (value) => emit('lock', value), { flush: 'sync' })
onBeforeUnmount(() => emit('lock', false))
const canReview = computed(
  () => !props.disabled && !props.error && !locked.value && !mismatches.value.length && !!plan.value.length,
)
const current = computed(() => props.rows.find((r) => r.file.id === currentId.value))
const warning = computed(() => !['idle', 'running', 'stopping', 'stopped', 'completed'].includes(state.value))
const status = computed(() => {
  if (busy.value) return 'running'
  if (state.value === 'completed') return 'complete'
  if (state.value === 'mismatch' || state.value === 'stopped' || state.value === 'idle') return state.value
  return 'error'
})
const reason = computed(
  () =>
    ({
      idle: '',
      running: l('正在逐份核对', 'Checking one file at a time'),
      stopping: l(
        '等待已提交任务结束，后续不会提交。',
        'Waiting for the submitted task. Nothing else will start.',
      ),
      stopped: l('已停止后续核对。可再次预览余项。', 'Stopped. Review the remaining files to continue.'),
      completed: l('本批核对完成', 'Batch complete'),
      failed: l('任务失败，已停止。请到任务中心查看原因。', 'Task failed. Check the reason in Tasks.'),
      cancelled: l('任务已取消，后续未提交。', 'Task cancelled. Remaining files were not submitted.'),
      interrupted: l('任务中断，后续未提交。', 'Task interrupted. Remaining files were not submitted.'),
      mismatch: l(
        '发现不一致，已停止。请核对原文件和交付清单。',
        'Mismatch. Stopped to let you review the original and the list.',
      ),
      invalid: l('核对列表无效，请重新检查所选文件。', 'Invalid list. Check selected files again.'),
      uncertain: l(
        '任务状态不明，已停止提交。重试前请到任务中心确认是否仍在运行。',
        'Task status unknown. Check Tasks for running jobs before retrying.',
      ),
      conflict: l(
        '文件已变化或无法读取，已停止。请核对原件和权限。如需使用新版，请用新路径登记。',
        'Stopped. Check the original file and permissions. Register a new version at a different path.',
      ),
      changed: l(
        '无法确认文件登记与检查时相同。请重新检查所选文件。',
        'Cannot confirm the same file registration. Check the selection again.',
      ),
    })[state.value],
)
function clearReview() {
  confirmed.value = false
  review.value = []
}
function resetSettled() {
  if (busy.value || state.value === 'uncertain') return
  clearReview()
  reset()
}
watch(() => props.revision, resetSettled)
async function showReview() {
  if (!canReview.value) return
  reset()
  confirmed.value = false
  review.value = plan.value.slice()
  await nextTick()
  question.value?.focus()
}
async function cancel() {
  clearReview()
  await nextTick()
  button.value?.focus()
}
async function start() {
  if (!confirmed.value || !reviewing.value || props.disabled || props.error || busy.value) return
  const items = review.value
  if (
    items.length !== plan.value.length ||
    items.some((r, i) => {
      const now = plan.value[i]
      return r.expected !== now.expected || !sameSource(r.file, now.file)
    }) ||
    mismatches.value.length
  )
    return cancel()
  // Acquire the run lock synchronously before releasing the review lock.
  const running = run(
    items.map(({ file, expected }) => ({ id: file.id, expected })),
    confirmed.value,
  )
  clearReview()
  await nextTick()
  message.value?.focus()
  await running
  if ((state.value === 'changed' || state.value === 'conflict') && currentId.value)
    emit('stale', currentId.value)
}
</script>

<template>
  <section
    class="ledger card"
    data-test="delivery-ledger"
    :aria-label="l('交付校验', 'Delivery verification')"
  >
    <div class="row wrap heading">
      <span class="symbol"><ShieldCheck :size="20" aria-hidden="true" /></span>
      <h3>{{ l('校验值核对', 'Checksum review') }}</h3>
      <span class="spacer" />
      <span class="meta">{{ l('已选', 'Selected') }} {{ rows.length }} · SHA-256</span>
    </div>
    <div
      class="tiles"
      data-test="delivery-summary"
      :data-total="rows.length"
      :data-ready="ready.length"
      :data-matched="matches.length"
      :data-mismatch="mismatches.length"
      aria-live="polite"
    >
      <div v-for="card in cards" :key="card.key" :class="['tile', card.count ? card.key : 'zero']">
        <div class="row">
          <component :is="card.icon" :size="16" aria-hidden="true" /><span>{{ card.title }}</span>
        </div>
        <b>{{ card.count }}</b>
      </div>
    </div>
    <div class="entry">
      <slot />
      <p>
        {{
          l(
            '交付方清单和手填值仅在本页比对。计算结果会保存在本地任务和文件记录中。',
            'Supplier lists and manual entries stay on this page. Computed hashes are saved in local tasks and file records.',
          )
        }}
      </p>
    </div>

    <div
      v-if="state !== 'idle'"
      ref="message"
      data-test="delivery-state"
      :data-status="status"
      :class="['status', { warning, done: state === 'completed' }]"
      role="status"
      tabindex="-1"
    >
      <div class="row wrap">
        <strong>{{ reason }}</strong>
        <span v-if="current && state !== 'completed' && state !== 'stopped'"
          >#{{ current.number }} · <bdi>{{ current.file.display_name }}</bdi></span
        >
        <span class="spacer" />
        <span>{{ l('本批一致', 'Matched in batch') }} {{ matched }} / {{ total }}</span>
      </div>
      <div v-if="busy && job" class="progress-row">
        <JobState :state="job.state" />
        <JobProgress :job="job" />
      </div>
      <div v-if="busy || warning" class="row wrap">
        <button
          v-if="busy"
          data-test="delivery-stop"
          class="btn sm"
          :disabled="state === 'stopping'"
          @click="stop"
        >
          <Pause :size="14" />{{ l('停止后续', 'Stop after current') }}
        </button>
        <RouterLink :to="job ? { path: '/jobs', query: { id: job.id } } : '/jobs'">
          <template v-if="job">#{{ job.id.slice(0, 8) }} · </template
          >{{ l('查看或取消当前任务', 'View or cancel in Tasks') }}</RouterLink
        >
        <button v-if="state === 'uncertain'" data-test="delivery-unlock" class="btn sm" @click="reset">
          {{ l('已核实任务状态', 'I checked the task status') }}
        </button>
      </div>
    </div>

    <div v-if="reviewing" class="review" @keydown.esc.prevent="cancel">
      <div class="row wrap">
        <strong>{{ l('本次将按顺序读取', 'Read in this order') }} · {{ review.length }}</strong
        ><span class="spacer" />{{ bytes(size) }}
      </div>
      <ol :aria-label="l('核对顺序', 'Verification order')">
        <li v-for="row in review" :key="row.file.id">
          <span>#{{ row.number }}</span>
          <span class="filename"
            ><bdi>{{ row.file.display_name }}</bdi>
            <small v-if="row.duplicate">{{ row.duplicate }}</small></span
          >
          <small>{{ bytes(row.file.byte_size) }}</small>
        </li>
      </ol>
      <p v-if="props.issues || unresolved || ready.length > review.length" class="attention">
        {{ l('问题行', 'Flagged lines') }} {{ issues }} · {{ l('需补充的文件', 'Files needing review') }}
        {{ unresolved }} · {{ l('留待下一批', 'Deferred') }} {{ ready.length - review.length }}
      </p>
      <p>
        {{
          l(
            '大文件可能耗时较长。遇到不一致或异常即停止后续提交。离开此页后，已提交的任务继续运行，未提交的文件将留待重新选择。',
            'Large files may take time. A mismatch or error stops the batch. Leaving this view stops further submissions. Submitted jobs continue.',
          )
        }}
      </p>
      <label
        ><input ref="question" v-model="confirmed" data-test="delivery-confirm" type="checkbox" />
        {{
          l('我已核对列表，同意完整读取以上文件', 'I reviewed the list and agree to read these files in full')
        }}
      </label>
      <div class="row wrap">
        <button
          data-test="delivery-start"
          class="btn primary"
          :disabled="!confirmed || disabled || error"
          @click="start"
        >
          {{ l('开始核对', 'Start checks') }}
        </button>
        <button class="btn" data-test="delivery-back" @click="cancel">{{ l('返回修改', 'Go back') }}</button>
      </div>
    </div>
    <div v-else-if="!busy && state !== 'uncertain'" class="actions row wrap">
      <div class="advice">
        <p v-if="error" class="attention">
          {{ l('清单不可用，请展开后修正或清空。', 'Open the list to fix or clear it before proceeding.') }}
        </p>
        <p v-else-if="mismatches.length" class="attention">
          {{
            l(
              '请先核对不一致的文件。更正清单后会用本页已算出的值重新比对。',
              'Review mismatches first. Replacing the list reuses results from this view.',
            )
          }}
        </p>
        <p v-else-if="ready.length">
          {{ l('本批将读取', 'Next batch') }} {{ plan.length }} / {{ ready.length }} ·
          <strong>{{ bytes(size) }}</strong>
          <span v-if="ready.length > DELIVERY_QUEUE_LIMIT">
            · {{ l('每批最多', 'Batch limit') }} {{ DELIVERY_QUEUE_LIMIT }}</span
          >
        </p>
        <p v-else-if="unresolved && issues">
          {{
            l(
              '请查看清单中的问题行。点文件编号可定位，有同名歧义时请分开核对。',
              'Review the flagged lines. Select a file number to locate it. Check files with the same name separately.',
            )
          }}
        </p>
        <p v-else-if="unresolved">
          {{
            l(
              '请导入清单，或在下方文件旁手动填写校验值。',
              'Load a list or enter checksums beside the files below.',
            )
          }}
        </p>
        <p v-else>
          {{
            l(
              '本页计算时，所选文件与提供值一致。文件变化后请重新检查，交付范围和数据质量需另行核实。',
              'Files matched at the time of these checks. Recheck after changes. Review delivery scope and data quality separately.',
            )
          }}
        </p>
        <p v-if="issues && !error" class="attention">
          {{ l('清单仍有待核对的行', 'List entries needing review') }} · {{ issues }}
        </p>
      </div>
      <button
        v-if="mismatches.length"
        class="btn sm"
        @click="emit('jump', mismatches[0].number, $event.currentTarget)"
      >
        <ArrowDown :size="15" />{{ l('查看不一致', 'See mismatch') }}
      </button>
      <button
        v-else-if="ready.length"
        ref="button"
        data-test="delivery-review"
        class="btn primary"
        :disabled="!canReview"
        @click="showReview"
      >
        <ListChecks :size="17" />{{ l('预览批量核对', 'Review batch') }}
      </button>
    </div>
    <slot name="report" />
  </section>
</template>

<style scoped>
.ledger,
.review,
.status {
  display: grid;
  grid-template-columns: minmax(0, 1fr);
  gap: 14px;
  overflow-wrap: anywhere;
}
.ledger {
  font-size: 0.88rem;
}
h3,
p {
  margin: 0;
}
h3 {
  font-size: 1rem;
}
p,
.meta,
small {
  line-height: 1.6;
  font-size: 0.82rem;
  color: var(--text-2);
}
.symbol {
  display: grid;
  place-items: center;
  width: 34px;
  height: 34px;
  color: var(--primary);
  background: var(--primary-soft);
  border-radius: 11px;
}
.tiles {
  display: grid;
  grid-template-columns: repeat(4, minmax(0, 1fr));
  gap: 10px;
  font-variant-numeric: tabular-nums;
}
.tile {
  display: flex;
  align-items: center;
  justify-content: space-between;
  flex-wrap: wrap;
  gap: 6px;
  padding: 11px 14px;
  border-radius: 12px;
  font-size: 0.82rem;
  font-weight: 600;
}
.tile b {
  font-size: 1.34rem;
  line-height: 1.2;
}
.tile .row {
  gap: 5px;
}
.tile svg {
  flex: none;
}
.zero {
  background: var(--card-2);
  color: var(--text-2);
}
.pending {
  color: var(--primary);
  background: var(--primary-soft);
}
.match,
.status.done {
  color: var(--success);
  background: var(--success-soft);
}
.mismatch,
.status.warning {
  color: var(--danger);
  background: var(--danger-soft);
}
.missing {
  color: var(--warning);
  background: var(--warning-soft);
}
.entry {
  display: grid;
  gap: 6px;
  min-width: 0;
  grid-template-columns: minmax(0, 1fr);
}
.actions {
  border-top: 1px solid var(--border);
  padding-top: 12px;
}
.advice {
  flex: 1 1 250px;
}
.advice strong {
  color: var(--text);
}
.attention {
  color: var(--warning);
}
.review,
.status {
  border-radius: 13px;
  padding: 14px;
  background: var(--primary-soft);
  gap: 10px;
}
.progress-row {
  display: grid;
  align-items: center;
  grid-template-columns: auto minmax(0, 1fr);
  gap: 10px;
}
ol {
  list-style: none;
  margin: 0;
  padding: 0;
  border: 1px solid var(--border);
  border-radius: 10px;
  background: var(--card);
  max-height: 220px;
  overflow: auto;
}
li {
  display: grid;
  grid-template-columns: auto minmax(0, 1fr) auto;
  align-items: baseline;
  gap: 10px;
  padding: 8px 12px;
}
li + li {
  border-top: 1px solid var(--border);
}
li span:first-child {
  color: var(--primary);
  font-variant-numeric: tabular-nums;
}
label {
  cursor: pointer;
  line-height: 1.5;
}
input[type='checkbox'] {
  width: 17px;
  height: 17px;
  vertical-align: middle;
  accent-color: var(--primary);
}
.ledger .btn {
  height: auto;
  min-height: 34px;
  white-space: normal;
  padding: 6px 12px;
  max-width: 100%;
}
@container (max-width:790px) {
  .tiles {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }
}
@container (max-width:480px) {
  .ledger {
    padding: 12px;
  }
  .tile {
    padding: 9px 10px;
  }
  .review,
  .status {
    padding: 10px;
  }
  li {
    grid-template-columns: auto minmax(0, 1fr);
    gap: 3px 8px;
  }
  li small {
    grid-column: 2;
  }
  .progress-row {
    grid-template-columns: minmax(0, 1fr);
  }
}
</style>
