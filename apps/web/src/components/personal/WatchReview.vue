<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { computed, ref, shallowRef, nextTick, onBeforeUnmount, onMounted, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { BookmarkCheck, ChevronDown, RefreshCw, Printer } from 'lucide-vue-next'
import { api, request } from '../../api/client'
import { downloadReport } from './localReport'
import { snapshots, fields, type Snapshot, type Build } from './evidenceChanges'
import {
  conflictLabel,
  unchanged,
  printable,
  review,
  categories,
  limit,
  perPage,
  type Review,
  type Filter,
  type ResponseData,
} from './watchReview'
const { locale } = useI18n()
const l = (zh: string, en: string) => (locale.value === 'en' ? en : zh)
type Profile = { id: string; alias: string; active: boolean }
type Info = { assembly: Build | null; favorite_count: number }
type Step = 'list' | 'info' | 'review' | 'verify'
const path = '/api/v1/profiles'
const profiles = shallowRef<Profile[]>([]),
  selected = ref('')
const info = shallowRef<Info>(),
  releases = shallowRef<Snapshot[]>([])
const from = ref(''),
  to = ref('')
const a = computed(() => releases.value.find((s) => s.sha256 === from.value))
const b = computed(() => releases.value.find((s) => s.sha256 === to.value))
const busy = ref<Step>(),
  failure = ref<Step | 'access' | 'changed'>()
const report = shallowRef<Review>()
const filter = ref<Filter>('all'),
  page = ref(0),
  expanded = ref<number>()
const confirming = ref(false),
  downloadFailed = ref(false)
const printButton = ref<HTMLButtonElement>(),
  cancelButton = ref<HTMLButtonElement>(),
  refreshButton = ref<HTMLButtonElement>()
const filtered = computed(
  () => report.value?.rows.filter((r) => filter.value === 'all' || filter.value === r.category) ?? [],
)
const visible = computed(() => filtered.value.slice(page.value * perPage, (page.value + 1) * perPage))
const ready = computed(
  () =>
    !busy.value &&
    selected.value &&
    a.value &&
    b.value &&
    from.value !== to.value &&
    info.value &&
    info.value.favorite_count > 0 &&
    info.value.favorite_count <= limit,
)
let active: AbortController | undefined
function stop() {
  active?.abort()
  active = undefined
  busy.value = undefined
}
function show(filterBy: Filter, offset = 0) {
  if (busy.value === 'verify') stop()
  filter.value = filterBy
  page.value = offset
  expanded.value = undefined
  confirming.value = downloadFailed.value = false
}
function invalidate() {
  if (busy.value === 'review') stop()
  report.value = undefined
  failure.value = undefined
  show('all')
}
watch([from, to], invalidate, { flush: 'sync' })
function clearProfile() {
  stop()
  invalidate()
  info.value = undefined
  releases.value = []
  from.value = to.value = ''
}
function clear() {
  clearProfile()
  selected.value = ''
}
async function run(step: Step, fn: (signal: AbortSignal) => Promise<void>) {
  stop()
  if (step !== 'verify') invalidate()
  const job = new AbortController()
  active = job
  busy.value = step
  try {
    await fn(job.signal)
  } catch (err) {
    if (job.signal.aborted) return
    const code = (err as { status?: number } | null)?.status
    if (code && [401, 403, 404, 409].includes(code)) {
      clear()
      profiles.value = []
      failure.value = 'access'
    } else {
      if (step === 'verify') clear()
      failure.value = step
    }
    if (step === 'verify') nextTick(() => refreshButton.value?.focus())
  } finally {
    if (active === job) {
      busy.value = undefined
      active = undefined
    }
  }
}
function refresh() {
  clear()
  profiles.value = []
  run('list', async (signal) => {
    const list = await api.post<Profile[]>(path, { action: 'list' }, signal)
    if (!signal.aborted) profiles.value = list.filter((p) => p.active === true)
  })
}
onMounted(refresh)
onBeforeUnmount(stop)
function choose() {
  clearProfile()
  const id = selected.value
  if (!profiles.value.some((x) => x.id === id)) return
  run('info', async (signal) => {
    const meta = await api.post<Info>(path, { action: 'review_info', id }, signal)
    if (signal.aborted) return
    if (
      ![null, 'GRCh37', 'GRCh38'].includes(meta.assembly) ||
      !Number.isSafeInteger(meta.favorite_count) ||
      meta.favorite_count < 0
    )
      throw Error('Invalid profile metadata')
    const sources =
      meta.assembly && meta.favorite_count && meta.favorite_count <= limit
        ? snapshots(await request<Snapshot[]>('GET', '/api/v1/clinvar', undefined, signal), meta.assembly)
        : []
    if (signal.aborted) return
    info.value = meta
    releases.value = sources
    from.value = sources[1]?.sha256 ?? ''
    to.value = sources[0]?.sha256 ?? ''
  })
}
function setSnapshot(side: string, event: Event) {
  const value = (event.target as HTMLSelectElement).value
  if (side === 'A') from.value = value
  else to.value = value
}
function read(id: string, first: Snapshot, second: Snapshot, signal: AbortSignal) {
  return api.post<ResponseData>(
    path,
    { action: 'review_favorites', id, from: first.sha256, to: second.sha256 },
    signal,
  )
}
function submit() {
  if (!ready.value || !info.value || !a.value || !b.value) return
  const first = a.value,
    second = b.value,
    count = info.value.favorite_count
  run('review', async (signal) => {
    const response = await read(selected.value, first, second, signal)
    if (!signal.aborted) report.value = review(response, first, second, count)
  })
}
const titles = computed(() => ({
  all: l('全部收藏', 'All favorites'),
  changed: l('收录有变化', 'Changed'),
  same: l('字段一致', 'Unchanged'),
  missing: l('两版未匹配', 'No match'),
  skipped: l('无法比较', 'Not compared'),
}))
const reason = computed(() => ({
  ok: '',
  unverified: l('序列未通过参考版本核验。', 'Sequence not verified against the assembly.'),
  not_called: l(
    '当前 VCF 未确认此等位，不能判断是否携带。',
    'The current VCF does not confirm this allele. Carrier status is unknown.',
  ),
  filtered: l(
    'FILTER 不是 PASS，可能未评估或未通过过滤。',
    'FILTER is not PASS. The call may be unassessed or failed a filter.',
  ),
  unsupported: l(
    '基因型缺失、重复记录或不支持的表示，无法精确复查。',
    'A missing genotype, duplicate records or unsupported representation prevents exact review.',
  ),
  too_many: l('匹配条数超限，未展示不完整证据。', 'Too many matches. Partial evidence withheld.'),
}))
const names = computed(() => ({
  classification: l('分类', 'Classification'),
  review: l('审查状态', 'Review status'),
  condition: l('相关条目', 'Condition'),
  conflicts: l('冲突详情', 'Conflict details'),
}))
const states = computed(() => ({
  onlyA: l('仅 A 匹配', 'Only A matched'),
  onlyB: l('仅 B 匹配', 'Only B matched'),
  changed: l('记录有变化', 'Records differ'),
  same: l('字段一致', 'Fields identical'),
}))
const caveat = computed(() =>
  l(
    '按位置、REF 与 ALT 精确复核。收录变化包括单侧匹配、编号或字段变化。未匹配表示证据未知，冲突需复核。仅供研究，不能用于诊断。',
    'Exact position and REF/ALT only. Changes include one-sided matches, different IDs or fields. A missing match is unknown evidence. Conflicts need review. Research only. No diagnosis.',
  ),
)
function ask() {
  downloadFailed.value = false
  confirming.value = true
  nextTick(() => cancelButton.value?.focus())
}
function dismiss() {
  if (!confirming.value) return
  if (busy.value === 'verify') stop()
  confirming.value = false
  nextTick(() => printButton.value?.focus())
}
function download() {
  if (!filtered.value.length || !confirming.value || !a.value || !b.value || !ready.value || !report.value)
    return
  const previous = report.value,
    first = a.value,
    second = b.value,
    id = selected.value,
    scope = filter.value
  run('verify', async (signal) => {
    const response = await read(id, first, second, signal)
    if (signal.aborted) return
    const latest =
      response.rows.length === previous.rows.length
        ? review(response, first, second, previous.rows.length)
        : null
    if (!latest || !unchanged(previous, latest)) {
      clear()
      failure.value = 'changed'
      nextTick(() => refreshButton.value?.focus())
      return
    }
    const rows = latest.rows.filter((row) => scope === 'all' || row.category === scope)
    confirming.value = false
    try {
      const file = printable(
        rows,
        scope,
        first,
        second,
        locale.value === 'en',
        titles.value,
        reason.value,
        caveat.value,
      )
      downloadReport(file, 'GenomeDock-Review.html')
    } catch {
      downloadFailed.value = true
    }
    nextTick(() => printButton.value?.focus())
  })
}
</script>
<template>
  <section id="watch-review" class="watch stack card" @keydown.esc="dismiss">
    <header class="row wrap">
      <h3><BookmarkCheck :size="19" />{{ l('收藏变异复查', 'Review favorite variants') }}</h3>
      <button
        ref="refreshButton"
        type="button"
        class="btn sm"
        id="wr-refresh"
        @click="refresh"
        :disabled="busy === 'list'"
      >
        <RefreshCw :size="14" />{{ l('刷新档案', 'Refresh profiles') }}
      </button>
    </header>
    <p class="small muted">
      {{
        l(
          '选档案时会检查 VCF 文件头、索引及参考，显示收藏数量。点击复查后再查验收藏位点并对比两份本地 ClinVar 快照。',
          'Selecting a profile checks the VCF header, indexes and reference and shows the favorite count. Start the review to check the bookmarked sites and compare two local ClinVar snapshots.',
        )
      }}
    </p>
    <form class="stack" @submit.prevent="submit" autocomplete="off">
      <div class="selects">
        <label
          >{{ l('个人档案', 'Profile') }}
          <select
            id="wr-profile"
            class="select"
            v-model="selected"
            :disabled="!profiles.length"
            @change="choose"
          >
            <option value="">{{ l('选择档案', 'Choose profile') }}</option>
            <option v-for="p in profiles" :key="p.id" :value="p.id">{{ p.alias }}</option>
          </select></label
        >
        <label v-for="side in ['A', 'B']" :key="side">
          {{ side === 'A' ? l('A · 对照快照', 'A · Baseline') : l('B · 比较快照', 'B · Comparison') }}
          <select
            :id="side === 'A' ? 'wr-from' : 'wr-to'"
            :value="side === 'A' ? from : to"
            class="select"
            :disabled="releases.length < 2"
            @change="setSnapshot(side, $event)"
          >
            <option value="">{{ l('选择快照', 'Choose snapshot') }}</option>
            <option v-for="s in releases" :key="s.sha256" :value="s.sha256">
              {{ s.date }} · {{ s.sha256.slice(0, 10) }}
            </option>
          </select></label
        >
      </div>
      <div class="notice err" role="alert" v-if="failure">
        {{
          failure === 'access'
            ? l('档案授权或数据已变化，请刷新档案。', 'Access or data changed. Refresh profiles.')
            : failure === 'changed'
              ? l(
                  '收藏或结果已变化，未下载。请重新选择档案并复查。',
                  'Favorites or results changed. Nothing downloaded. Select the profile and review again.',
                )
              : failure === 'verify'
                ? l(
                    '无法重新核验，未下载。请检查本地连接并重新复查。',
                    'Recheck failed. Nothing downloaded. Check the local connection and review again.',
                  )
                : l(
                    '无法完整读取，请核对档案、收藏和本地快照后刷新。',
                    'Could not complete the review. Check your profile, favorites and snapshots, then refresh.',
                  )
        }}
      </div>
      <div v-else-if="busy" class="small muted" role="status">
        {{
          busy === 'verify'
            ? l('下载前正在核对档案授权和结果…', 'Rechecking access and results before download…')
            : busy === 'review'
              ? l('正在本地核对收藏变异…', 'Reviewing favorites locally…')
              : l('正在读取本地信息…', 'Reading local metadata…')
        }}
      </div>
      <div v-else-if="!profiles.length" class="notice wrap">
        {{ l('暂无已授权档案。', 'No authorized profiles.') }}
        <router-link to="/profiles">{{ l('管理个人档案', 'Manage profiles') }} →</router-link>
      </div>
      <div v-else-if="info" class="small">
        <p v-if="!info.favorite_count">
          {{
            l(
              '还没有收藏变异。请在档案里收藏具体变异，基因收藏和笔记不参与比较。',
              'No favorite variants yet. Mark a variant in your profile. Genes and notes are excluded.',
            )
          }}
          <router-link to="/profiles">{{ l('管理收藏', 'Manage favorites') }} →</router-link>
        </p>
        <p v-else-if="info.favorite_count > limit">
          {{
            l(
              '收藏超过 500 条，请先减少收藏。不会截取部分数据。',
              'More than 500 favorites. Reduce the selection first. No partial review.',
            )
          }}
        </p>
        <p v-else-if="!info.assembly">
          {{
            l(
              '未确认参考版本，无法选择匹配的快照。',
              'Assembly unverified. Matching snapshots cannot be selected.',
            )
          }}
        </p>
        <p v-else-if="releases.length < 2">
          {{
            l('需要同一参考版本的两份不同快照。', 'Two different snapshots for this assembly are required.')
          }}
          <router-link to="/tools?tab=research">{{ l('管理 ClinVar', 'Manage ClinVar') }} →</router-link>
        </p>
        <p v-else-if="from && from === to">
          {{ l('请选两份不同的快照。', 'Select two different snapshots.') }}
        </p>
        <p v-else-if="a && b && a.date >= b.date">
          {{
            l(
              'B 的日期不晚于 A，按所选顺序比较。同日快照请核对哈希。',
              'B is not newer than A. Comparison follows your selection. Check same-day hashes.',
            )
          }}
        </p>
      </div>
      <div class="row wrap">
        <span class="hint small muted"
          ><template v-if="info"
            ><b class="accent"
              >{{ info.assembly || '—' }} · {{ info.favorite_count }}
              {{ l('条收藏变异', 'favorite variants') }}</b
            >
            · </template
          >{{ l('每次上限 500 条', 'Up to 500 per review') }}</span
        >
        <button id="wr-clear" type="button" class="btn" @click="clear" :disabled="!selected">
          {{ busy ? l('取消并清空', 'Cancel and clear') : l('清空', 'Clear') }}
        </button>
        <button id="wr-submit" class="btn primary" :disabled="!ready">
          {{ l('复查收藏', 'Review favorites') }}
        </button>
      </div>
    </form>
    <section id="wr-results" class="stack" v-if="report && a && b">
      <div class="row wrap between">
        <strong role="status">{{ l('复查结果', 'Review results') }} · {{ a.assembly }}</strong>
        <button
          type="button"
          class="btn sm"
          id="wr-print"
          ref="printButton"
          :aria-expanded="confirming"
          :disabled="confirming || !filtered.length"
          @click="ask"
        >
          <Printer :size="15" />{{ l('导出打印摘要', 'Export printable summary') }}
        </button>
      </div>
      <div class="notice warn row wrap" v-if="confirming">
        <p id="wr-warning" role="alert" class="hint">
          {{
            l(
              '确认后先核对授权和结果。仅导出当前筛选的全部页，含敏感位点和等位序列。HTML 未加密，请避开云同步目录。打开后可打印或另存 PDF。',
              'Confirmation rechecks access and results. The unencrypted HTML includes loci and alleles on all pages of the current filter. Avoid synced folders. Open to print or save as PDF.',
            )
          }}
        </p>
        <button ref="cancelButton" id="wr-cancel" class="btn sm" type="button" @click="dismiss">
          {{ l('取消', 'Cancel') }}
        </button>
        <button
          id="wr-confirm"
          :disabled="!ready"
          class="btn sm primary"
          type="button"
          aria-describedby="wr-warning"
          @click="download"
        >
          {{ busy === 'verify' ? l('核验中…', 'Rechecking…') : l('确认下载', 'Confirm download') }} ·
          {{ titles[filter] }} · {{ filtered.length }}
        </button>
      </div>
      <div v-else-if="downloadFailed" role="alert" class="notice err">
        {{ l('无法发起下载，请检查本地权限。', 'Download could not start. Check local permissions.') }}
      </div>
      <div class="metrics">
        <button
          type="button"
          v-for="f in categories"
          :key="f"
          :id="'wr-filter-' + f"
          :aria-pressed="filter === f"
          @click="show(f)"
        >
          <span>{{ titles[f] }}</span
          ><b>{{ report.counts[f] }}</b>
        </button>
      </div>
      <p class="small muted">{{ caveat }}</p>
      <div v-if="!visible.length" class="notice">
        {{ l('此筛选条件下没有记录。', 'No records for this filter.') }}
      </div>
      <div v-else class="items">
        <article v-for="item in visible" :key="item.index">
          <button
            class="trigger"
            type="button"
            :data-review-row="item.index"
            :aria-expanded="expanded === item.index"
            @click="expanded = expanded === item.index ? undefined : item.index"
          >
            <span class="number muted small">{{ String(item.index + 1).padStart(2, '0') }}</span>
            <b>{{ item.chr }}:{{ item.pos }}</b>
            <span class="bases">{{ item.reference }} → {{ item.alt }}</span>
            <span class="row wrap"
              ><span v-if="item.conflict" class="badge flag">{{
                conflictLabel(item.conflict, locale === 'en')
              }}</span
              ><span class="badge" :class="item.category">{{ titles[item.category] }}</span></span
            >
            <ChevronDown :size="16" />
          </button>
          <div v-if="expanded === item.index" class="stack detail">
            <p v-if="item.status !== 'ok'" class="small">{{ reason[item.status] }}</p>
            <p v-else-if="!item.diff.length" class="small">
              {{
                l(
                  '两版没有精确匹配，不能判断其意义。',
                  'Neither snapshot matched exactly. Significance is unknown.',
                )
              }}
            </p>
            <template v-for="d in item.diff" :key="d.id">
              <div class="row wrap">
                <strong>ClinVar #{{ d.id }}</strong
                ><span class="small">{{ states[d.state] }}</span>
              </div>
              <div class="pair">
                <div v-for="(rows, i) in [d.before, d.after]" :key="i">
                  <h4>
                    {{ i === 0 ? 'A' : 'B' }} · {{ (i === 0 ? a : b).date }} ·
                    {{ (i === 0 ? a : b).sha256.slice(0, 10) }}
                  </h4>
                  <p v-if="!rows.length" class="small muted">
                    {{ l('未匹配该编号，证据未知。', 'ID not matched. Evidence unknown.') }}
                  </p>
                  <dl v-for="(r, j) in rows" :key="j">
                    <template v-for="k in fields" :key="k"
                      ><template v-if="k !== 'conflicts' || r.conflict || r.conflicts">
                        <dt :class="{ mark: d.changed.includes(k) }">{{ names[k] }}</dt>
                        <dd>
                          <span v-if="k === 'conflicts' && r.conflict" class="badge flag">{{
                            l('有冲突', 'Conflict')
                          }}</span>
                          {{ r[k] || l('未知', 'Unknown') }}
                        </dd>
                      </template></template
                    >
                  </dl>
                </div>
              </div>
            </template>
          </div>
        </article>
      </div>
      <div class="row wrap between" v-if="filtered.length > perPage">
        <button class="btn sm" :disabled="!page" @click="show(filter, page - 1)">
          {{ l('上一页', 'Previous') }}
        </button>
        <span class="small muted">{{ page + 1 }} / {{ Math.ceil(filtered.length / perPage) }}</span>
        <button
          class="btn sm"
          :disabled="(page + 1) * perPage >= filtered.length"
          @click="show(filter, page + 1)"
        >
          {{ l('下一页', 'Next') }}
        </button>
      </div>
      <details>
        <summary>{{ l('查看快照来源', 'View snapshot sources') }}</summary>
        <p class="muted" v-for="(s, i) in [a, b]" :key="s.sha256">
          {{ i === 0 ? 'A' : 'B' }} · ClinVar · {{ s.assembly }} · {{ s.date }} · SHA-256 {{ s.sha256 }}
        </p>
      </details>
    </section>
  </section>
</template>
<style scoped>
.watch {
  container-type: inline-size;
  min-width: 0;
  gap: 16px;
  overflow-wrap: anywhere;
}
header,
.between {
  justify-content: space-between;
}
h3 {
  display: flex;
  align-items: center;
  gap: 9px;
  margin: 0;
  font-size: 17px;
}
h3 svg,
a,
.accent,
details > summary {
  color: var(--primary);
}
p,
h4 {
  margin: 0;
}
.selects,
.metrics,
.pair {
  display: grid;
  gap: 12px;
  align-items: end;
  grid-template-columns: repeat(3, minmax(0, 1fr));
}
label {
  display: grid;
  gap: 6px;
  min-width: 0;
  font-weight: 600;
  color: var(--text-2);
  font-size: 13px;
}
.select {
  width: 100%;
  min-width: 0;
  font-weight: 400;
  font-size: 14px;
  color: var(--text);
}
.hint {
  flex: 1 1 280px;
  line-height: 1.6;
}
.metrics {
  grid-template-columns: repeat(5, minmax(0, 1fr));
  align-items: stretch;
}
.metrics button {
  background: var(--card-2);
  border: 1px solid var(--border);
  border-radius: 12px;
  display: grid;
  padding: 12px;
  gap: 6px;
  text-align: left;
  cursor: pointer;
  font-size: 13px;
  color: var(--text-2);
  min-width: 0;
}
.metrics button[aria-pressed='true'] {
  background: var(--primary-soft);
  border-color: var(--primary);
  color: var(--primary);
}
.metrics button:hover {
  border-color: var(--primary);
}
.metrics b {
  font-size: 23px;
  line-height: 1.25;
  font-variant-numeric: tabular-nums;
}
.items {
  border: 1px solid var(--border);
  border-radius: 12px;
}
article + article {
  border-top: 1px solid var(--border);
}
.trigger {
  display: grid;
  grid-template-columns: auto minmax(100px, 1fr) minmax(0, 1fr) auto auto;
  gap: 12px;
  width: 100%;
  cursor: pointer;
  align-items: center;
  font-size: 14px;
  padding: 14px;
  text-align: left;
  background: transparent;
  border: 0;
  color: var(--text);
  border-radius: 12px;
}
.trigger:hover,
.trigger[aria-expanded='true'] {
  background: var(--card-2);
}
.trigger[aria-expanded='true'] svg {
  transform: rotate(180deg);
}
.bases,
details p {
  font-family: var(--mono);
  font-size: 13px;
}
.badge {
  font-size: 12px;
  font-weight: 600;
  border-radius: 7px;
  padding: 4px 9px;
  background: var(--bg);
  color: var(--text-2);
}
.changed {
  background: var(--violet-soft);
  color: var(--violet);
}
.flag,
.skipped {
  background: var(--warning-soft);
  color: var(--warning);
}
.detail {
  padding: 16px;
}
.pair {
  grid-template-columns: repeat(2, minmax(0, 1fr));
  align-items: stretch;
}
.pair > div {
  border: 1px solid var(--border);
  padding: 14px;
  border-radius: 12px;
}
h4 {
  color: var(--primary);
  font-size: 14px;
  margin-bottom: 8px;
}
.pair > div + div h4 {
  color: var(--violet);
}
dl {
  margin: 0;
  display: grid;
  grid-template-columns: auto minmax(0, 1fr);
  gap: 6px 14px;
  font-size: 13px;
}
dl + dl {
  margin-top: 12px;
  border-top: 1px dashed var(--border);
  padding-top: 12px;
}
dt {
  color: var(--text-2);
}
dd {
  margin: 0;
}
.mark {
  color: var(--violet);
  font-weight: 600;
}
details > summary {
  font-size: 13px;
  cursor: pointer;
}
@container (max-width:750px) {
  .selects {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }
  .selects label:first-child {
    grid-column: 1/-1;
  }
  .metrics {
    gap: 6px;
  }
  .metrics button {
    padding: 9px;
  }
  .pair {
    grid-template-columns: minmax(0, 1fr);
  }
  .trigger {
    grid-template-columns: minmax(0, 1fr) auto auto;
    gap: 8px;
  }
  .trigger .number {
    display: none;
  }
  .bases {
    grid-column: 1;
    grid-row: 2;
  }
}
@container (max-width:515px) {
  .selects {
    grid-template-columns: minmax(0, 1fr);
  }
  .metrics {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }
  .metrics button:first-child {
    grid-column: 1/-1;
    grid-template-columns: 1fr auto;
    align-items: center;
  }
  .metrics b {
    font-size: 19px;
  }
  .trigger {
    grid-template-columns: minmax(0, 1fr) auto;
  }
  .trigger > .row {
    grid-row: 3;
    grid-column: 1/-1;
  }
  .trigger > svg {
    grid-column: 2;
    grid-row: 1;
  }
  .trigger .bases {
    grid-column: 1/-1;
  }
  .detail {
    padding: 10px;
  }
  dl {
    grid-template-columns: minmax(0, 1fr);
    gap: 4px;
  }
  dd + dt {
    margin-top: 8px;
  }
}
</style>
