<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { computed, onBeforeUnmount, ref, shallowRef, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { Check, Columns2, Equal, EqualNot, FileSearch, Filter, RefreshCw, X } from 'lucide-vue-next'
import { request } from '../../api/client'
import type { FileDetail, FileRecord } from '../../api/types'
import { useApp } from '../../stores/app'
import { useLive } from '../../stores/live'
import { available, compareFiles, comparisonRows, validFileId, type Comparison } from './fileCompare'

const props = defineProps<{ ids: [string, string]; disputed?: boolean }>()
const emit = defineEmits<{ close: []; inspect: [id: string] }>()
defineSlots<{ actions?(props: { files: [FileRecord, FileRecord] }): unknown }>()
const app = useApp()
const live = useLive()
const { locale, t } = useI18n()
const en = computed(() => locale.value === 'en')
const l = (zh: string, english: string) => (en.value ? english : zh)
const pair = shallowRef<{ result: Comparison; files: [FileRecord, FileRecord]; loaded: Date }>()
const state = ref<'loading' | 'offline' | 'unavailable' | 'error' | 'expired'>('loading')
// The parent can flag a fresh failure before file events arrive. The server
// can also report a dispute that predates this comparison or page load.
const status = computed(() => {
  if (!pair.value) return state.value
  return props.disputed ? 'disputed' : pair.value.result.status
})
const unavailable = ref('')
const differences = ref(false)
const rows = computed(() => pair.value ? comparisonRows(pair.value.result, en.value, props.disputed) : [])
const different = computed(() => rows.value.filter((row) => row.relation === 'different'))
const uncertain = computed(() => rows.value.filter((row) => row.relation === 'unknown').length)
const letters = ['A', 'B']
const relations = computed(() => ({
  same: l('相同', 'Same'),
  different: l('不同', 'Different'),
  unknown: l('待确认', 'Unknown'),
}))
const refreshButton = ref<HTMLButtonElement>()
const heading = ref<HTMLElement>()

const headline = computed(() => {
  switch (status.value) {
    case 'match': return l('登记的 SHA-256 和文件大小一致', 'Recorded SHA-256 and file size match')
    case 'different': return pair.value?.result.bySize
      ? l('文件大小不同', 'File sizes differ')
      : l('大小相同，登记的 SHA-256 不同', 'Same size, different recorded SHA-256')
    case 'unknown': return l('大小相同，缺少完整的 SHA-256', 'Same size, missing SHA-256 evidence')
    case 'inconsistent': return l('登记摘要相同，但大小不同', 'Conflicting size and checksum records')
    case 'disputed': return l('最近的复核未能确认两份原件。', 'The latest recheck could not confirm both originals.')
    case 'offline': return l('已断开本地服务连接', 'Disconnected from the local service')
    case 'expired': return l('对比记录已过期', 'Comparison expired')
    case 'unavailable': return l('无法比较，请检查文件 ', 'Cannot compare. Check file ') + unavailable.value
    case 'error': return l('未能读取两份登记', 'Could not load both records')
    case 'loading': return l('正在核对两份登记…', 'Checking the two records…')
  }
})
const note = computed(() => {
  switch (status.value) {
    case 'unknown':
      return l('同名或同大小不能确认内容相同。请补算缺少的校验值。',
        'Matching names or sizes cannot establish a content match. Compute the missing checksums.')
    case 'match':
      return l('这是已保存的校验结果。若原件可能有变，请重新计算两份摘要。',
        'These are saved checksums. Recompute both if either original may have changed.')
    case 'different':
      return l('格式或压缩方式也会影响文件字节。请分别核对交付清单。',
        'Format and compression can change the bytes. Check each file against its delivery manifest.')
    case 'inconsistent':
      return l('请核对原件并重新计算两份摘要。', 'Check the originals and recompute both checksums.')
    case 'disputed':
      return l('请核对文件和任务记录，勿依赖旧摘要。', 'Review the files and job history. Do not rely on earlier checksums.')
    case 'offline':
      return l('重新连接后会刷新登记。', 'Records will refresh when the service reconnects.')
    case 'expired':
      return l('请刷新登记，确认两份原件仍可访问。', 'Refresh to check that both originals are still available.')
    case 'unavailable':
      return l('原件可能有变、已移走或无法访问。请检查位置和权限，再刷新登记。',
        'An original may have changed, moved or become inaccessible. Check its location and permissions, then refresh.')
    case 'error':
      return l('请刷新重试，或回到文件库重新选择。', 'Refresh to retry or choose the files again in the library.')
    default: return ''
  }
})

let owner: AbortController | undefined
let timer: number | undefined
let expiry: number | undefined
function reset() {
  window.clearTimeout(timer)
  window.clearTimeout(expiry)
  owner?.abort()
  owner = undefined
  pair.value = undefined
  unavailable.value = ''
}
onBeforeUnmount(reset)

// When an update removes the focused row, keep keyboard navigation inside
// this comparison. Never move focus away from another view or the drawer.
function resetView() {
  const active = document.activeElement
  if (active && heading.value?.parentElement?.contains(active) &&
      (active === refreshButton.value || !heading.value.contains(active))) {
    heading.value.focus({ preventScroll: true })
  }
  reset()
}

async function load() {
  const ids = [...props.ids]
  if (ids.length !== 2 || ids[0] === ids[1] || !ids.every(validFileId)) {
    state.value = 'error'
    return
  }
  const controller = new AbortController()
  owner = controller
  const { signal } = controller
  timer = window.setTimeout(() => {
    if (owner !== controller) return
    reset()
    state.value = 'error'
  }, 15000)
  try {
    const [a, b] = await Promise.all(ids.map((id) =>
      request<FileDetail>('GET', '/api/v1/files/' + encodeURIComponent(id), undefined, signal),
    ))
    if (signal.aborted) return
    if (a?.file?.id !== ids[0] || b?.file?.id !== ids[1]) {
      state.value = 'error'
      return
    }
    const result = compareFiles(a, b)
    if (result) {
      pair.value = { result, files: [a.file, b.file], loaded: new Date() }
      // External edits need not emit an SSE event. Limit the snapshot's
      // lifetime without polling the user's files in the background.
      expiry = window.setTimeout(() => {
        resetView()
        state.value = 'expired'
      }, 5 * 60_000)
    } else {
      unavailable.value = letters.filter((_, i) => !available([a.file, b.file][i])).join(' / ')
      state.value = unavailable.value ? 'unavailable' : 'error'
    }
  } catch {
    if (!signal.aborted) state.value = 'error'
  } finally {
    if (owner === controller) {
      window.clearTimeout(timer)
      controller.abort()
      owner = undefined
    }
  }
}

// Invalidate immediately on disconnect and on any file/reference change.
// A burst of SSE updates should trigger just one fresh pair of GETs.
function refresh(defer = false) {
  resetView()
  if (!app.auth?.authenticated || !live.connected) {
    state.value = 'offline'
    return
  }
  state.value = 'loading'
  if (defer) timer = window.setTimeout(load, 140)
  else void load()
}
watch([() => props.ids[0], () => props.ids[1]], () => {
  differences.value = false
  refresh()
}, { immediate: true, flush: 'sync' })
watch([() => app.auth, () => app.auth?.authenticated, () => live.connected, () => live.filesTick, () => live.refsTick],
  () => refresh(true), { flush: 'sync' })
defineExpose({ refresh })
</script>

<template>
  <section
    class="card compare"
    data-test="file-compare"
    tabindex="-1"
    :aria-label="l('文件对比', 'Compare files')"
  >
    <header ref="heading" class="row" tabindex="-1">
      <Columns2 :size="19" class="icon" aria-hidden="true" />
      <h2>{{ l('文件对比', 'Compare files') }}</h2>
      <span class="spacer" />
      <button
        ref="refreshButton" type="button" class="btn sm icon-only" data-test="compare-refresh"
        :aria-label="l('刷新登记', 'Refresh records')" :title="l('刷新登记', 'Refresh records')"
        :disabled="status === 'loading' || status === 'offline'" @click="refresh()"
      ><RefreshCw :size="15" aria-hidden="true" /></button>
      <button
        type="button" class="btn sm ghost icon-only" data-test="compare-close"
        :aria-label="l('关闭对比', 'Close comparison')" :title="t('common.close')" @click="emit('close')"
      ><X :size="17" aria-hidden="true" /></button>
    </header>
    <div class="outcome" role="status" data-test="compare-outcome" :data-status="status">
      <Check v-if="status === 'match'" :size="18" aria-hidden="true" />
      <EqualNot v-else-if="status === 'different'" :size="18" aria-hidden="true" />
      <FileSearch v-else :size="18" aria-hidden="true" />
      <div>
        <strong>{{ headline }}</strong>
        <div v-if="note" class="small">{{ note }}</div>
      </div>
    </div>
    <template v-if="pair">
      <div class="row wrap small">
        <span class="muted counts" aria-live="polite" aria-atomic="true">
          <span>{{ relations.same }} {{ rows.length - different.length - uncertain }}</span>
          <span>{{ relations.different }} {{ different.length }}</span>
          <span>{{ relations.unknown }} {{ uncertain }}</span>
        </span>
        <span class="muted">
          {{ l('读取登记于', 'Records loaded at') }}
          <time :datetime="pair.loaded.toISOString()">{{ pair.loaded.toLocaleTimeString(locale, { hour12: false }) }}</time>
        </span>
        <span class="spacer" />
        <button
          type="button" class="btn sm" data-test="compare-differences" :aria-pressed="differences"
          @click="differences = !differences"
        >
          <Filter :size="14" aria-hidden="true" />{{ l('只看差异', 'Differences only') }}
        </button>
      </div>
      <table :aria-label="l('文件 A 和 B 的登记记录', 'Records for files A and B')">
        <thead>
          <tr>
            <th scope="col">{{ l('登记项', 'Field') }}</th>
            <th v-for="(side, index) in pair.result.sides" :key="index" scope="col">
              <div class="identity">
                <span class="letter">{{ letters[index] }}</span>
                <bdi>{{ side.name || l('名称不可用', 'Name unavailable') }}</bdi>
                <button
                  type="button" class="btn sm" :data-test="index ? 'compare-inspect-b' : 'compare-inspect-a'"
                  :aria-label="l('查看文件详情 ', 'Details for file ') + letters[index]"
                  @click="emit('inspect', ids[index])"
                >{{ t('common.details') }}</button>
              </div>
            </th>
          </tr>
        </thead>
        <tbody>
          <tr v-if="differences && !different.length" data-test="compare-no-differences">
            <td colspan="3">
              {{ l('没有已确认的差异。待确认项不计入相同项。', 'No confirmed differences. Unknown fields do not count as matches.') }}
            </td>
          </tr>
          <tr
            v-for="row in differences ? different : rows" :key="row.key"
            :data-test="'compare-row-' + row.key" :data-comparison="row.relation"
          >
            <th scope="row">
              {{ row.label }}
              <span class="relation">
                <EqualNot v-if="row.relation === 'different'" :size="13" aria-hidden="true" />
                <Equal v-if="row.relation === 'same'" :size="13" aria-hidden="true" />
                {{ relations[row.relation] }}
              </span>
            </th>
            <td v-for="(cell, index) in row.cells" :key="index" :class="{ warning: cell.warning }">
              {{ cell.text }}
              <div v-if="cell.detail" class="small">{{ cell.detail }}</div>
            </td>
          </tr>
        </tbody>
      </table>
      <p class="small muted">
        {{ l('仅比较登记信息，未重读全文。不能据此判断样本身份或决定删除副本。',
          'This view compares saved records without re-reading file contents. Do not infer sample identity or delete copies based on this comparison.') }}
        <template v-if="pair.result.sides.some((side) => side.isAlignment)">
          {{ l('参考关联按本地记录区分。仅当离线字典精确匹配同一版本、统计范围和总长度一致时，才比较实测深度。',
            'Links refer to local records. Comparing measured depths requires the same exact reference dictionary, scope and total length.') }}
        </template>
      </p>
      <slot name="actions" :files="pair.files" />
    </template>
  </section>
</template>

<style scoped>
.compare {
  container-type: inline-size;
  display: grid;
  gap: 12px;
  grid-template-columns: minmax(0, 1fr);
  overflow-wrap: anywhere;
  scroll-margin-block-start: 14px;
}
h2 { font-size: 17px; }
.icon { color: var(--primary); }
.counts { display: flex; gap: 4px 12px; flex-wrap: wrap; }
.counts span:nth-child(2) { color: var(--deep); font-weight: 600; }
header svg, .icon-only { flex: none; }
.outcome {
  display: flex;
  align-items: flex-start;
  gap: 9px;
  padding: 12px;
  background: var(--primary-soft);
  border-radius: var(--radius-sm);
}
.outcome > svg { color: var(--accent, var(--primary)); margin-top: 2px; flex: none; }
.outcome[data-status="match"] { background: var(--success-soft); --accent: var(--success); }
.outcome:not([data-status="match"], [data-status="different"], [data-status="loading"]) {
  --accent: var(--warning);
  background: var(--warning-soft);
}
.btn[aria-pressed="true"] { background: var(--primary-soft); border-color: var(--primary); color: var(--primary); }
table {
  width: 100%;
  text-align: start;
  table-layout: fixed;
  border-collapse: separate;
  border-spacing: 0;
  border: 1px solid var(--border);
  border-radius: var(--radius-sm);
  font-variant-numeric: tabular-nums;
}
td, th { text-align: start; padding: 8px 12px; }
thead th { background: var(--card-2); }
thead th:first-child { border-top-left-radius: var(--radius-sm); width: 23%; color: var(--text-2); }
thead th:last-child { border-top-right-radius: var(--radius-sm); }
td, tbody th { border-top: 1px solid var(--border); }
td + td, th + th { border-left: 1px solid var(--border); }
.identity { display: flex; align-items: center; flex-wrap: wrap; gap: 7px; }
.identity .btn { height: auto; min-height: 30px; max-width: 100%; padding: 3px 8px; white-space: normal; }
.letter {
  display: inline-grid;
  place-items: center;
  width: 24px;
  height: 24px;
  color: var(--primary);
  background: var(--primary-soft);
  border-radius: 7px;
}
thead th:last-child .letter { color: var(--violet); background: var(--violet-soft); }
bdi { min-width: 0; flex: 1 1 80px; }
tbody th { font-size: 13px; font-weight: 550; }
.relation {
  display: inline-flex;
  align-items: center;
  gap: 2px;
  color: var(--text-2);
  margin-left: 6px;
  font-size: 12.5px;
  font-weight: normal;
}
td .small { color: var(--text-2); }
tr[data-comparison="different"] > * { background: var(--primary-soft); }
tr[data-comparison="different"] .relation { color: var(--deep); font-weight: 600; }
td.warning, td.warning .small { color: var(--warning); }
p { margin: 0; }
@container (max-width: 710px) {
  td, th { padding: 8px; }
  thead th:first-child { width: 27%; }
  .relation { display: flex; margin-left: 0; }
}
@container (max-width: 440px) {
  .counts { flex-basis: 100%; }
  header .icon-only { min-width: 36px; min-height: 36px; }
  td, th { padding: 6px 4px; font-size: 13px; }
  .identity { flex-direction: column; align-items: start; }
  .identity .btn { padding-inline: 4px; }
  bdi { flex: none; max-width: 100%; }
  .relation { display: block; }
  .relation svg { display: none; }
}
</style>
