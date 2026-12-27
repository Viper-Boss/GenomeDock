<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { ref, reactive, computed, watch, onMounted, onBeforeUnmount, nextTick } from 'vue'
import { useI18n } from 'vue-i18n'
import { api } from '../api/client'
import { profileError, profileMessage, type ProfileError } from './profileError'
import { Star, BookMarked } from 'lucide-vue-next'
type Gene = { kind: 'gene'; chr: string; index: string; gid: string; symbol: string; lo: number; hi: number }
type Target =
  | Gene
  | { kind: 'variant'; chr: string; pos: number; reference: string; alt: string }
  | { kind: 'journal' }
type Note = { target: Target; favorite: boolean; body: string; updated: string }
type Seq = { chr: string; length: number; clinical: boolean }
type Data = { sequences: Seq[]; reference_id: string; assembly: string | null; notes: Note[] }
type Library = { id: string; reference_id: string; release: string; sha256: string }
type CV = { assembly: string; sha256: string; date: string }
type Row = {
  pos: number
  reference: string
  alt: string
  gt: string
  index: number
  zygosity: 'het' | 'hom' | 'hap'
  qual: number | null
  kind: string
  filter: string
  count: number | null
  conflict: boolean
  evidence: { classification: string | null; variation_id: number; review: string | null }[]
}
type Result = {
  records: number
  missing: number
  unsupported: number
  reference_only: number
  carried: number
  total: number
  rows: Row[]
}
const props = defineProps<{ id: string; alias: string; gene: string }>()
const { locale } = useI18n(),
  l = (a: string, b: string) => (locale.value === 'en' ? b : a)
const data = ref<Data>(),
  libs = ref<Library[]>([]),
  db = ref<CV[]>([]),
  lib = ref(''),
  term = ref(props.gene),
  genes = ref<Gene[]>(),
  more = ref(false)
const notes = ref<Note[]>([]),
  editing = ref<Target>(),
  body = ref(''),
  star = ref(false),
  erase = ref(false),
  needle = ref(''),
  only = ref(false)
const result = ref<Result>(),
  page = ref(0),
  busy = ref(false),
  failure = ref<ProfileError>(),
  saved = ref(false)
const error = computed(() => profileMessage(failure.value, locale.value))
const editor = ref<HTMLTextAreaElement>()
const initial = ref({ body: '', star: false })
const writing = ref(false),
  discard = ref(false)
const dirty = computed(
  () => !!editing.value && (body.value !== initial.value.body || star.value !== initial.value.star),
)
const protectedNote = computed(() => writing.value || dirty.value)
function focusNote() {
  editor.value?.scrollIntoView?.({ block: 'center' })
  editor.value?.focus()
}
defineExpose({ protectedNote, focusNote })
const life = new AbortController()
onBeforeUnmount(() => life.abort())
const q = reactive({
  chr: '',
  lo: 1,
  hi: 1,
  kind: '',
  zygosity: '',
  pass: true,
  min_qual: '' as string | number,
  clinvar: '',
  evidence: '',
})
const seq = computed(() => data.value?.sequences.find((s) => s.chr === q.chr))
const valid = computed(
  () =>
    Number.isInteger(q.lo) &&
    Number.isInteger(q.hi) &&
    q.lo > 0 &&
    q.hi >= q.lo &&
    q.hi < q.lo + 2000000 &&
    q.hi <= (seq.value?.length || 0) &&
    (q.min_qual === '' || +q.min_qual >= 0),
)
const zyg = computed(() => ({
  het: l('杂合', 'Heterozygous'),
  hom: l('纯合', 'Homozygous'),
  hap: l('单倍体', 'Haploid'),
}))
const label = (t: Target) =>
  t.kind === 'gene'
    ? t.symbol + ' · ' + t.gid + ' · ' + t.chr + ':' + t.lo + '–' + t.hi
    : t.kind === 'variant'
      ? t.chr + ':' + t.pos + ' ' + t.reference + ' → ' + t.alt
      : l('档案研究日志', 'Profile journal')
const shown = computed(() =>
  notes.value.filter(
    (n) =>
      (!only.value || n.favorite) &&
      (label(n.target) + ' ' + n.body).toLowerCase().includes(needle.value.toLowerCase().trim()),
  ),
)
function release(id: string) {
  return libs.value.find((x) => x.id === id)?.release
}
function lookup(t: Target) {
  return notes.value.find(
    (n) =>
      label(n.target) === label(t) &&
      (t.kind !== 'gene' || (n.target.kind === 'gene' && n.target.index === t.index)),
  )
}
const variant = (r: Row): Target => ({
  kind: 'variant',
  chr: q.chr,
  pos: r.pos,
  reference: r.reference,
  alt: r.alt,
})
const send = <T,>(action: string, fields: object = {}) =>
  api.post<T>('/api/v1/profiles', { action, id: props.id, ...fields }, life.signal)
async function task(fn: () => Promise<void>) {
  if (busy.value) return
  busy.value = true
  failure.value = undefined
  saved.value = false
  try {
    await fn()
  } catch (e) {
    if (life.signal.aborted) return
    failure.value = profileError(e)
    if (failure.value === 'access') {
      data.value = undefined
      notes.value = []
      closeEditor()
      needle.value = ''
      genes.value = undefined
      result.value = undefined
    }
  } finally {
    busy.value = false
  }
}
function range(chr: string, lo = 1, hi = lo + 999999) {
  q.chr = chr
  q.lo = lo
  q.hi = Math.min(hi, seq.value?.length || 0)
  if (!seq.value?.clinical) q.clinvar = ''
}
function move(direction: number) {
  const width = q.hi - q.lo + 1
  range(q.chr, Math.max(1, q.lo + direction * width), direction < 0 ? q.lo - 1 : q.hi + width)
}
onMounted(() =>
  task(async () => {
    const d = await send<Data>('open')
    if (life.signal.aborted) return
    data.value = d
    notes.value = d.notes
    range(d.sequences[0].chr)
    libs.value = (await api.get<Library[]>('/api/v1/genes')).filter((a) => a.reference_id === d.reference_id)
    if (life.signal.aborted) return
    lib.value = libs.value[0]?.id || ''
    db.value = (await api.get<CV[]>('/api/v1/clinvar')).filter((a) => a.assembly === d.assembly)
  }),
)
let turn = 0,
  generation = 0
watch(
  [lib, term],
  () => {
    generation++
    genes.value = undefined
  },
  { flush: 'sync' },
)
watch(
  q,
  () => {
    turn++
    result.value = undefined
    page.value = 0
  },
  { flush: 'sync' },
)
watch(
  () => q.clinvar,
  () => (q.evidence = ''),
  { flush: 'sync' },
)
function find() {
  return task(async () => {
    const n = ++generation
    const hit = await api.post<{ rows: Gene[]; more: boolean }>('/api/v1/genes/search', {
      id: lib.value,
      reference_id: data.value?.reference_id,
      query: term.value.trim(),
    })
    if (n !== generation) return
    genes.value = hit.rows.map(({ chr, gid, symbol, lo, hi }) => ({
      kind: 'gene',
      index: lib.value,
      chr,
      gid,
      symbol,
      lo,
      hi,
    }))
    more.value = hit.more
  })
}
function browse(p = 0) {
  if (!valid.value) return
  return task(async () => {
    const n = ++turn
    result.value = undefined
    const res = await send<Result>('browse', {
      query: {
        ...q,
        min_qual: q.min_qual === '' ? null : Number(q.min_qual),
        page: p,
        clinvar: q.clinvar || null,
      },
    })
    if (n === turn) {
      result.value = res
      page.value = p
    }
  })
}
function jump(t: Target) {
  if (t.kind === 'journal') return
  if (!data.value?.sequences.some((s) => s.chr === t.chr)) {
    failure.value = 'sequence'
    return
  }
  if (t.kind === 'gene') range(t.chr, t.lo, t.hi)
  else range(t.chr, t.pos, t.pos)
  browse()
}
function edit(t: Target) {
  if (protectedNote.value || busy.value) return
  const old = lookup(t)
  editing.value = t
  star.value = old?.favorite ?? t.kind !== 'journal'
  body.value = old?.body || ''
  initial.value = { body: body.value, star: star.value }
  erase.value = false
  discard.value = false
  saved.value = false
  nextTick(() => editor.value?.focus())
}
function closeEditor() {
  editing.value = undefined
  initial.value = { body: '', star: false }
  body.value = ''
  star.value = erase.value = discard.value = false
}
function cancelEdit() {
  if (writing.value) return
  if (dirty.value && !discard.value) {
    discard.value = true
    erase.value = false
  } else closeEditor()
}
watch(
  [star, body],
  () => {
    erase.value = discard.value = false
  },
  { flush: 'sync' },
)
async function save(remove = false) {
  const target = editing.value
  if (busy.value || !target || (remove && !erase.value)) return
  writing.value = true
  discard.value = erase.value = false
  try {
    await task(async () => {
      const updated = await send<Note[]>(remove ? 'remove' : 'save', {
        target,
        ...(remove ? {} : { favorite: star.value, body: body.value }),
      })
      if (life.signal.aborted) return
      if (!Array.isArray(updated)) throw Error()
      notes.value = updated
      closeEditor()
      saved.value = true
    })
  } finally {
    writing.value = false
  }
}
function removeNote() {
  if (erase.value) return save(true)
  erase.value = true
  discard.value = false
}
</script>
<template>
  <div role="alert" class="notice" v-if="error && !editing">{{ error }}</div>
  <div v-if="!data && busy" role="status">{{ l('核对参考与样本…', 'Checking sample and reference…') }}</div>
  <div v-if="data" class="desk">
    <section class="card stack query">
      <div class="row wrap">
        <h2>{{ alias }}</h2>
        <span class="tag">{{ data.assembly || l('自定义参考', 'Custom reference') }}</span
        ><span class="small muted"
          >{{ data.sequences.length }} {{ l('条序列匹配', 'matched sequences') }}</span
        >
      </div>
      <form class="row wrap" v-if="libs.length" @submit.prevent="find">
        <select class="select" v-model="lib" :aria-label="l('注释版本', 'Annotation')">
          <option v-for="g in libs" :value="g.id" :key="g.id">
            {{ g.release }} · {{ g.sha256.slice(0, 8) }}
          </option>
        </select>
        <input
          id="profile-gene"
          class="input"
          v-model="term"
          :placeholder="l('基因名或 ID', 'Gene name or ID')"
          :aria-label="l('基因名或 ID', 'Gene name or ID')"
        />
        <button class="btn" :disabled="busy || !term.trim()">{{ l('搜索基因', 'Find gene') }}</button>
      </form>
      <div v-else class="small muted">
        {{
          l(
            '当前参考没有基因注释，可按坐标浏览。请先在基因组工作台安装匹配的 GTF。',
            'Browse by coordinates or install a matching GTF in Explorer.',
          )
        }}
        <router-link to="/explorer">{{ l('工作台', 'Explorer') }}</router-link>
      </div>
      <div v-if="genes" class="hits stack">
        <div v-if="!genes.length" class="small">{{ l('没有命中', 'No matches') }}</div>
        <div class="row wrap" v-for="g in genes" :key="g.chr + g.gid">
          <button class="btn sm" :disabled="busy" @click="jump(g)">{{ label(g) }}</button>
          <button class="btn sm" :disabled="busy || protectedNote" @click="edit(g)">
            {{ lookup(g)?.favorite ? '★' : '☆' }} {{ l('收藏与笔记', 'Bookmark & notes') }}
          </button>
        </div>
        <small v-if="more">{{
          l('仅显示前 30 条，请细化搜索。', 'First 30 only. Narrow the search.')
        }}</small>
      </div>
      <div class="fields">
        <label
          >{{ l('染色体', 'Sequence')
          }}<select class="select" :value="q.chr" @change="range(($event.target as HTMLSelectElement).value)">
            <option v-for="s in data.sequences" :value="s.chr" :key="s.chr">{{ s.chr }}</option>
          </select></label
        >
        <label
          >{{ l('起点', 'Start') }}<input type="number" min="1" class="input" v-model.number="q.lo"
        /></label>
        <label>{{ l('终点', 'End') }}<input type="number" class="input" v-model.number="q.hi" /></label>
        <label
          >{{ l('变异类型', 'Type')
          }}<select id="profile-kind" v-model="q.kind" class="select">
            <option value="">{{ l('全部类型', 'All types') }}</option>
            <option>SNV</option>
            <option>INDEL</option>
            <option>MNV</option>
          </select></label
        >
        <label
          >{{ l('基因型', 'Genotype')
          }}<select v-model="q.zygosity" class="select">
            <option value="">{{ l('全部', 'All') }}</option>
            <option v-for="(name, k) in zyg" :key="k" :value="k">{{ name }}</option>
          </select></label
        >
        <label
          >{{ l('最低 QUAL', 'Min QUAL')
          }}<input
            class="input"
            type="number"
            min="0"
            step="any"
            v-model.number="q.min_qual"
            :placeholder="l('不限', 'Any')"
        /></label>
      </div>
      <div class="row wrap">
        <label class="small"
          ><input type="checkbox" v-model="q.pass" /> {{ l('仅 PASS', 'PASS only') }}</label
        >
        <template v-if="seq?.clinical && db.length">
          <select class="select" v-model="q.clinvar" aria-label="ClinVar">
            <option value="">{{ l('不查 ClinVar', 'No ClinVar lookup') }}</option>
            <option v-for="d in db" :key="d.sha256" :value="d.sha256">
              ClinVar · {{ d.date }} · {{ d.sha256.slice(0, 8) }}
            </option>
          </select>
          <select class="select" v-if="q.clinvar" v-model="q.evidence" :aria-label="l('证据', 'Evidence')">
            <option value="">{{ l('全部证据', 'Any evidence') }}</option>
            <option value="found">{{ l('有记录', 'Matched') }}</option>
            <option value="conflict">{{ l('有冲突', 'Conflict') }}</option>
            <option value="absent">{{ l('未收录', 'No record') }}</option>
          </select>
        </template>
        <small v-else class="muted">{{
          l('本序列无适用的本地 ClinVar 库', 'No compatible local ClinVar index')
        }}</small>
      </div>
      <div class="row wrap">
        <button id="profile-run" class="btn primary" @click="browse()" :disabled="!valid || busy">
          {{ busy ? l('处理中…', 'Working…') : l('筛选变异', 'Find variants') }}
        </button>
        <button class="btn sm" :disabled="busy || !valid || q.lo <= 1" @click="move(-1)">
          {{ l('上一区间', 'Previous interval') }}
        </button>
        <button class="btn sm" :disabled="busy || !valid || q.hi === (seq?.length || 0)" @click="move(1)">
          {{ l('下一区间', 'Next interval') }}
        </button>
      </div>
      <small :class="valid ? 'muted' : 'notice'"
        >{{
          l(
            '按起点筛选，坐标从 1 开始，含两端。每次最多 200 万碱基、1 万条记录。序列长度',
            'Filter by start, 1-based inclusive. Up to 2 Mb and 10,000 records. Sequence length',
          )
        }}
        {{ seq?.length.toLocaleString() }} bp</small
      >
      <template v-if="result">
        <div class="row wrap" role="status">
          <b
            >{{ l('命中', 'Matches') }} {{ result.total }} / {{ result.carried }}
            {{ l('条携带的 ALT', 'carried ALTs') }}</b
          ><span class="small muted"
            >{{ l('原始记录', 'Records') }} {{ result.records }} · {{ l('参考型', 'Ref') }}
            {{ result.reference_only }} · {{ l('缺失或倍性未知', 'Missing/unsupported ploidy') }}
            {{ result.missing }} · {{ l('不支持', 'Unsupported') }} {{ result.unsupported }}</span
          >
        </div>
        <div class="variant" v-for="(r, i) in result.rows" :key="i">
          <div class="row wrap">
            <span class="tag">{{ r.kind }}</span
            ><b>{{ q.chr }} · {{ r.pos.toLocaleString() }}</b
            ><code>{{ r.reference }} → {{ r.alt }}</code
            ><span class="spacer" />
            <button class="btn sm" @click="edit(variant(r))" :disabled="busy || protectedNote">
              {{ lookup(variant(r))?.favorite ? '★' : '☆' }} {{ l('记笔记', 'Note') }}
            </button>
          </div>
          <div class="small muted">
            {{ zyg[r.zygosity] }} · GT {{ r.gt }} · ALT #{{ r.index }} · QUAL {{ r.qual ?? '—' }} ·
            {{ r.filter }}
          </div>
          <details v-if="r.count !== null">
            <summary>ClinVar · {{ r.count }} {{ r.conflict ? l('记录存在冲突', 'Conflict') : '' }}</summary>
            <p v-for="(h, j) in r.evidence" :key="j">
              #{{ h.variation_id }} · {{ h.classification || '—' }} · {{ h.review || '—' }}
            </p>
            <small v-if="r.count > 3">{{ l('显示前 3 条', 'First 3 shown') }}</small>
          </details>
        </div>
        <div v-if="result.total > 50" class="row wrap">
          <button class="btn sm" :disabled="!page" @click="browse(page - 1)">
            {{ l('上一页', 'Previous') }}</button
          >{{ page + 1 }} / {{ Math.ceil(result.total / 50)
          }}<button class="btn sm" :disabled="(page + 1) * 50 >= result.total" @click="browse(page + 1)">
            {{ l('下一页', 'Next') }}
          </button>
        </div>
        <small class="muted">{{
          l(
            '只列出基因型完整、最长 100 bp 的 A/C/G/T 等位基因。ClinVar 按坐标与等位基因精确查询，未归一化可能漏匹配。无结果不代表正常，不能用于诊断。',
            'Complete calls with A/C/G/T alleles up to 100 bp. Exact ClinVar matching can miss equivalent representations. Absence is not reassurance. No diagnosis.',
          )
        }}</small>
      </template>
    </section>
    <section class="card stack journal">
      <div class="row wrap">
        <BookMarked :size="19" /><b>{{ l('收藏与研究笔记', 'Bookmarks & notes') }} · {{ notes.length }}</b
        ><span class="spacer" /><button
          id="note-journal"
          class="btn sm"
          :disabled="busy || protectedNote"
          @click="edit({ kind: 'journal' })"
        >
          {{ l('研究日志', 'Journal') }}
        </button>
      </div>
      <form class="stack" v-if="editing" @submit.prevent="save()">
        <b>{{ label(editing) }}</b>
        <div role="alert" class="notice err" v-if="error">{{ error }}</div>
        <textarea
          id="research-note"
          ref="editor"
          :disabled="writing"
          class="input"
          maxlength="2000"
          rows="5"
          spellcheck="false"
          autocomplete="off"
          v-model="body"
          :aria-label="l('笔记内容', 'Note text')"
          :placeholder="l('记录观察、疑问与资料来源…', 'Observations, questions, sources…')"
        ></textarea>
        <label class="small"
          ><input type="checkbox" v-model="star" :disabled="writing" /> {{ l('加入收藏', 'Bookmark') }}</label
        >
        <small v-if="protectedNote" class="muted" role="status">{{
          writing
            ? l('正在更新笔记，请稍候。', 'Updating note. Please wait.')
            : l(
                '草稿仅在本页。请保存或放弃后再切换。',
                'Draft on this page only. Save or discard before switching.',
              )
        }}</small>
        <div class="row wrap">
          <button id="note-save" class="btn primary sm" :disabled="busy || (!star && !body.trim())">
            {{ l('保存', 'Save') }}</button
          ><button id="note-cancel" type="button" class="btn sm" :disabled="writing" @click="cancelEdit">
            {{ discard ? l('确认放弃草稿', 'Confirm discard') : l('取消', 'Cancel') }}
          </button>
          <button v-if="discard" class="btn sm" type="button" @click="discard = false">
            {{ l('继续编辑', 'Keep editing') }}
          </button>
          <button v-if="lookup(editing)" class="btn sm" type="button" :disabled="busy" @click="removeNote">
            {{ erase ? l('确认删除', 'Confirm delete') : l('删除', 'Delete') }}
          </button>
        </div>
      </form>
      <small v-if="saved" role="status">{{ l('已更新本地笔记', 'Local notes updated') }}</small>
      <div class="row wrap" v-if="notes.length">
        <input
          class="input"
          v-model="needle"
          :aria-label="l('搜索笔记', 'Search notes')"
          :placeholder="l('搜索笔记', 'Search notes')"
        /><label class="small"><input type="checkbox" v-model="only" /> {{ l('仅收藏', 'Starred') }}</label>
      </div>
      <div v-if="!shown.length" class="muted small">
        {{
          l(
            '暂无条目。在基因或变异旁点击 ☆，或打开研究日志添加笔记。',
            'No entries. Use ☆ on a gene or variant, or write in your journal.',
          )
        }}
      </div>
      <article v-for="(n, i) in shown" :key="i">
        <b><Star v-if="n.favorite" :size="15" fill="#e8af43" color="#c48a21" /> {{ label(n.target) }}</b>
        <div v-if="n.target.kind === 'gene'" class="small muted">
          {{ release(n.target.index) || l('原注释已移除', 'Index removed') }} ·
          {{ n.target.index.slice(0, 8) }}
        </div>
        <p>{{ n.body }}</p>
        <div class="row wrap">
          <small class="muted">{{ new Date(n.updated).toLocaleDateString(locale) }}</small
          ><span class="spacer" /><button
            class="btn sm"
            :disabled="busy || protectedNote"
            @click="edit(n.target)"
          >
            {{ l('编辑', 'Edit') }}</button
          ><button v-if="n.target.kind !== 'journal'" class="btn sm" @click="jump(n.target)" :disabled="busy">
            {{ l('定位', 'Locate') }}
          </button>
        </div>
      </article>
    </section>
  </div>
</template>
<style scoped>
.desk {
  display: grid;
  gap: 16px;
  grid-template-columns: minmax(0, 1.85fr) minmax(280px, 1fr);
  align-items: start;
}
.desk section {
  padding: 20px;
  min-width: 0;
  overflow-wrap: anywhere;
}
.desk :is(input, select, textarea) {
  max-width: 100%;
  min-width: 0;
}
.fields {
  display: grid;
  grid-template-columns: repeat(3, minmax(0, 1fr));
  gap: 12px;
}
.fields label {
  font-size: 13px;
  color: var(--text-2);
}
.fields :is(input, select),
.journal textarea {
  display: block;
  width: 100%;
  margin-top: 5px;
}
.journal textarea {
  height: auto;
  resize: vertical;
}
.hits {
  max-height: 210px;
  overflow: auto;
}
.variant,
article,
.journal form {
  padding-top: 13px;
  border-top: 1px solid var(--border);
}
.variant .muted {
  margin-top: 8px;
}
article p {
  white-space: pre-wrap;
  font-size: 14px;
  line-height: 1.55;
}
.desk button {
  white-space: normal;
  height: auto;
  min-height: 32px;
}
@media (max-width: 1120px) {
  .desk {
    grid-template-columns: minmax(0, 1fr);
  }
  .journal:has(form) {
    order: -1;
  }
}
@media (max-width: 650px) {
  .fields {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }
  .desk section {
    padding: 14px;
  }
}
</style>
