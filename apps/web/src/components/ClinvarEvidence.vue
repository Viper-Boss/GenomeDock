<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { computed, onMounted, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { api, errorText } from '../api/client'
interface Release {
  assembly: string
  sha256: string
  date: string
}
interface Allele {
  pos: number
  reference: string
  alternate: string
}
interface RecordRow {
  variation_id: number
  classification: string | null
  review: string | null
  condition: string | null
  conflict: boolean
  conflicts: string | null
}
const props = defineProps<{
  assembly?: string | null
  chrom?: string
  start?: number
  end?: number
  variants?: { start: number; name: string }[]
}>()
const { locale } = useI18n()
const l = (a: string, b: string) => (locale.value === 'en' ? b : a)
const libs = ref<Release[]>([]),
  selected = ref(''),
  db = computed(() => libs.value.find((x) => x.sha256 === selected.value))
const chr = ref(''),
  lo = ref<number>(),
  hi = ref<number>()
const list = ref<{ rows: Allele[]; more: boolean }>(),
  details = ref<RecordRow[]>(),
  active = ref<Allele>(),
  busy = ref(false),
  error = ref('')
const compatible = computed(() => !!props.assembly && props.assembly === db.value?.assembly)
const valid = computed(
  () =>
    !!chr.value.trim() &&
    lo.value &&
    hi.value &&
    Number.isInteger(lo.value) &&
    Number.isInteger(hi.value) &&
    lo.value > 0 &&
    hi.value >= lo.value &&
    hi.value - lo.value < 20000,
)
const manual = computed(
  () => !compatible.value || props.chrom !== chr.value || props.start !== lo.value || props.end !== hi.value,
)
const alleles = computed(
  () =>
    props.variants?.flatMap((v) => {
      const [reference, alts] = v.name.split('→')
      return alts
        .split(',')
        .filter(Boolean)
        .map((alternate) => ({ pos: v.start + 1, reference, alternate }))
    }) ?? [],
)
let generation = 0
function clear() {
  generation++
  busy.value = false
  error.value = ''
  list.value = undefined
  active.value = undefined
  details.value = undefined
}
watch([selected, chr, lo, hi], clear, { flush: 'sync' })
watch(
  () => [props.assembly, props.chrom, props.start, props.end, props.variants],
  () => {
    clear()
    chr.value = ''
    lo.value = hi.value = undefined
  },
  { flush: 'sync' },
)
async function run(fn: (n: number) => Promise<void>) {
  const n = ++generation
  error.value = ''
  busy.value = true
  try {
    await fn(n)
  } catch (e) {
    if (n === generation) error.value = errorText(e, locale.value)
  } finally {
    if (n === generation) busy.value = false
  }
}
// Changing the viewport invalidates allele results, not the local release list.
const refreshing = ref(false)
async function refresh() {
  if (refreshing.value) return
  clear()
  refreshing.value = true
  try {
    const data = await api.get<Release[]>('/api/v1/clinvar')
    clear()
    libs.value = data
    selected.value = data.find((x) => x.assembly === props.assembly)?.sha256 ?? data[0]?.sha256 ?? ''
  } catch (e) {
    error.value = errorText(e, locale.value)
  } finally {
    refreshing.value = false
  }
}
onMounted(refresh)
function current(a?: Allele) {
  if (!compatible.value) return
  chr.value = props.chrom ?? ''
  lo.value = props.start
  hi.value = props.end
  if (a) lookup(a)
  else browse()
}
const params = () => ({ sha256: selected.value, assembly: db.value?.assembly, chrom: chr.value.trim() })
function browse() {
  if (!valid.value) return
  clear()
  run(async (n) => {
    const data = await api.post<{ rows: Allele[]; more: boolean }>('/api/v1/clinvar/region', {
      ...params(),
      start: lo.value,
      end: hi.value,
    })
    if (n === generation) list.value = data
  })
}
function lookup(a: Allele) {
  active.value = a
  details.value = undefined
  run(async (n) => {
    const data = await api.post<RecordRow[]>('/api/v1/clinvar/query', { ...params(), ...a })
    if (n === generation) details.value = data
  })
}
const unknown = computed(() => l('未知', 'Unknown'))
</script>
<template>
  <section class="evidence stack">
    <div class="row wrap">
      <strong>{{ l('本地 ClinVar 变异证据', 'Local ClinVar evidence') }}</strong>
      <span class="tag">{{ l('研究预览', 'Research preview') }}</span>
      <span class="spacer" />
      <button class="btn sm" :disabled="busy || refreshing" @click="refresh">
        {{ l('刷新版本', 'Refresh releases') }}
      </button>
      <router-link v-if="chrom" class="small" to="/tools?tab=research"
        >{{ l('管理数据库', 'Manage databases') }} →</router-link
      >
    </div>
    <template v-if="db && !refreshing">
      <div class="row wrap">
        <select v-model="selected" class="select" :aria-label="l('证据版本', 'Evidence release')">
          <option v-for="x in libs" :key="x.sha256" :value="x.sha256">
            {{ x.assembly }} · {{ x.date }} · {{ x.sha256.slice(0, 8) }}
          </option>
        </select>
        <button v-if="compatible" class="btn sm" :disabled="busy" @click="current()">
          {{ l('查看当前区间证据', 'Browse current region') }}
        </button>
        <small v-else-if="chrom" class="muted">{{
          l('当前区间与库版本未确认匹配，仅可独立查库。', 'Build match unconfirmed. Standalone lookup only.')
        }}</small>
      </div>
      <div class="row wrap variants" v-if="compatible && alleles.length">
        <small>{{ l('按 VCF 的 REF / ALT 精确查询', 'Exact VCF REF / ALT lookup') }}</small>
        <button class="btn sm" v-for="(a, i) in alleles" :key="i" :disabled="busy" @click="current(a)">
          {{ a.pos }} {{ a.reference }} → {{ a.alternate }}
        </button>
      </div>
      <form class="row wrap" @submit.prevent="browse">
        <input
          class="input"
          v-model="chr"
          maxlength="128"
          :placeholder="l('染色体', 'Sequence')"
          :aria-label="l('查库染色体', 'Database chromosome')"
        />
        <input
          class="input"
          v-model.number="lo"
          type="number"
          min="1"
          max="4294967295"
          :placeholder="l('起点', 'Start')"
          :aria-label="l('查库起点', 'Database start')"
        />
        <input
          class="input"
          v-model.number="hi"
          type="number"
          min="1"
          max="4294967295"
          :placeholder="l('终点', 'End')"
          :aria-label="l('查库终点', 'Database end')"
        />
        <button class="btn" :disabled="busy || !valid">{{ l('按区间查库', 'Search database') }}</button>
        <small>1–20,000 bp</small>
      </form>
      <template v-if="active || list">
        <small
          >{{ manual ? l('独立数据库区间', 'Standalone database region') : l('参考区间', 'Reference region') }} ·
          {{ db.assembly }} · {{ chr }}:{{ lo }}–{{ hi }} ·
          {{ l('数据库收录情况不能证明个人携带。', 'Database records cannot establish carrier status.') }}</small
        >
        <div class="row wrap variants" v-if="list">
          <button
            v-for="(a, i) in list.rows"
            :key="i"
            class="btn sm"
            :class="{ primary: active === a }"
            @click="lookup(a)"
            :disabled="busy"
          >
            {{ a.pos }} {{ a.reference }} → {{ a.alternate }}
          </button>
          <small v-if="list.more">{{
            l('仅显示前 100 项，请缩小范围。', 'First 100 alleles. Narrow this interval.')
          }}</small>
        </div>
        <strong v-if="active">{{ active.pos }} {{ active.reference }} → {{ active.alternate }}</strong>
        <div class="notice" v-if="list?.rows.length === 0 || details?.length === 0">
          {{ l('本版没有精确匹配，证据未知。', 'No exact match. Evidence unknown.') }}
        </div>
        <article v-for="(r, i) in details" :key="i">
          <div class="row wrap">
            <b>ClinVar #{{ r.variation_id }}</b
            ><span v-if="r.conflict" class="notice"
              >{{ l('存在冲突', 'Conflicting evidence') }} · {{ r.conflicts || unknown }}</span
            >
          </div>
          <dl>
            <dt>{{ l('分类', 'Classification') }}</dt>
            <dd>{{ r.classification || unknown }}</dd>
            <dt>{{ l('审查状态', 'Review status') }}</dt>
            <dd>{{ r.review || unknown }}</dd>
            <dt>{{ l('相关条目', 'Condition') }}</dt>
            <dd>{{ r.condition || unknown }}</dd>
          </dl>
        </article>
        <small class="muted">ClinVar · {{ db.date }} · SHA-256 {{ db.sha256 }}</small>
      </template>
      <small class="muted">{{
        l(
          '按起始位置检索大写 A/C/G/T/N 序列（每项最多 10,000 bp），未做归一化。缺失或冲突不代表正常，结果仅供研究，请交由专业人员复核。',
          'By start position, uppercase A/C/G/T/N only (up to 10,000 bp per allele), without normalization. Missing or conflicting data cannot establish health. Research only. Seek professional review.',
        )
      }}</small>
    </template>
    <small v-else-if="!refreshing && !error && !busy">{{
      l('请先在研究预览中导入本地 ClinVar 库。', 'Import a ClinVar database in Research preview.')
    }}</small>
    <div v-if="error" role="alert" class="notice">{{ error }}</div>
  </section>
</template>
<style scoped>
.evidence {
  border-top: 1px solid var(--border);
  padding-top: 16px;
  gap: 12px;
  overflow-wrap: anywhere;
  min-width: 0;
}
article {
  background: var(--bg);
  padding: 16px;
  border-radius: 12px;
}
dl {
  display: grid;
  grid-template-columns: auto minmax(0, 1fr);
  gap: 8px 18px;
  font-size: 14px;
  margin-bottom: 0;
}
dt {
  color: var(--text-2);
}
dd {
  margin: 0;
}
input {
  width: 140px;
  min-width: 0;
  flex: 1 1 108px;
}
select {
  width: auto;
  max-width: 100%;
}
.variants {
  max-height: 156px;
  overflow: auto;
}
.variants button {
  max-width: 100%;
  white-space: normal;
  height: auto;
  overflow-wrap: anywhere;
}
</style>
