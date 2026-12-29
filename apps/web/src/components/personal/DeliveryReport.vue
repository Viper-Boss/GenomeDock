<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onDeactivated, ref, toRef, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import {
  ArrowRight,
  ChevronLeft,
  ChevronRight,
  Download,
  FileCheck2,
  Printer,
  ShieldCheck,
} from 'lucide-vue-next'
import { useLive } from '../../stores/live'
import { deliveryHtml, deliveryLabels, type DeliverySummary } from './deliveryReport'
import type { DeliveryRow } from './deliveryReview'
import { registrationMatches, type Outcome } from './deliveryRecheck'
import { downloadReport } from './localReport'

const props = defineProps<{
  rows: DeliveryRow[]
  summary: DeliverySummary
  outcomes: Readonly<Record<string, Outcome>>
  disabled: boolean
  revision: number
}>()
const emit = defineEmits<{
  stale: [id: string]
  jump: [number: number, from: EventTarget | null]
  leave: []
}>()
const { locale } = useI18n()
const live = useLive()
const en = computed(() => locale.value === 'en')
const l = (zh: string, english: string) => (en.value ? english : zh)
const summary = toRef(props, 'summary')
const labels = computed(() => deliveryLabels(summary.value, en.value))
// A filter only changes the visible list, never the snapshot or its rechecks.
const filters = ['all', 'mismatch', 'pending', 'review', 'match'] as const
type Filter = (typeof filters)[number]
const filter = ref<Filter>('all')
const options = computed(() =>
  filters.map((key) => ({
    key,
    label: key === 'all' ? l('全部', 'All') : labels.value.status[key],
    count: key === 'all' ? summary.value.entries.length : summary.value.counts[key],
  })),
)
const filtered = computed(() =>
  filter.value === 'all'
    ? summary.value.entries
    : summary.value.entries.filter((entry) => entry.state === filter.value),
)
const list = ref<HTMLUListElement>()
const pageSize = 8
const page = ref(0)
const pageCount = computed(() => Math.ceil(filtered.value.length / pageSize))
const visible = computed(() => filtered.value.slice(page.value * pageSize, (page.value + 1) * pageSize))
async function turnPage(by: number) {
  const next = page.value + by
  if (checking.value || next < 0 || next >= pageCount.value) return
  emit('leave')
  page.value = next
  await nextTick()
  list.value?.querySelector('button')?.focus()
}
function selectFilter(key: Filter) {
  if (checking.value || key === filter.value) return
  emit('leave')
  page.value = 0
  filter.value = key
}
const compared = computed(() =>
  props.rows.filter((row) => row.status === 'match' || row.status === 'mismatch'),
)
const available = computed(() => !props.disabled && live.connected && compared.value.length > 0)
const open = ref(false)
const checking = ref(false)
const progress = ref(0)
const notice = ref<'idle' | 'changed' | 'unverified' | 'failed' | 'sent'>('idle')
const stopped = computed(() => notice.value === 'changed' || notice.value === 'unverified')
const trigger = ref<HTMLButtonElement>()
const panel = ref<HTMLElement>()
const cancelButton = ref<HTMLButtonElement>()
const message = ref<HTMLElement>()
let active: AbortController | undefined

function close() {
  // Confirmation already cleared the report's return target and disabled
  // its links. A newer target may belong to a different list on this page.
  if (open.value && !checking.value) emit('leave')
  active?.abort()
  active = undefined
  checking.value = false
  progress.value = 0
  open.value = false
  filter.value = 'all'
  page.value = 0
}
function cancel() {
  const restore = panel.value?.contains(document.activeElement)
  close()
  if (restore) nextTick(() => trigger.value?.focus())
}
function stop(reason: 'changed' | 'unverified') {
  const focused = panel.value?.contains(document.activeElement)
  close()
  notice.value = reason
  if (focused) nextTick(() => message.value?.focus())
}

// Changing even a single expected value invalidates consent. File events and
// disconnection also cancel immediately, including during an in-flight GET.
watch(
  [
    () => props.rows,
    summary,
    () => props.revision,
    () => props.disabled,
    () => live.connected,
    () => live.filesTick,
    locale,
  ],
  () => {
    // Multiple props may invalidate the same preview during a single render.
    if (open.value) stop('changed')
    else if (!stopped.value) notice.value = 'idle'
  },
  { flush: 'sync' },
)
onBeforeUnmount(close)
onDeactivated(close)

function preview() {
  if (!available.value || open.value) return
  emit('leave')
  notice.value = 'idle'
  open.value = true
  nextTick(() => panel.value?.focus())
}
async function confirm() {
  if (!open.value || !available.value || active) return
  const owner = new AbortController()
  const snapshot = summary.value
  const items = compared.value
  active = owner
  emit('leave')
  if (panel.value?.contains(document.activeElement)) cancelButton.value?.focus()
  checking.value = true
  const current = () => active === owner && available.value && open.value && snapshot === summary.value
  for (const { file } of items) {
    if (!current()) return
    const result = props.outcomes[file.id]
    // The report covers checksums only. Quick checks have separate evidence.
    const valid = result?.sha256 && (await registrationMatches(file, { sha256: result.sha256 }, owner.signal))
    if (!current()) return
    if (!valid || result !== props.outcomes[file.id]) {
      stop('unverified')
      emit('stale', file.id)
      return
    }
    progress.value++
  }
  // Let queued parent updates invalidate the preview before starting the download.
  await nextTick()
  if (!current()) return
  try {
    downloadReport(deliveryHtml(snapshot, en.value), 'GenomeDock-Delivery.html')
    notice.value = 'sent'
  } catch {
    notice.value = 'failed'
  }
  cancel()
}
</script>

<template>
  <div v-if="compared.length || stopped" class="report">
    <div v-if="!open && compared.length" class="row wrap">
      <div class="caption">
        <strong>{{ l('保留本次核对结果', 'Keep this review') }}</strong>
        <small>{{
          l(
            '按编号记录全部所选文件的核对状态，可离线打印。',
            'Print a numbered summary of this selection offline.',
          )
        }}</small>
      </div>
      <button
        ref="trigger"
        class="btn sm"
        type="button"
        data-test="delivery-report"
        :disabled="!available"
        @click="preview"
      >
        <Printer :size="16" aria-hidden="true" />{{ l('预览核对单', 'Preview summary') }}
      </button>
    </div>
    <section
      v-if="open"
      ref="panel"
      class="preview"
      data-test="delivery-report-preview"
      tabindex="-1"
      :aria-label="labels.title"
      @keydown.esc.prevent="cancel"
    >
      <div class="row wrap intro">
        <span class="icon"><FileCheck2 :size="21" aria-hidden="true" /></span>
        <div class="caption">
          <small>GenomeDock · SHA-256</small>
          <h4>{{ labels.title }}</h4>
        </div>
        <span class="badge">{{ l('已核对', 'Compared') }} {{ compared.length }} / {{ rows.length }}</span>
      </div>
      <strong class="advice" :class="{ warn: labels.warning }">{{ labels.advice }}</strong>
      <div class="filters" role="group" :aria-label="l('按核对状态筛选预览', 'Filter preview by result')">
        <button
          v-for="option in options"
          :key="option.key"
          type="button"
          class="filter"
          :data-test="'delivery-report-filter-' + option.key"
          :disabled="checking || !option.count"
          :aria-pressed="filter === option.key"
          @click="selectFilter(option.key)"
        >
          {{ option.label }} <span>{{ option.count }}</span>
        </button>
      </div>
      <div class="row wrap">
        <p class="scope" role="status" data-test="delivery-report-scope">
          {{
            l(
              '本页 ' + visible.length + ' 项，下载包含全部 ' + rows.length + ' 项。',
              'This page shows ' +
                visible.length +
                ' of ' +
                rows.length +
                '. Download includes the full list.',
            )
          }}
        </p>
        <div v-if="pageCount > 1" class="row pager">
          <button
            class="btn sm"
            type="button"
            :aria-label="l('上一页文件', 'Previous files')"
            data-test="delivery-report-prev"
            :disabled="checking || !page"
            @click="turnPage(-1)"
          >
            <ChevronLeft :size="16" aria-hidden="true" />
          </button>
          <span aria-live="polite">{{ page + 1 }} / {{ pageCount }}</span>
          <button
            class="btn sm"
            type="button"
            :aria-label="l('下一页文件', 'Next files')"
            data-test="delivery-report-next"
            :disabled="checking || page + 1 >= pageCount"
            @click="turnPage(1)"
          >
            <ChevronRight :size="16" aria-hidden="true" />
          </button>
        </div>
      </div>
      <ul ref="list" :key="filter + page" :aria-label="l('所选文件预览', 'Selected files preview')">
        <li v-for="entry in visible" :key="entry.number">
          <button
            type="button"
            class="locate"
            data-test="delivery-report-jump"
            :data-number="entry.number"
            :disabled="checking"
            @click="emit('jump', entry.number, $event.currentTarget)"
          >
            <span class="num">#{{ entry.number }}</span>
            <strong :class="entry.state">{{ labels.status[entry.state] }}</strong>
            <span class="origin"
              >{{ labels.source[entry.reason] }}
              <template v-if="entry.line"> · {{ l('行', 'Line') }} {{ entry.line }}</template>
            </span>
            <span class="link">{{ l('查看', 'View') }} <ArrowRight :size="14" aria-hidden="true" /></span>
          </button>
        </li>
      </ul>
      <details v-if="summary.flagged" class="issues">
        <summary class="warn">
          {{ l('待复核的清单行', 'List entries needing review') }} · {{ summary.flagged }}
        </summary>
        <div tabindex="0">
          <p v-for="[reason, lines] in summary.issues" :key="reason">
            {{ labels.source[reason] }} · {{ l('行号', 'Lines') }} {{ lines.join(', ') }}
          </p>
        </div>
      </details>
      <div class="privacy">
        <ShieldCheck :size="17" aria-hidden="true" />
        <div>
          <p>
            {{
              l(
                '仅保留编号、来源、行号、核对状态和生成时间。省略文件名、路径、任务编号和摘要值。',
                'Only numbers, sources, line numbers, results and generation time. No filenames, paths, task IDs or hashes.',
              )
            }}
          </p>
          <p>
            {{
              l(
                '确认后复核本机或 NAS 的文件登记，不会重算。HTML 未加密，请保存在私有目录。打印时关闭页眉页脚。',
                'We’ll recheck local or NAS records without hashing again. Save the unencrypted HTML privately. Turn off headers and footers when printing.',
              )
            }}
          </p>
        </div>
      </div>
      <div class="row wrap">
        <button
          type="button"
          class="btn primary"
          data-test="delivery-report-confirm"
          :disabled="checking"
          @click="confirm"
        >
          <Download :size="16" aria-hidden="true" />
          <span role="status">{{
            checking
              ? l('正在复核', 'Rechecking') + ' ' + progress + ' / ' + compared.length
              : l('确认下载 HTML', 'Download HTML')
          }}</span>
        </button>
        <button
          ref="cancelButton"
          type="button"
          class="btn"
          data-test="delivery-report-cancel"
          @click="cancel"
        >
          {{ l('取消', 'Cancel') }}
        </button>
      </div>
    </section>
    <div v-if="stopped" class="row wrap">
      <p ref="message" data-test="delivery-report-stopped" class="warn caption" role="alert" tabindex="-1">
        {{
          notice === 'unverified'
            ? l(
                '已停止导出。无法确认文件登记，请重新检查文件并核对摘要。',
                'Export stopped. Could not verify the file record. Inspect the files and check their hashes again.',
              )
            : l(
                '已停止导出。预览已失效，请重新确认。',
                'Export stopped. The preview expired. Review the results again.',
              )
        }}
      </p>
      <button type="button" class="btn sm ghost" @click="notice = 'idle'">
        {{ l('知道了', 'Dismiss') }}
      </button>
    </div>
    <p v-else-if="notice === 'failed'" class="warn" role="alert">
      {{ l('无法启动下载，请检查下载权限。', 'Could not start the download. Check download permissions.') }}
    </p>
    <p v-else-if="notice === 'sent'" class="match" role="status">
      {{ l('已发起下载，请检查下载目录。', 'Download requested. Check your downloads.') }}
    </p>
  </div>
</template>

<style scoped>
.report,
.preview,
ul {
  display: grid;
  grid-template-columns: minmax(0, 1fr);
  gap: 10px;
}
.report {
  border-top: 1px solid var(--border);
  padding-top: 12px;
  overflow-wrap: anywhere;
  font-size: 0.85rem;
}
.caption {
  flex: 1 1 180px;
  min-width: 0;
}
.preview .caption {
  flex-basis: 130px;
}
.caption small {
  display: block;
  color: var(--text-2);
  font-size: 0.79rem;
  line-height: 1.5;
}
h4,
p,
ul {
  margin: 0;
}
h4 {
  font-size: 1.05rem;
  line-height: 1.4;
}
.preview {
  border: 1px solid var(--border);
  border-radius: 16px;
  padding: 18px;
  background: linear-gradient(145deg, var(--primary-soft), var(--card) 45%);
  line-height: 1.55;
  font-variant-numeric: tabular-nums;
}
.icon {
  display: grid;
  place-items: center;
  border-radius: 12px;
  background: var(--card);
  color: var(--primary);
  width: 40px;
  height: 40px;
  border: 1px solid var(--border);
}
.badge {
  border-radius: 16px;
  padding: 4px 10px;
  background: var(--primary-soft);
  font-size: 0.8rem;
  font-weight: 600;
}
.filters {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
}
.filter,
.locate {
  font: inherit;
  cursor: pointer;
  color: inherit;
}
.filter {
  display: flex;
  align-items: center;
  justify-content: center;
  gap: 6px;
  padding: 5px 11px;
  min-height: 34px;
  border-radius: 10px;
  background: var(--card);
  border: 1px solid var(--border);
  font-weight: 600;
  font-size: 0.82rem;
}
.filter span {
  flex: none;
  white-space: nowrap;
  text-align: center;
  font-variant-numeric: tabular-nums;
  min-width: 1.4em;
  border-radius: 8px;
  padding: 0 4px;
  background: var(--card-2);
}
.filter:disabled,
.locate:disabled {
  cursor: default;
  color: var(--text-2);
}
.filter:disabled {
  border-style: dashed;
  background: transparent;
}
.filter:enabled:hover {
  border-color: var(--primary);
}
.filter[aria-pressed='true'] {
  background: var(--primary);
  border-color: var(--primary);
  color: var(--primary-ink);
}
.filter[aria-pressed='true'] span {
  background: var(--card);
  color: var(--primary);
}
.scope {
  font-size: 0.82rem;
  color: var(--text-2);
}
.pager {
  margin-left: auto;
  font-weight: 600;
}
.pager .btn {
  padding: 6px 9px;
}
ul {
  list-style: none;
  gap: 0;
  overflow: hidden;
  padding: 0;
  border: 1px solid var(--border);
  border-radius: 11px;
  background: var(--card);
}
.locate {
  display: grid;
  background: transparent;
  width: 100%;
  border: none;
  text-align: left;
  grid-template-columns: minmax(35px, auto) minmax(104px, auto) 1fr auto;
  align-items: center;
  gap: 6px 12px;
  padding: 9px 12px;
}
.locate:enabled:hover,
.locate:focus-visible {
  background: var(--primary-soft);
}
.locate:focus-visible {
  outline-offset: -2px;
}
.link {
  display: inline-flex;
  align-items: center;
  white-space: nowrap;
  gap: 4px;
  font-weight: 600;
  color: var(--primary);
}
li + li {
  border-top: 1px solid var(--border);
}
.privacy,
.num,
.origin {
  color: var(--text-2);
  font-size: 0.82rem;
}
.privacy {
  display: flex;
  gap: 7px;
  align-items: flex-start;
}
.privacy svg {
  flex: none;
  color: var(--primary);
  margin-top: 2px;
}
.privacy p + p {
  margin-top: 4px;
}
.issues summary {
  cursor: pointer;
  font-weight: 600;
}
.issues div {
  max-height: 140px;
  overflow: auto;
  padding: 4px 8px;
}
.issues p + p {
  margin-top: 6px;
}
.advice,
.match {
  color: var(--success);
}
.warn,
.review {
  color: var(--warning);
}
.mismatch {
  color: var(--danger);
}
.badge,
.pending {
  color: var(--primary);
}
.btn {
  height: auto;
  min-height: 36px;
  padding: 7px 12px;
  max-width: 100%;
  white-space: normal;
}
:focus-visible {
  outline: 2px solid var(--primary);
  outline-offset: 2px;
}
@container (max-width:480px) {
  .preview {
    padding: 12px;
  }
  .icon {
    display: none;
  }
  .filters {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }
  .filter {
    justify-content: space-between;
    padding: 5px 8px;
    text-align: left;
  }
  .filter:first-child {
    grid-column: 1 / -1;
  }
  .locate {
    grid-template-columns: auto minmax(0, 1fr) auto;
    gap: 2px 8px;
    padding: 8px 10px;
  }
  .origin {
    grid-column: 2 / -1;
    grid-row: 2;
  }
  .link {
    grid-column: 3;
    grid-row: 1;
  }
  .privacy svg {
    display: none;
  }
}
</style>
