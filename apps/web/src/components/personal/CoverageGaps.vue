<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, shallowRef, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { ChartNoAxesColumn, RefreshCw, ScanSearch, ZoomIn } from 'lucide-vue-next'
import { api } from '../../api/client'
import {
  coverageOptions,
  coverageContigs,
  type AlignmentChoice,
  type ReferenceChoice,
  type Contigs,
} from '../../api/coverage'
import { bytes } from '../../utils/format'
import { bounds, consistent, coverageBed, safeContig, strip, type Gap, type Scan } from './coverageGaps'

const { locale } = useI18n()
const l = (zh: string, en: string) => (locale.value === 'en' ? en : zh)
const num = (n: number) => n.toLocaleString(locale.value)
const files = shallowRef<AlignmentChoice[]>([]),
  refs = shallowRef<ReferenceChoice[]>([])
function suffix(item: AlignmentChoice | ReferenceChoice) {
  return item.created_at.slice(0, 16).replace('T', ' ') + ' UTC · #' + item.id.slice(-8)
}
const id = ref(''),
  reference = ref(''),
  chrom = ref('')
const first = ref(''),
  last = ref(''),
  cutoff = ref('10')
const file = computed(() => files.value.find((f) => f.id === id.value))
const header = shallowRef<Contigs>()
const scope = computed(() => header.value?.sample_scope)
const contigs = computed(() =>
  scope.value === 'single' || scope.value === 'unknown'
    ? (header.value?.sequences.filter((s) => safeContig(s.name) && s.length > 0) ?? [])
    : [],
)
const reading = ref(false),
  unavailable = ref(false)
const scopeLabel = computed(() =>
  scope.value === 'single'
    ? l(
        '文件头只有一个样本标签。结果按整份文件统计，不能确认个人身份。',
        'One sample label in the header. Depth covers the whole file and cannot confirm identity.',
      )
    : l(
        '样本标签缺失或不完整，无法确认样本数量。结果按整份文件统计，可能混合多个样本。',
        'Missing or incomplete sample labels. Depth covers the whole file and may combine multiple samples.',
      ),
)
const limit = computed(() => contigs.value.find((s) => s.name === chrom.value)?.length ?? 0)
const range = computed(() => bounds(first.value, last.value, cutoff.value, limit.value))
const ready = computed(() => file.value && reference.value && chrom.value && range.value)
const loading = ref(false),
  busy = ref(false),
  failed = ref(false),
  error = ref('')
const scan = shallowRef<Scan>()
const page = ref(0),
  onlyZero = ref(false),
  focus = ref(0)
const zoom = shallowRef<Gap>()
const chart = ref<HTMLDivElement>()
const gaps = computed(() => scan.value?.gaps.filter((g) => !onlyZero.value || g.zero_bases > 0) ?? [])
const confirming = ref(false),
  downloadFailed = ref(false)
watch(
  [scan, onlyZero],
  () => {
    confirming.value = downloadFailed.value = false
  },
  { flush: 'sync' },
)
function askBed() {
  confirming.value = true
  downloadFailed.value = false
}
function saveBed() {
  if (!confirming.value || !scan.value || !gaps.value.length) return
  confirming.value = false
  downloadFailed.value = false
  try {
    const text = coverageBed(scan.value, onlyZero.value)
    if (!text) {
      downloadFailed.value = true
      return
    }
    const link = document.createElement('a')
    link.download = 'GenomeDock-Coverage.bed'
    const url = URL.createObjectURL(new Blob([text], { type: 'text/plain;charset=utf-8' }))
    try {
      link.href = url
      link.click()
    } finally {
      setTimeout(() => URL.revokeObjectURL(url), 1000)
    }
  } catch {
    downloadFailed.value = true
  }
}
const pageSize = 8
const visible = computed(() => gaps.value.slice(page.value * pageSize, (page.value + 1) * pageSize))
const view = computed(() => zoom.value ?? scan.value)
const columns = computed(() =>
  scan.value && view.value ? strip(scan.value, view.value.start, view.value.end) : [],
)
const depth = computed(() => scan.value?.depths[focus.value - scan.value.start])
const tone = (n: number) => (n === 0 ? 'zero' : n < (scan.value?.threshold ?? 0) ? 'low' : 'high')
function inspect(g?: Gap) {
  const data = scan.value
  if (!data) return
  zoom.value = g
  focus.value = g ? data.start + data.depths.indexOf(g.min_depth, g.start - data.start) : data.start
  chart.value?.focus()
  chart.value?.scrollIntoView?.({ block: 'nearest' })
}
let active: AbortController | undefined
let library: AbortController | undefined
let selection: AbortController | undefined
function clear() {
  active?.abort()
  active = undefined
  busy.value = false
  error.value = ''
  scan.value = undefined
  zoom.value = undefined
  page.value = 0
  onlyZero.value = false
  focus.value = 0
}
watch([first, last, cutoff, reference], clear, { flush: 'sync' })
watch(onlyZero, () => {
  page.value = 0
})
watch(
  chrom,
  () => {
    clear()
    first.value = chrom.value ? '1' : ''
    last.value = chrom.value ? String(Math.min(1000, limit.value)) : ''
  },
  { flush: 'sync' },
)
watch(
  id,
  async (value) => {
    selection?.abort()
    clear()
    header.value = undefined
    unavailable.value = reading.value = false
    chrom.value = ''
    reference.value = refs.value.find((r) => r.id === file.value?.reference_id)?.id ?? ''
    if (!value || !file.value) return
    const controller = new AbortController()
    selection = controller
    reading.value = true
    try {
      const result = await coverageContigs(value, controller.signal)
      if (controller.signal.aborted) return
      if (
        !Array.isArray(result.sequences) ||
        !['multiple', 'single', 'unknown'].includes(result.sample_scope)
      )
        throw Error('Invalid sequence list')
      header.value = result
    } catch {
      if (!controller.signal.aborted) unavailable.value = true
    } finally {
      if (!controller.signal.aborted) reading.value = false
    }
  },
  { flush: 'sync' },
)
async function load() {
  library?.abort()
  clear()
  const controller = new AbortController()
  library = controller
  const { signal } = controller
  loading.value = true
  failed.value = false
  id.value = ''
  files.value = []
  refs.value = []
  try {
    const catalog = await coverageOptions(signal)
    if (signal.aborted) return
    refs.value = catalog.references
    files.value = catalog.files
  } catch {
    if (!signal.aborted) failed.value = true
  } finally {
    if (!signal.aborted) loading.value = false
  }
}
onMounted(load)
onBeforeUnmount(() => {
  library?.abort()
  selection?.abort()
  clear()
})
async function run() {
  if (!range.value || !ready.value || busy.value) return
  clear()
  const ctrl = new AbortController()
  active = ctrl
  const query = { ...range.value, chrom: chrom.value, reference_id: reference.value }
  busy.value = true
  try {
    const data = await api.post<Scan>(
      '/api/v1/files/' + encodeURIComponent(id.value) + '/coverage-gaps',
      query,
      ctrl.signal,
    )
    if (ctrl.signal.aborted) return
    if (!consistent(data, query)) {
      error.value = 'invalid'
      return
    }
    scan.value = data
    focus.value = data.gaps[0]?.start ?? data.start
  } catch (e) {
    if (ctrl.signal.aborted) return
    const code = (e as { body?: { code?: string } })?.body?.code
    error.value = code?.startsWith('REFERENCE_') ? 'reference' : (code ?? 'failed')
  } finally {
    if (active === ctrl) {
      active = undefined
      busy.value = false
    }
  }
}
const message = computed(() => {
  if (error.value === 'FORMAT_UNSUPPORTED')
    return l(
      '检测到多个样本标签，请换用单样本文件。',
      'Multiple sample labels detected. Choose a single-sample alignment.',
    )
  if (error.value === 'invalid')
    return l(
      '深度记录不全或与区间不符。未展示结果，请重新读取。',
      'Depth data are incomplete or inconsistent. Please retry.',
    )
  if (error.value === 'PATH_FORBIDDEN')
    return l(
      '请检查文件和索引是否在授权目录。此处不支持引用远程参考的 CRAM。',
      'Check that the file and index are in an allowed directory. CRAM with a remote reference URI is unsupported here.',
    )
  if (error.value === 'INDEX_REQUIRED')
    return l(
      '缺少可用的索引，请在文件管理中建立索引后重试。',
      'No usable index. Create an index in Files and try again.',
    )
  if (error.value === 'CONFLICT')
    return l(
      '文件、参考或索引可能发生变化，或服务正忙。请刷新并检查索引。',
      'File, reference or index changed, or service busy. Refresh and verify the index.',
    )
  if (error.value === 'ENGINE_NOT_FOUND')
    return l('未找到 samtools，请在工具引擎设置中检查。', 'Check samtools in the tool engine settings.')
  if (error.value === 'reference')
    return l(
      '参考校验失败，请核对序列名称、长度和逐序列 MD5。',
      'Check reference names, lengths and per-sequence MD5.',
    )
  return l(
    '读取失败。请检查访问权限、文件索引、参考匹配和 samtools。',
    'Read failed. Check permissions, file index, reference match and samtools.',
  )
})
</script>

<template>
  <section class="gaps stack">
    <div class="card stack">
      <div class="row wrap">
        <span class="mark"><ChartNoAxesColumn :size="22" /></span>
        <h2>{{ l('局部覆盖盲区', 'Local coverage gaps') }}</h2>
        <span class="spacer" />
        <RouterLink to="/files">{{ l('文件与索引', 'Files & indexes') }}</RouterLink>
        <RouterLink to="/references">{{ l('参考库', 'References') }}</RouterLink>
        <button type="button" class="btn sm" :disabled="loading" @click="load">
          <RefreshCw :size="14" />{{ l('刷新', 'Refresh') }}
        </button>
      </div>
      <p>
        {{
          l(
            '只检查本人或已获授权的数据。选择带索引的比对文件和已验证参考，按每个位置的实际深度找出连续低于阈值的片段。',
            'Use your own or authorized data. Choose an indexed alignment and verified reference to find consecutive positions below the threshold.',
          )
        }}
      </p>
      <p v-if="loading" role="status">{{ l('读取本地文件库…', 'Loading local library…') }}</p>
      <p v-else-if="failed" role="alert">
        {{
          l(
            '本地文件库读取失败，请确认登录和目录权限后刷新。',
            'Cannot read the local library. Check login and folder access, then refresh.',
          )
        }}
      </p>
      <p v-else-if="!files.length" class="note">
        {{
          l(
            '尚未登记 BAM / CRAM。请先前往文件管理登记并建立索引。',
            'Register a BAM or CRAM in Files and build its index first.',
          )
        }}
      </p>
      <p v-else-if="!refs.length" class="note">
        {{
          l(
            '暂无已验证的参考。请先在参考库导入与比对文件匹配的参考并完成校验。',
            'No verified reference. Import the matching reference and verify it in References first.',
          )
        }}
      </p>
      <form v-else class="stack" @submit.prevent="run" autocomplete="off">
        <div class="fields">
          <label
            >{{ l('比对文件', 'Alignment') }}
            <select class="select" v-model="id">
              <option value="">{{ l('选择 BAM / CRAM', 'Select BAM / CRAM') }}</option>
              <option v-for="f in files" :key="f.id" :value="f.id">
                {{ f.display_name }} · {{ bytes(f.byte_size) }} · {{ suffix(f) }}
              </option>
            </select>
          </label>
          <label
            >{{ l('已验证参考', 'Verified reference') }}
            <select class="select" v-model="reference" :disabled="!id">
              <option value="">{{ l('核对参考版本', 'Check reference version') }}</option>
              <option v-for="r in refs" :key="r.id" :value="r.id">{{ r.name }} · {{ suffix(r) }}</option>
            </select>
          </label>
        </div>
        <p v-if="reading" role="status">{{ l('正在读取序列列表…', 'Reading contigs…') }}</p>
        <p v-else-if="unavailable" role="alert">
          {{
            l(
              '读取失败。请核对文件、目录权限和登记信息后刷新。',
              'Cannot read the alignment. Check access and registration, then refresh.',
            )
          }}
        </p>
        <p v-else-if="scope === 'multiple'" class="note" role="alert">
          {{
            l(
              '检测到多个样本标签。混合深度可能掩盖个人低覆盖片段，请换用单样本文件。',
              'Multiple sample labels detected. Pooled depth could hide individual gaps. Choose a single-sample file.',
            )
          }}
        </p>
        <p v-else-if="id && !contigs.length" role="alert">
          {{
            l(
              '未找到可用的序列头。请检查文件和 samtools 后重新登记。',
              'No supported sequence headers. Check the file and samtools, then register again.',
            )
          }}
        </p>
        <p v-else-if="id" role="status" class="note">{{ scopeLabel }}</p>
        <div class="fields coords">
          <label
            >{{ l('染色体 / 序列', 'Chromosome / contig') }}
            <select class="select" v-model="chrom" :disabled="!contigs.length">
              <option value="">{{ l('选择序列', 'Select contig') }}</option>
              <option v-for="s in contigs" :key="s.name" :value="s.name">
                {{ s.name }} · {{ num(s.length) }} bp
              </option>
            </select>
          </label>
          <label
            >{{ l('起点', 'Start')
            }}<input v-model="first" class="input" inputmode="numeric" :disabled="!chrom"
          /></label>
          <label
            >{{ l('终点', 'End') }}<input v-model="last" class="input" inputmode="numeric" :disabled="!chrom"
          /></label>
          <label
            >{{ l('深度阈值', 'Threshold') }} (×)<input v-model="cutoff" class="input" inputmode="numeric"
          /></label>
        </div>
        <div class="row wrap">
          <button type="submit" class="btn primary" :disabled="!ready || busy">
            <ScanSearch :size="16" />{{ busy ? l('读取中…', 'Reading…') : l('检查覆盖', 'Check depth') }}
          </button>
          <button v-if="busy" type="button" class="btn" @click="clear">
            {{ l('取消读取', 'Cancel read') }}
          </button>
          <button v-else-if="scan" type="button" class="btn" @click="clear">
            {{ l('清空结果', 'Clear results') }}
          </button>
          <small :class="{ invalid: chrom && !range }">{{
            l(
              '从 1 开始，含首尾，最多 20,000 bp。阈值为 1–1,000 的整数。',
              '1-based inclusive, up to 20,000 bp. Threshold must be an integer from 1 to 1,000.',
            )
          }}</small>
        </div>
        <p v-if="error" role="alert">{{ message }}</p>
      </form>
    </div>

    <template v-if="scan && view">
      <div class="card stack">
        <div class="row wrap">
          <h3>{{ scan.chrom }} · {{ num(scan.start) }}–{{ num(scan.end) }}</h3>
          <span class="tag">{{ num(scan.length) }} bp</span>
        </div>
        <div class="stats" role="status">
          <div>
            <small>{{ l('低于', 'Below') }} {{ scan.threshold }}×</small><b>{{ num(scan.low_bases) }} bp</b>
          </div>
          <div>
            <small>{{ l('零覆盖', 'Zero depth') }}</small
            ><b>{{ num(scan.zero_bases) }} bp</b>
          </div>
          <div>
            <small>{{ l('连续低覆盖段', 'Low-depth runs') }}</small
            ><b>{{ num(scan.gap_count) }}</b>
          </div>
          <div>
            <small>{{ l('最长片段', 'Longest run') }}</small
            ><b>{{ num(scan.longest_gap) }} bp</b>
          </div>
        </div>
        <div ref="chart" tabindex="-1" class="chart stack">
          <div class="row wrap">
            <strong>{{ zoom ? l('片段放大', 'Zoomed run') : l('区间深度', 'Interval depth') }}</strong>
            <button v-if="zoom" class="btn sm" @click="inspect()">
              {{ l('返回全区间', 'Full interval') }}
            </button>
            <span class="spacer" />
            <div class="legend row">
              <small class="key high">≥ {{ scan.threshold }}×</small>
              <small class="key low">{{ l('低覆盖', 'Low') }}</small>
              <small class="key zero">0×</small>
            </div>
          </div>
          <div class="plot" aria-hidden="true">
            <button
              v-for="c in columns"
              :key="c.from"
              tabindex="-1"
              :class="[tone(c.min), { active: focus >= c.from && focus <= c.to }]"
              :title="num(c.from) + '–' + num(c.to) + ' · ' + l('最低', 'Min') + ' ' + c.min + '×'"
              @click="focus = c.at"
            >
              <i :style="{ height: 8 + 92 * Math.min(1, c.min / scan.threshold) + '%' }" />
            </button>
          </div>
          <div class="axis">
            <small>{{ num(view.start) }}</small>
            <strong class="cursor" :class="tone(depth ?? 0)"
              >{{ scan.chrom }}:{{ num(focus) }} · {{ depth }}×</strong
            >
            <small>{{ num(view.end) }}</small>
          </div>
          <input
            type="range"
            :aria-label="l('逐位查看测序深度', 'Inspect depth by position')"
            :aria-valuetext="focus + ' · ' + depth + '×'"
            :min="view.start"
            :max="view.end"
            v-model.number="focus"
            :disabled="view.start === view.end"
          />
          <p>
            {{
              l(
                '每柱显示该段最低深度，柱高在阈值处封顶。点柱跳到最低点，拖动滑块或用方向键逐位查看。',
                'Each bar shows the minimum depth in its span, capped at the threshold. Pick a bar for its lowest site or use the slider and arrow keys to inspect each position.',
              )
            }}
          </p>
        </div>
        <div class="row wrap">
          <h3>{{ l('低覆盖片段', 'Low-depth runs') }}</h3>
          <span class="spacer" />
          <label class="row" v-if="scan.gap_count"
            ><input type="checkbox" v-model="onlyZero" />{{
              l('只看含零覆盖的片段', 'Only runs containing zeros')
            }}</label
          >
          <button id="bed-export" class="btn sm" :disabled="!gaps.length || confirming" @click="askBed">
            {{ l('导出 BED', 'Export BED') }} · {{ gaps.length }}
          </button>
        </div>
        <div v-if="confirming" class="note stack">
          <div id="bed-warning" role="alert">
            <strong>{{
              l(
                '含敏感位置的明文文件，请避开云同步目录。',
                'Sensitive coordinates in plain text. Avoid synced folders.',
              )
            }}</strong>
            <p>{{ scopeLabel }}</p>
            <p>
              {{ l('深度低于', 'Depth below') }} {{ scan.threshold }}× ·
              {{
                onlyZero
                  ? l('含零覆盖的完整片段', 'Whole runs containing zeros')
                  : l('全部低覆盖片段', 'All low-depth runs')
              }}
              · {{ gaps.length }} {{ l('段', 'runs') }}
            </p>
            <p>
              {{
                l(
                  '导出当前筛选的所有页，放大仅影响图表。界面从 1 开始且含首尾，BED 三列为序列名、从 0 开始的起点和不包含的终点。',
                  'Includes all filtered pages. Zoom affects only the chart. Display coordinates are 1-based inclusive. BED columns are contig, zero-based start and exclusive end.',
                )
              }}
            </p>
          </div>
          <div class="row wrap">
            <button class="btn sm" id="bed-cancel" @click="confirming = false">
              {{ l('取消', 'Cancel') }}
            </button>
            <button class="btn sm primary" id="bed-confirm" aria-describedby="bed-warning" @click="saveBed">
              {{ l('确认下载', 'Confirm download') }}
            </button>
          </div>
        </div>
        <p v-else-if="downloadFailed" role="alert">
          {{ l('未能启动下载，请检查本地权限。', 'Download unavailable. Check local permissions.') }}
        </p>
        <p v-if="!scan.gap_count" class="note">
          {{
            l(
              '所选区间内没有低于阈值的位置。这个结果仅描述覆盖深度。',
              'No positions below this threshold in the selected interval. This describes depth alone.',
            )
          }}
        </p>
        <template v-else>
          <p v-if="!gaps.length">{{ l('没有包含零覆盖的片段。', 'No runs contain zeros.') }}</p>
          <button
            v-for="g in visible"
            :key="g.start"
            class="run"
            :aria-pressed="g === zoom"
            @click="inspect(g)"
          >
            <strong>{{ num(g.start) }}–{{ num(g.end) }}</strong>
            <span>{{ num(g.length) }} bp</span>
            <span>{{ l('最低', 'Min') }} {{ g.min_depth }}×</span>
            <span>{{ l('零覆盖', 'Zero') }} {{ g.zero_bases }} bp</span>
            <span class="row"><ZoomIn :size="15" />{{ l('放大', 'Zoom') }}</span>
          </button>
          <div class="row wrap" v-if="gaps.length > pageSize">
            <button class="btn sm" :disabled="page === 0" @click="page--">
              {{ l('上一页', 'Previous') }}
            </button>
            <small>{{ page + 1 }} / {{ Math.ceil(gaps.length / pageSize) }}</small>
            <button class="btn sm" :disabled="(page + 1) * pageSize >= gaps.length" @click="page++">
              {{ l('下一页', 'Next') }}
            </button>
          </div>
        </template>
        <details>
          <summary>{{ l('深度如何计算？', 'How is depth counted?') }}</summary>
          <p>
            {{
              l(
                '本地 samtools depth 排除未比对、次级、质控失败、重复和补充比对。删除和跳过的参考位置不计入读段深度，重叠双端各自计数，无额外碱基或比对质量门槛。低覆盖不等于缺失变异，高覆盖也不能证明没有变异。',
                'Local samtools depth excludes unmapped, secondary, QC-failed, duplicate and supplementary alignments. Deletions and skipped reference bases do not contribute. Overlapping mates count separately, with no extra base or mapping quality cutoff. Depth does not establish the presence or absence of a variant.',
              )
            }}
          </p>
        </details>
      </div>
    </template>
  </section>
</template>
<style scoped>
.gaps {
  container-type: inline-size;
  min-width: 0;
}
h2,
h3,
p {
  margin: 0;
}
h2 {
  font-size: 1.15rem;
}
h3 {
  font-size: 1rem;
  overflow-wrap: anywhere;
}
.mark {
  display: grid;
  place-items: center;
  background: var(--primary-soft);
  color: var(--primary);
  width: 40px;
  height: 40px;
  border-radius: 14px;
}
p,
small,
label,
summary,
a,
.run {
  font-size: 0.87rem;
  line-height: 1.55;
}
p,
small,
label {
  color: var(--text-2);
}
summary {
  cursor: pointer;
  color: var(--primary);
}
.fields,
.stats,
.run {
  display: grid;
  gap: 12px;
  grid-template-columns: repeat(2, minmax(0, 1fr));
}
.fields label {
  display: grid;
  gap: 6px;
  min-width: 0;
}
.fields input,
.fields select {
  min-width: 0;
  width: 100%;
}
.coords {
  grid-template-columns: 2fr repeat(3, minmax(0, 1fr));
}
.stats {
  grid-template-columns: repeat(4, minmax(0, 1fr));
}
.stats div,
.chart,
.note {
  padding: 14px;
  border-radius: 13px;
  background: var(--card-2);
}
.stats div:first-child {
  background: var(--primary-soft);
}
.stats b {
  display: block;
  font-size: 1.2rem;
  font-variant-numeric: tabular-nums;
}
.chart {
  background: linear-gradient(148deg, var(--primary-soft), var(--card));
  border: 1px solid var(--border);
}
.axis {
  display: grid;
  grid-template-columns: 1fr minmax(0, auto) 1fr;
  gap: 8px;
  align-items: center;
  font-variant-numeric: tabular-nums;
}
.axis small:last-child {
  justify-self: end;
}
.axis .cursor {
  justify-self: center;
  text-align: center;
}
.plot {
  height: 88px;
  display: flex;
  gap: 1px;
  align-items: stretch;
}
.high {
  --ink: var(--primary);
}
.low {
  --ink: var(--warning);
}
.zero {
  --ink: var(--danger);
}
.plot button {
  border: none;
  background: transparent;
  padding: 0;
  display: flex;
  align-items: end;
  min-width: 0;
  flex: 1;
  cursor: crosshair;
}
.plot i {
  width: 100%;
  border-radius: 5px 5px 0 0;
  background: var(--ink);
  opacity: 0.72;
}
.plot button:hover i,
.plot button.active i {
  opacity: 1;
  outline: 1px solid var(--text);
}
.key::before {
  content: '';
  display: inline-block;
  width: 9px;
  height: 9px;
  border-radius: 50%;
  background: var(--ink);
  margin-right: 5px;
}
.cursor {
  border-bottom: 3px solid var(--ink);
  overflow-wrap: anywhere;
}
input[type='range'],
input[type='checkbox'] {
  accent-color: var(--primary);
}
.run {
  grid-template-columns: 2fr 1fr 1fr 1.5fr auto;
  border: 1px solid var(--border);
  border-radius: 12px;
  align-items: center;
  text-align: left;
  background: var(--card);
  color: var(--text);
  padding: 12px;
  cursor: pointer;
  overflow-wrap: anywhere;
}
.run:hover,
.run[aria-pressed='true'] {
  background: var(--primary-soft);
  border-color: var(--primary);
}
.run .row {
  color: var(--primary);
}
.invalid,
[role='alert'] {
  color: var(--danger);
}
@container (max-width:700px) {
  .coords,
  .stats,
  .run {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }
  .run strong {
    grid-column: 1/-1;
  }
  .run {
    gap: 6px;
  }
}
@container (max-width:460px) {
  .legend {
    flex-basis: 100%;
    justify-content: center;
    gap: 14px;
  }
  .axis {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }
  .axis .cursor {
    grid-row: 2;
    grid-column: 1 / -1;
  }
  input[type='range'] {
    min-height: 30px;
  }
  .fields:not(.coords) {
    grid-template-columns: 1fr;
  }
  .stats div {
    padding: 10px;
  }
  .stats b {
    font-size: 1rem;
  }
  .plot {
    gap: 0;
  }
}
</style>
