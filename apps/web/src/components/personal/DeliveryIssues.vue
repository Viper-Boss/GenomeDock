<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { computed, nextTick, ref, useId, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import {
  ArrowRight,
  ChevronDown,
  ChevronLeft,
  ChevronRight,
  ListFilter,
  LocateFixed,
  RotateCcw,
  Search,
} from 'lucide-vue-next'
import { isManifestIssue, type ManifestIssue, type ManifestReason } from './deliveryManifest'
import { manifestReasons } from './deliveryReview'

type Line = { line: number; reason: ManifestReason; number?: number }
const props = defineProps<{ lines: readonly Line[]; locked: boolean }>()
const emit = defineEmits<{ jump: [number: number, from: EventTarget | null]; leave: [] }>()
const { locale } = useI18n()
const l = (zh: string, en: string) => (locale.value === 'en' ? en : zh)
const reasons = computed(() => manifestReasons(l))
const labels = computed(() => ({
  manual_conflict: l('手填值冲突', 'Manual conflict'),
  invalid: l('格式或校验值无效', 'Invalid entry'),
  unsafe: l('路径或特殊字符', 'Unsafe name'),
  duplicate: l('文件名重复', 'Duplicate name'),
  conflict: l('校验值冲突', 'Checksum conflict'),
  ambiguous: l('同名歧义', 'Ambiguous name'),
  unavailable: l('文件不可用', 'File unavailable'),
  unselected: l('未选中文件', 'File not selected'),
}))

const issues = computed(() => {
  const rows: Line[] = []
  const counts = new Map<ManifestIssue, number>()
  for (const row of props.lines) {
    if (!isManifestIssue(row.reason)) continue
    rows.push(row)
    counts.set(row.reason, (counts.get(row.reason) ?? 0) + 1)
  }
  return { rows, counts }
})
const filter = ref<'all' | ManifestIssue>('all')
const filterLabel = computed(() =>
  filter.value === 'all' ? l('全部原因', 'All reasons') : labels.value[filter.value],
)
const filtered = computed(() =>
  filter.value === 'all'
    ? issues.value.rows
    : issues.value.rows.filter(({ reason }) => reason === filter.value),
)
const pageSize = 8
const page = ref(0)
const pages = computed(() => Math.ceil(filtered.value.length / pageSize))
const visible = computed(() => filtered.value.slice(page.value * pageSize, (page.value + 1) * pageSize))
const list = ref<HTMLUListElement>()
const field = ref<HTMLInputElement>()
const selector = ref<HTMLSelectElement>()
const hint = useId()
const hasInput = ref(false)
const current = ref<number>()
const feedback = ref<'invalid' | 'blank' | 'outside' | 'covered' | 'expanded'>()
const messages = computed(() => ({
  invalid: l('请输入 1 到 7 位的正整数行号。', 'Enter a positive line number using 1–7 digits.'),
  blank: l('这一行是空行。请核对原清单行号。', 'This line is blank. Check the original line number.'),
  outside: l('行号超过了最后一条记录。', 'This line is past the last entry.'),
  covered: l(
    '这一行已有可用的校验值。文件是否一致请看核对结果。',
    'This line supplies a checksum. See the file results to check for a match.',
  ),
  expanded: l('已切回全部问题行，目标行已标出。', 'Showing all issues to reveal this line.'),
}))
const changed = computed(() => filter.value !== 'all' || page.value > 0 || hasInput.value || !!feedback.value)

function clearLookup() {
  if (field.value) field.value.value = ''
  hasInput.value = false
  current.value = undefined
  feedback.value = undefined
}
function firstPage() {
  emit('leave')
  clearLookup()
  page.value = 0
}
function reset() {
  filter.value = 'all'
  firstPage()
}
// Replacing the list or correcting a manual value can reuse a line number
// with a different meaning. Never carry a previous hit into that review.
watch(() => props.lines, reset)

const digits = /^[0-9]{1,7}$/
function edit() {
  // Leave the whole draft in the input until corrected. Clearing on the
  // first invalid key would silently reinterpret "4.2" as line 2.
  const value = field.value?.value ?? ''
  hasInput.value = !!value
  current.value = undefined
  feedback.value = value && !digits.test(value) ? 'invalid' : undefined
}
function paste(event: ClipboardEvent) {
  // Single-line controls strip newlines before input, joining "1\n2" into 12.
  if (digits.test(event.clipboardData?.getData('text/plain') ?? '')) return
  event.preventDefault()
  clearLookup()
  feedback.value = 'invalid'
}
async function focusRow(selector: string) {
  await nextTick()
  const row = list.value?.querySelector<HTMLElement>(selector)
  row?.focus({ preventScroll: true })
  row?.scrollIntoView?.({ block: 'nearest' })
}
function locate() {
  // Physical line numbers include blanks. They can exceed the nonblank
  // import limit, and neither a page index nor a file number is a line.
  const value = field.value?.value ?? ''
  const line = digits.test(value) ? Number(value) : 0
  const row = props.lines.find((entry) => entry.line === line)
  current.value = undefined
  if (!line) feedback.value = 'invalid'
  else if (!row) feedback.value = line > props.lines[props.lines.length - 1].line ? 'outside' : 'blank'
  else if (!isManifestIssue(row.reason)) feedback.value = 'covered'
  else {
    emit('leave')
    const expand = filter.value !== 'all' && filter.value !== row.reason
    if (expand) filter.value = 'all'
    feedback.value = expand ? 'expanded' : undefined
    page.value = Math.floor(filtered.value.findIndex((entry) => entry.line === line) / pageSize)
    current.value = line
    return focusRow('[aria-current="true"]')
  }
  field.value?.focus()
  field.value?.select()
}
function turnPage(by: number) {
  if (page.value + by < 0 || page.value + by >= pages.value) return
  emit('leave')
  clearLookup()
  page.value += by
  return focusRow('li')
}
function escape() {
  clearLookup()
  field.value?.focus()
}
function resetControls() {
  reset()
  selector.value?.focus()
}
</script>

<template>
  <section class="issues" data-test="delivery-issues" :aria-label="l('清单问题行', 'Manifest issues')">
    <div class="tools">
      <div class="row heading">
        <ListFilter :size="16" aria-hidden="true" />
        <strong>{{ l('问题行', 'Issues') }}</strong>
        <span class="count" role="status">
          <template v-if="filter !== 'all'">{{ filtered.length }} / </template>{{ issues.rows.length }}
        </span>
        <button
          type="button"
          class="btn sm ghost"
          data-test="delivery-issue-reset"
          :aria-label="l('重置问题筛选和定位', 'Reset issue filter and lookup')"
          :disabled="!changed"
          @click="resetControls"
        >
          <RotateCcw :size="14" aria-hidden="true" />{{ l('重置', 'Reset') }}
        </button>
      </div>
      <div class="controls">
        <label>
          {{ l('按原因筛选', 'Filter by reason') }}
          <span class="picker">
            <select
              ref="selector"
              v-model="filter"
              class="select"
              data-test="delivery-issue-reason"
              @change="firstPage"
            >
              <option value="all">{{ l('全部原因', 'All reasons') }} · {{ issues.rows.length }}</option>
              <option v-for="[key, count] in issues.counts" :key="key" :value="key">
                {{ labels[key] }} · {{ count }}
              </option>
            </select>
            <!-- The native picker handles focus, keys and touch. Its closed
                 display cannot wrap a long reason with a four-digit count. -->
            <span class="selected" aria-hidden="true">
              <span
                >{{ filterLabel }} <span class="amount">· {{ filtered.length }}</span></span
              >
              <ChevronDown :size="15" />
            </span>
          </span>
        </label>
        <div class="search">
          <label>
            {{ l('原清单行号', 'Original line') }}
            <input
              ref="field"
              class="input"
              data-test="delivery-issue-line"
              type="text"
              inputmode="numeric"
              enterkeyhint="search"
              spellcheck="false"
              autocomplete="off"
              :aria-describedby="hint"
              :aria-invalid="feedback === 'invalid'"
              @input="edit"
              @paste="paste"
              @drop.prevent
              @keydown.enter.prevent="!$event.isComposing && locate()"
              @keydown.esc.stop.prevent="escape"
            />
          </label>
          <button type="button" class="btn primary sm" data-test="delivery-issue-find" @click="locate">
            <Search :size="15" aria-hidden="true" />{{ l('定位', 'Find') }}
          </button>
        </div>
      </div>
      <div :id="hint" role="status" class="hint">
        <span v-if="feedback" data-test="delivery-issue-notice" :class="{ warn: feedback !== 'expanded' }">{{
          messages[feedback]
        }}</span>
        <span v-else>{{
          l('查找全部问题行，原行号包含空行。', 'Search all issues. Count blank lines in the original list.')
        }}</span>
      </div>
    </div>
    <ul ref="list" @keydown.esc.stop.prevent="escape">
      <li
        v-for="issue in visible"
        :key="issue.line"
        data-test="delivery-issue"
        :data-line="issue.line"
        :data-reason="issue.reason"
        :aria-current="issue.line === current ? 'true' : undefined"
        tabindex="-1"
      >
        <strong class="line">
          <LocateFixed v-if="issue.line === current" :size="16" aria-hidden="true" />
          {{ l('行', 'Line') }} {{ issue.line }}
        </strong>
        <span class="reason">{{ reasons[issue.reason] }}</span>
        <button
          v-if="issue.number"
          type="button"
          class="btn sm locate"
          data-test="delivery-issue-jump"
          :data-number="issue.number"
          :aria-label="
            l(
              '行 ' + issue.line + '，查看文件 #' + issue.number,
              'Line ' + issue.line + ', view file #' + issue.number,
            )
          "
          :disabled="locked"
          @click="emit('jump', issue.number, $event.currentTarget)"
        >
          #{{ issue.number }} <ArrowRight :size="14" aria-hidden="true" />
        </button>
      </li>
    </ul>
    <div v-if="pages > 1" class="row wrap pager">
      <button
        type="button"
        class="btn sm"
        data-test="delivery-issue-prev"
        :disabled="!page"
        :aria-label="l('上一页问题', 'Previous issues')"
        @click="turnPage(-1)"
      >
        <ChevronLeft :size="16" aria-hidden="true" />
      </button>
      <span aria-live="polite">{{ page + 1 }} / {{ pages }}</span>
      <button
        type="button"
        class="btn sm"
        data-test="delivery-issue-next"
        :disabled="page + 1 >= pages"
        :aria-label="l('下一页问题', 'Next issues')"
        @click="turnPage(1)"
      >
        <ChevronRight :size="16" aria-hidden="true" />
      </button>
    </div>
  </section>
</template>

<style scoped>
.issues {
  border-radius: 12px;
  border: 1px solid var(--border);
  overflow: hidden;
  font-variant-numeric: tabular-nums;
  font-size: 0.83rem;
}
.tools,
.pager {
  padding: 8px 12px;
  background: var(--card-2);
}
.heading {
  color: var(--text);
  gap: 6px;
  flex-wrap: wrap;
}
.heading svg,
.count,
.heading button {
  color: var(--primary);
}
.heading button {
  margin-left: auto;
  padding: 0 5px;
}
.count {
  white-space: nowrap;
  font-weight: 600;
  border-radius: 8px;
  background: var(--primary-soft);
  padding: 3px 7px;
}
.controls,
.search {
  display: grid;
  grid-template-columns: minmax(0, 1fr) minmax(205px, 0.8fr);
  gap: 12px;
  align-items: end;
  margin: 4px 0 8px;
}
.search {
  grid-template-columns: minmax(0, 1fr) auto;
  margin: 0;
  gap: 8px;
}
label {
  display: grid;
  grid-template-columns: minmax(0, 1fr);
  gap: 5px;
  font-weight: 550;
}
.picker {
  position: relative;
}
.picker select {
  position: absolute;
  inset: 0;
  width: 100%;
  height: 100%;
  cursor: pointer;
  opacity: 0;
}
.selected {
  display: grid;
  grid-template-columns: minmax(0, 1fr) auto;
  align-items: center;
  gap: 6px;
  min-height: 36px;
  padding: 5px 10px;
  border: 1px solid var(--border-strong);
  border-radius: var(--radius-sm);
  color: var(--text);
  background: var(--card);
  pointer-events: none;
}
.amount {
  white-space: nowrap;
}
.picker select:focus-visible + .selected {
  outline: 2px solid var(--primary);
  outline-offset: 1px;
}
.search input,
.search button {
  height: max(36px, 1.8rem);
}
.hint {
  font-size: 0.78rem;
  line-height: 1.5;
}
.warn,
.line {
  color: var(--warning);
}
ul {
  padding: 0;
  margin: 0;
  list-style: none;
}
li {
  display: grid;
  grid-template-columns: minmax(104px, auto) minmax(0, 1fr) auto;
  gap: 12px;
  align-items: center;
  padding: 8px 12px;
  min-height: 44px;
  border-top: 1px solid var(--border);
  background: var(--card);
  scroll-margin: 80px 0 16px;
}
.line {
  display: flex;
  gap: 5px;
  align-items: center;
  white-space: nowrap;
  font-weight: 600;
}
.line svg {
  flex: none;
}
.reason:last-child {
  grid-column: 2 / -1;
}
.locate {
  min-height: 34px;
  color: var(--primary);
  border-color: transparent;
  background: var(--primary-soft);
  font-variant-numeric: tabular-nums;
}
li[aria-current='true'] {
  background: var(--primary-soft);
  box-shadow: inset 3px 0 var(--primary);
  color: var(--text);
}
li[aria-current='true'] .line {
  color: var(--primary);
}
li[aria-current='true'] .locate {
  background: var(--card);
}
li:focus-visible {
  outline: 2px solid var(--primary);
  outline-offset: -2px;
}
.pager {
  justify-content: flex-end;
  font-weight: 600;
  border-top: 1px solid var(--border);
}
.pager .btn {
  min-height: 34px;
}
@container (max-width:540px) {
  .tools,
  .pager {
    padding: 8px 10px;
  }
  .controls {
    grid-template-columns: minmax(0, 1fr);
    gap: 8px;
  }
  li {
    grid-template-columns: minmax(0, 1fr) auto;
    gap: 4px 8px;
    padding: 8px 10px;
  }
  .reason,
  .reason:last-child {
    grid-column: 1 / -1;
    grid-row: 2;
  }
  .locate {
    grid-column: 2;
    grid-row: 1;
  }
  .pager {
    justify-content: center;
  }
}
@container (max-width: 12rem) {
  li {
    grid-template-columns: minmax(0, 1fr);
  }
  .locate {
    grid-column: 1;
    grid-row: 3;
    justify-self: start;
  }
}
</style>
