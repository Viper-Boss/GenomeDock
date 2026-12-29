<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { computed, onBeforeUnmount, ref, shallowRef, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { Bookmark, ChevronLeft, ChevronRight, Trash2 } from 'lucide-vue-next'
import { bedBytes, cleanLabel, locus, markLimit, pageCount, parseBed, validRegion, windowAt,
  type BedProblem, type Locus, type Mark } from './browserMarks'

const marks = defineModel<Mark[]>({ required: true })
const props = defineProps<{ limits: Map<string, number>; current?: Locus; busy: boolean }>()
const emit = defineEmits<{ browse: [region: Locus] }>()
const { locale } = useI18n()
const l = (a: string, b: string) => locale.value === 'en' ? b : a
const label = ref('')
const note = computed(() => cleanLabel(label.value))
const duplicate = computed(() => {
  const current = props.current
  return current && marks.value.some(r => locus(r) === locus(current))
})
const full = computed(() => marks.value.length >= markLimit)
const canAdd = computed(() => !!props.current && validRegion(props.current, props.limits) &&
  note.value !== undefined && !duplicate.value && !full.value)
const query = ref('')
const selected = ref('')
const page = ref(1)
const filtered = computed(() => {
  const filter = query.value.trim().toLowerCase()
  return marks.value.map((row, i) => ({ row, id: locus(row), number: i + 1 }))
    .filter(({ row, id }) => !filter || (id + ' ' + row.label).toLowerCase().includes(filter))
})
const index = computed(() => filtered.value.findIndex(item => item.id === selected.value))
const active = computed(() => filtered.value[index.value])
const count = computed(() => active.value ? pageCount(active.value.row) : 0)
const target = computed(() => active.value && Number.isSafeInteger(page.value)
  ? windowAt(active.value.row, page.value - 1) : undefined)
const visible = computed(() => !!props.current && !!target.value && locus(props.current) === locus(target.value))
const clear = ref(false)
watch(filtered, list => {
  if (!list.some(item => item.id === selected.value)) selected.value = list[0]?.id ?? ''
}, { immediate: true, flush: 'sync' })
watch(selected, () => { page.value = 1 }, { flush: 'sync' })

const bed = ref('')
const preview = shallowRef<Mark[]>()
const accepted = ref(false)
const problem = ref<BedProblem | 'read'>()
const line = ref<number>()
const reading = ref(false)
let ticket = 0
const messages = computed(() => ({
  size: l('最多 64 KiB。', 'Limit 64 KiB.'),
  count: l('标记总数不能超过 128 个。', 'Up to 128 marks in total.'),
  empty: l('没有可用区间。', 'No intervals found.'),
  region: l('序列名或坐标与文件头不符。', 'Sequence or bounds do not match the header.'),
  repeat: l('区间重复，请先去重。', 'Duplicate interval. Remove duplicates first.'),
  format: l('需要制表符分隔的 BED3 或 BED4。', 'Use tab-separated BED3 or BED4.'),
  label: l('标签最多 80 个字符，不支持尖括号或控制字符。', 'Use up to 80 characters without angle brackets or control characters.'),
  read: l('无法读取，请选 UTF-8 文本。', 'Could not read. Choose UTF-8 text.'),
}))
function forgetPreview() {
  ticket++
  reading.value = false
  preview.value = undefined
  accepted.value = false
  problem.value = undefined
  line.value = undefined
}
watch(bed, forgetPreview, { flush: 'sync' })
watch(marks, () => { forgetPreview(); clear.value = false }, { flush: 'sync' })
onBeforeUnmount(forgetPreview)
function check() {
  if (reading.value) return
  forgetPreview()
  const result = parseBed(bed.value, props.limits, marks.value)
  if ('problem' in result) {
    problem.value = result.problem
    line.value = result.line
  } else preview.value = result.rows
}
// A native maxlength may silently truncate a BED at a valid row boundary.
// Reject oversized pastes as a whole, even if the first rows were valid.
function paste(event: ClipboardEvent) {
  const text = event.clipboardData?.getData('text/plain')
  if (!text) return
  const field = event.target as HTMLTextAreaElement
  const size = bed.value.length - (field.selectionEnd - field.selectionStart) + text.length
  if (size <= bedBytes) return
  event.preventDefault()
  bed.value = ''
  forgetPreview()
  problem.value = 'size'
}
async function read(event: Event) {
  const input = event.target as HTMLInputElement
  const file = input.files?.[0]
  input.value = ''
  if (!file) return
  bed.value = ''
  forgetPreview()
  if (file.size > bedBytes) { problem.value = 'size'; return }
  const turn = ticket
  reading.value = true
  try {
    const bytes = await file.arrayBuffer()
    if (turn !== ticket) return
    reading.value = false
    bed.value = new TextDecoder('utf-8', { fatal: true }).decode(bytes)
    check()
  } catch {
    if (turn === ticket) {
      problem.value = 'read'
      reading.value = false
    }
  }
}
function append(additions: Mark[]) {
  const first = locus(additions[0])
  marks.value = [...marks.value, ...additions]
  query.value = ''
  selected.value = first
  page.value = 1
}
function add() {
  if (props.busy || !props.current || !canAdd.value || note.value === undefined) return
  append([{ ...props.current, label: note.value }])
  label.value = ''
}
function apply() {
  if (!preview.value || !accepted.value || props.busy) return
  const parsed = parseBed(bed.value, props.limits, marks.value)
  if ('problem' in parsed) { check(); return }
  append(parsed.rows)
  bed.value = ''
  forgetPreview()
}
function discard() {
  marks.value = []
  selected.value = label.value = bed.value = query.value = ''
  forgetPreview()
  clear.value = false
}
function open() {
  if (!props.busy && target.value && validRegion(target.value, props.limits)) emit('browse', target.value)
}
</script>

<template>
  <details class="marks" data-test="local-marks">
    <summary>
      <Bookmark :size="15" /> {{ l('本次浏览的区间标记', 'Session interval marks') }}
      <span class="tag">{{ marks.length }} / {{ markLimit }}</span>
    </summary>
    <div class="stack panel">
      <small class="muted">{{ l(
        '只留在当前页面。切换文件、参考或离开浏览器后清空。轨道仅显示与当前窗口相交的编号，标签不发给服务端。',
        'Kept in this view only. Switching file, reference or leaving clears marks. The track shows overlapping numbers only. Labels stay on this page.',
      ) }}</small>
      <div class="row wrap">
        <input class="input" v-model="label" autocomplete="off" :spellcheck="false" maxlength="80"
          :placeholder="l('可选私人标签', 'Optional private label')" :aria-label="l('私人标签', 'Private label')" />
        <button type="button" class="btn sm" :disabled="!canAdd || busy" data-test="mark-current" @click="add">
          {{ duplicate ? l('已标记此区间', 'Already marked') : l('标记当前窗口', 'Mark current window') }}
        </button>
      </div>
      <small v-if="note === undefined" role="alert">{{ messages.label }}</small>
      <small v-if="!current" class="muted">{{ l('先查看区间再标记，或导入 BED。', 'View a window to mark it, or import BED.') }}</small>
      <details class="bed">
        <summary>{{ l('从本机导入 BED 区间', 'Import local BED intervals') }}</summary>
        <div class="stack panel">
          <small>{{ l(
            '可用「覆盖盲区」导出的 BED3。制表符分隔，起点从 0 算，终点不计入。第四列标签可选。仅接受原序列名和 UTF-8，最多 64 KiB。',
            'Accepts BED3 from Coverage gaps. Tab-separated, zero-based start, end excluded. Optional fourth column for labels. Exact sequence names, UTF-8, up to 64 KiB.',
          ) }}</small>
          <input type="file" accept=".bed,.txt" :aria-label="l('选择本地 BED', 'Choose local BED')" @change="read" />
          <textarea class="input" v-model="bed" rows="3" autocomplete="off" :spellcheck="false" wrap="off" @paste="paste"
            :aria-label="l('粘贴 BED 文本', 'Paste BED text')" :placeholder="l('或粘贴 BED 文本', 'Or paste BED text')" />
          <div class="row wrap">
            <button class="btn sm" type="button" data-test="mark-check" :disabled="reading || !bed || full" @click="check">
              {{ l('预览坐标', 'Preview intervals') }}
            </button>
            <button class="btn sm ghost" type="button" @click="bed = ''; forgetPreview()">{{ l('清除输入', 'Clear input') }}</button>
            <small v-if="problem" role="alert">
              {{ line ? l('第 ' + line + ' 行', 'Line ' + line) + ' · ' : '' }}{{ messages[problem] }}
            </small>
          </div>
          <template v-if="preview">
            <b class="small">{{ l('预览，坐标从 1 开始，含两端', 'Preview, 1-based inclusive') }} · {{ preview.length }}</b>
            <div class="list small" tabindex="0"><div v-for="r in preview" :key="locus(r)">{{ locus(r) }} {{ r.label }}</div></div>
            <label class="small"><input type="checkbox" v-model="accepted" />
              {{ l('我已核对 BED 与当前参考的版本。仅凭坐标无法确认版本。', 'I checked that this BED uses the same reference. Bounds alone cannot verify the build.') }}
            </label>
            <button type="button" class="btn sm" data-test="mark-accept" :disabled="!accepted || busy" @click="apply">
              {{ l('添加到本次浏览', 'Add to this session') }}
            </button>
          </template>
        </div>
      </details>
      <template v-if="marks.length">
        <div class="row wrap">
          <input class="input" v-model="query" autocomplete="off" :spellcheck="false" maxlength="100"
            :aria-label="l('按序列或标签筛选', 'Filter by sequence or label')" :placeholder="l('筛选序列或标签', 'Filter sequence or label')" />
          <button type="button" class="btn sm ghost" :disabled="busy" @click="clear = !clear">{{ l('清空标记', 'Clear marks') }}</button>
          <button v-if="clear" class="btn sm danger" type="button" :disabled="busy" data-test="mark-clear" @click="discard">
            {{ l('确认清空本页', 'Confirm clear') }}
          </button>
        </div>
        <small v-if="!active" role="status">{{ l('无匹配标记。', 'No matching marks.') }}</small>
        <template v-else>
          <div class="row wrap">
            <button type="button" class="btn icon-only" :disabled="index <= 0" @click="selected = filtered[index-1].id"
              :aria-label="l('上个标记', 'Previous mark')"><ChevronLeft :size="16" /></button>
            <select class="select" v-model="selected" :aria-label="l('选择标记', 'Choose a mark')">
              <option v-for="m in filtered" :key="m.id" :value="m.id">#{{ m.number }} · {{ m.id }} {{ m.row.label }}</option>
            </select>
            <button type="button" class="btn icon-only" :disabled="index + 1 >= filtered.length"
              @click="selected = filtered[index+1].id" :aria-label="l('下个标记', 'Next mark')"><ChevronRight :size="16" /></button>
            <button type="button" class="btn icon-only" :disabled="busy" :aria-label="l('移除此标记', 'Remove mark')"
              @click="marks = marks.filter(r => locus(r) !== selected)"><Trash2 :size="15" /></button>
          </div>
          <div class="small">{{ active.id }} · {{ (active.row.end - active.row.start + 1).toLocaleString(locale) }} bp {{ active.row.label }}</div>
          <div class="row wrap" v-if="count > 1">
            <label class="small">{{ l('分段', 'Window') }} <input class="input page-no" type="number"
              v-model.number="page" min="1" :max="count" /> / {{ count.toLocaleString(locale) }}</label>
            <button type="button" class="btn sm" :disabled="!target || page <= 1" @click="page--">{{ l('上一段', 'Previous part') }}</button>
            <button type="button" class="btn sm" :disabled="!target || page >= count" @click="page++">{{ l('下一段', 'Next part') }}</button>
          </div>
          <div class="row wrap small">
            <span role="status">{{ target ? locus(target) : l('请检查分段号。', 'Check the window number.') }}</span>
            <button type="button" class="btn sm primary" :disabled="busy || !target || visible" @click="open" data-test="mark-open">
              {{ visible ? l('当前已显示', 'In view') : l('浏览此段', 'View this part') }}
            </button>
          </div>
          <small class="muted">{{ l('每次只读所选一段，最多 20,000 bp。长区间按坐标顺序分段。', 'Reads one selected window at a time, up to 20,000 bp. Long intervals are split in coordinate order.') }}</small>
        </template>
      </template>
    </div>
  </details>
</template>

<style scoped>
.marks { background: var(--card-2); border-radius: 12px; border: 1px solid var(--border); min-width: 0; padding: 11px 14px; }
.marks, .panel, .row > * { min-width: 0; overflow-wrap: anywhere; }
.panel { padding-top: 12px; gap: 10px; }
summary { cursor: pointer; font-weight: 600; font-size: 14px; }
summary svg { vertical-align: -2px; color: var(--primary); }
summary .tag { margin-inline-start: 4px; }
.bed summary { color: var(--primary); font-size: 13px; }
textarea.input { height: auto; min-height: 75px; resize: vertical; font-family: var(--mono); }
input[type=file] { width: 100%; font-size: 13px; }
input.input:not(.page-no), select.select { flex: 1 1 145px; width: auto; max-width: 100%; }
input.page-no { width: 88px; }
button.btn { height: auto; white-space: normal; min-height: 34px; padding-block: 6px; }
button.icon-only { min-width: 36px; }
.list { max-height: 110px; overflow: auto; padding: 8px; background: var(--bg); border-radius: 8px; }
</style>
