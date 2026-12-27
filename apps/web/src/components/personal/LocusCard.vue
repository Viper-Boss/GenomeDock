<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, shallowRef, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import {
  Search,
  RefreshCw,
  ScanLine,
  ArrowRight,
  Star,
  GitCompare,
  BookOpen,
  ShieldCheck,
} from 'lucide-vue-next'
import { api, request } from '../../api/client'
import { snapshots, type Snapshot as Release } from './evidenceChanges'
import {
  atPosition,
  comparison,
  depthParts,
  knownAssembly,
  pageSize,
  position,
  type Sequence,
  type Locus,
  type CallSummary,
} from './locus'

type Profile = { id: string; alias: string; active: boolean }

type Opened = {
  assembly: string | null
  sequences: Sequence[]
  notes: { favorite: boolean; target: { kind: string; chr?: string; pos?: number } }[]
}
const emit = defineEmits<{ compare: [value: Locus] }>()
const { locale } = useI18n()
const l = (zh: string, en: string) => (locale.value === 'en' ? en : zh)
const unknown = computed(() => l('未知', 'Unknown'))
const profiles = shallowRef<Profile[]>([]),
  profile = ref('')
const libraries = shallowRef<Release[]>([]),
  release = ref(''),
  libraryFailed = ref(false)
const seqs = shallowRef<Sequence[]>([]),
  chr = ref(''),
  base = ref(''),
  assembly = ref<string | null>(null)
const saved = shallowRef<{ chr: string; pos: number }[]>([])
const sequence = computed(() => seqs.value.find((s) => s.chr === chr.value))
const pos = computed(() => position(base.value, sequence.value?.length ?? 0))
const build = computed(() => knownAssembly(assembly.value, sequence.value))
const compatible = computed(() => (build.value ? snapshots(libraries.value, build.value) : []))
const selectedDb = computed(() => compatible.value.find((d) => d.sha256 === release.value))
const result = shallowRef<CallSummary>(),
  page = ref(0),
  failure = ref<{ status?: number; code?: string }>(),
  busy = ref(false)
// Keep paths, aliases and raw tool output out of the error message.
const error = computed(() => {
  if (!failure.value) return ''
  const { status, code } = failure.value
  if (status === 401 || status === 403)
    return l(
      '无法访问档案。请确认登录状态、目录权限和样本授权后刷新。',
      'Access unavailable. Verify login, directory access and sample consent, then refresh.',
    )
  if (status === 404)
    return l(
      '本地数据未找到。请刷新并检查档案、文件和数据库版本。',
      'Local data not found. Refresh and check the profile, file and database release.',
    )
  if (status === 409)
    return l(
      '任务繁忙或档案已变化。请稍后刷新重试，并核对原文件。',
      'Tasks are busy or profile data changed. Check the source file and refresh shortly.',
    )
  if (code === 'REFERENCE_MISMATCH' || code === 'REFERENCE_MISSING')
    return l(
      '参考校验失败。请核对 VCF、索引、参考序列的名称、长度、M5 和所选数据库版本。',
      'Reference check failed. Check the VCF, index, sequence names, lengths, M5 and selected database release.',
    )
  if (status === 503 || code === 'ENGINE_NOT_FOUND')
    return l(
      '本地读取工具不可用。请检查 samtools 和 bcftools 的安装。',
      'Local reader unavailable. Check the samtools and bcftools installations.',
    )
  if (status === 422)
    return l(
      '无法读取该档案或位点。请检查单样本 BGZF VCF、索引、GT 格式和记录数量。',
      'Cannot read this profile or locus. Check the single-sample BGZF VCF, index, GT format and record count.',
    )
  return l(
    '读取失败。请检查本地服务、参考、索引和所选数据库版本。',
    'Read failed. Check the local service, reference, index and selected release.',
  )
})
const cards = computed(
  () =>
    result.value?.rows.map((row) => ({
      row,
      parts: depthParts(row),
      link: comparison(assembly.value, sequence.value, pos.value, row),
    })) ?? [],
)
const zyg = computed(() => ({
  het: l('杂合', 'Heterozygous'),
  hom: l('纯合', 'Homozygous'),
  hap: l('单倍体', 'Haploid'),
}))
let active: AbortController | undefined
let loadingProfile = false
function clearResult() {
  active?.abort()
  busy.value = false
  result.value = undefined
  failure.value = undefined
  page.value = 0
}
function clearProfile() {
  clearResult()
  seqs.value = []
  chr.value = base.value = release.value = ''
  assembly.value = null
  saved.value = []
  libraries.value = []
  libraryFailed.value = false
}
async function run(fn: (signal: AbortSignal) => Promise<void>) {
  clearResult()
  const controller = new AbortController()
  active = controller
  busy.value = true
  try {
    await fn(controller.signal)
  } catch (e) {
    if (controller.signal.aborted) return
    const { status, body } = (e ?? {}) as { status?: number; body?: { code?: string } }
    if (status === 401 || status === 403 || status === 409 || status === 404) {
      profiles.value = []
      profile.value = ''
      clearProfile()
    }
    failure.value = { status, code: body?.code }
  } finally {
    if (active === controller) {
      busy.value = false
      active = undefined
    }
  }
}
function refresh() {
  profile.value = ''
  profiles.value = []
  clearProfile()
  run(async (signal) => {
    const list = await api.post<Profile[]>('/api/v1/profiles', { action: 'list' }, signal)
    if (!signal.aborted) profiles.value = list.filter((p) => p.active)
  })
}
function open() {
  clearProfile()
  const id = profile.value
  if (!id) return
  run(async (signal) => {
    const data = await api.post<Opened>('/api/v1/profiles', { action: 'open', id }, signal)
    if (signal.aborted) return
    let libs: Release[] = []
    if (data.assembly) {
      try {
        libs = await request<Release[]>('GET', '/api/v1/clinvar', undefined, signal)
      } catch (e) {
        if (signal.aborted) return
        if ([401, 403].includes((e as { status: number })?.status)) throw e
        libraryFailed.value = true
      }
    }
    if (signal.aborted) return
    assembly.value = data.assembly
    libraries.value = libs
    seqs.value = data.sequences
    loadingProfile = true
    chr.value = data.sequences[0]?.chr ?? ''
    loadingProfile = false
    const byName = new Map(data.sequences.map((s) => [s.chr, s.length]))
    const unique = new Map<string, { chr: string; pos: number }>()
    for (const { favorite, target: t } of data.notes) {
      if (
        favorite &&
        t.kind === 'variant' &&
        t.chr &&
        t.pos &&
        position(String(t.pos), byName.get(t.chr) ?? 0)
      )
        unique.set(t.chr + ':' + t.pos, { chr: t.chr, pos: t.pos })
    }
    saved.value = [...unique.values()]
  })
}
function jump(event: Event) {
  const field = event.target as HTMLSelectElement
  if (!field.value) return
  const i = Number(field.value)
  field.value = ''

  const note = saved.value[i]
  if (note) {
    chr.value = note.chr
    base.value = String(note.pos)
  }
}
function inspect(next = 0) {
  const n = pos.value,
    id = profile.value
  if (!n || !id || busy.value || !sequence.value || next < 0 || next > 400) return
  const query = atPosition(chr.value, n, selectedDb.value?.sha256 ?? '', next)
  run(async (signal) => {
    const data = await api.post<CallSummary>('/api/v1/profiles', { action: 'browse', id, query }, signal)
    if (signal.aborted) return
    if (data.rows.some((r) => r.pos !== n)) throw Error('Unexpected position')
    result.value = data
    page.value = next
  })
}
watch(
  chr,
  () => {
    if (!loadingProfile) {
      base.value = ''
      release.value = ''
      clearResult()
    }
  },
  { flush: 'sync' },
)
watch([base, release], clearResult, { flush: 'sync' })
onMounted(refresh)
onBeforeUnmount(() => active?.abort())
</script>
<template>
  <section id="locus-card" class="card stack locus" aria-labelledby="locus-title">
    <header class="row wrap">
      <h2 id="locus-title"><ScanLine :size="20" />{{ l('位点证据卡', 'Locus evidence') }}</h2>
      <span class="tag">{{ l('研究预览', 'Research preview') }}</span>
      <button type="button" class="btn sm" id="locus-refresh" @click="refresh">
        <RefreshCw :size="14" />{{ l('刷新档案', 'Refresh profiles') }}
      </button>
    </header>
    <p class="muted">
      {{
        l(
          '按染色体和起点查看单样本 VCF。只读取你选择的已授权档案，可同时核对本地 ClinVar。',
          'Look up the exact start of a record in an authorized single-sample VCF. Optionally check a local ClinVar snapshot.',
        )
      }}
    </p>
    <form @submit.prevent="inspect()" autocomplete="off" class="stack">
      <div class="inputs">
        <label class="field"
          >{{ l('个人档案', 'Profile') }}
          <select
            id="locus-profile"
            class="select"
            v-model="profile"
            @change="open"
            :disabled="!profiles.length"
          >
            <option value="">{{ l('选择已授权档案', 'Select an authorized profile') }}</option>
            <option v-for="p in profiles" :key="p.id" :value="p.id">{{ p.alias }}</option>
          </select>
        </label>
        <label class="field"
          >{{ l('染色体', 'Chromosome') }}
          <select id="locus-chr" class="select" v-model="chr" :disabled="!seqs.length">
            <option v-if="!seqs.length" value="">—</option>
            <option v-for="s in seqs" :key="s.chr" :value="s.chr">{{ s.chr }}</option>
          </select>
        </label>
        <label class="field"
          >{{ l('起始位置（从 1 开始）', 'Start (1-based)') }}
          <input
            id="locus-pos"
            v-model="base"
            type="text"
            class="input"
            inputmode="numeric"
            :disabled="!sequence"
            :placeholder="sequence ? '1 – ' + sequence.length.toLocaleString(locale) : '—'"
            maxlength="16"
            :aria-invalid="!!base && !pos"
          />
        </label>
        <label class="field"
          >{{ l('ClinVar 版本（可选）', 'ClinVar release (optional)') }}
          <select id="locus-clinvar" class="select" v-model="release" :disabled="!compatible.length">
            <option value="">{{ l('仅查看 VCF', 'VCF only') }}</option>
            <option v-for="db in compatible" :key="db.sha256" :value="db.sha256">
              {{ db.date }} · {{ db.sha256.slice(0, 8) }}
            </option>
          </select>
        </label>
        <button type="submit" id="locus-run" class="btn primary" :disabled="!pos || !profile || busy">
          <Search :size="16" />{{ l('查位点', 'Look up') }}
        </button>
      </div>
      <div class="row wrap small helper" v-if="sequence">
        <span class="tag gray"
          ><ShieldCheck :size="14" />{{ build ?? l('本地参考', 'Local reference') }} · {{ sequence.chr }} ·
          {{ sequence.length.toLocaleString(locale) }} bp</span
        >
        <span class="muted" v-if="!build">{{
          l('无法确认主序列版本，仅展示 VCF。', 'Primary sequence build unverified. VCF only.')
        }}</span>
        <span class="muted" v-else-if="libraryFailed">{{
          l('数据库列表暂不可用，仍可查 VCF。', 'Release list unavailable. VCF lookup is still available.')
        }}</span>
        <span class="muted" v-else-if="!compatible.length">{{
          l('没有同参考版本的本地 ClinVar。', 'No matching local ClinVar release.')
        }}</span>
        <label v-if="saved.length" class="favorites"
          ><Star :size="14" />{{ l('收藏定位', 'Favorites') }}
          <select class="select" id="locus-saved" @change="jump">
            <option value="">{{ l('填入坐标', 'Fill coordinates') }}</option>
            <option v-for="(t, i) in saved" :key="i" :value="i">{{ t.chr }} · {{ t.pos }}</option>
          </select>
        </label>
      </div>
      <p v-if="base && !pos" role="alert" class="small invalid">
        {{
          l(
            '请输入序列范围内的正整数，不含逗号。',
            'Enter a positive whole number within this sequence, without commas.',
          )
        }}
      </p>
    </form>
    <div v-if="busy" role="status" class="muted">{{ l('正在读取本地数据…', 'Reading local data…') }}</div>
    <div v-else-if="error" role="alert" class="notice">{{ error }}</div>
    <div v-else-if="!profiles.length" class="notice">
      {{
        l(
          '暂无可用档案。请先登记单样本 VCF 并确认授权。',
          'No authorized profiles. Register a single-sample VCF and confirm consent first.',
        )
      }}
    </div>
    <router-link v-if="!busy && !profile" class="manage" to="/profiles"
      >{{ l('建立或管理个人档案', 'Create or manage profiles') }} <ArrowRight :size="15"
    /></router-link>
    <div v-if="result && sequence" id="locus-result" class="stack">
      <div class="summary" role="status">
        <div class="big">
          <small>{{ l('当前位置', 'Locus') }}</small
          ><strong>{{ chr }} · {{ pos }}</strong>
        </div>
        <div>
          <small>{{ l('起点记录', 'Records') }}</small
          ><strong>{{ result.records }}</strong>
        </div>
        <div>
          <small>{{ l('携带的 ALT 条目', 'Called ALT entries') }}</small
          ><strong>{{ result.total }}</strong>
        </div>
        <div>
          <small>{{ l('仅参考 GT', 'REF-only GT') }}</small
          ><strong>{{ result.reference_only }}</strong>
        </div>
        <div>
          <small>{{ l('缺失 GT', 'Missing GT') }}</small
          ><strong>{{ result.missing }}</strong>
        </div>
        <div>
          <small>{{ l('不支持', 'Unsupported') }}</small
          ><strong>{{ result.unsupported }}</strong>
        </div>
      </div>
      <div class="notice" v-if="!result.records">
        {{
          l(
            '此起点没有 VCF 记录。文件可能只列出部分变异，不能据此判断为参考型、没有变异或健康正常。',
            'No VCF record starts here. A missing record cannot establish a reference call, absence of variants or health status.',
          )
        }}
      </div>
      <div class="notice" v-else-if="result.reference_only || result.missing || result.unsupported">
        <p v-if="result.reference_only">
          {{
            l(
              '仅参考 GT 是文件中的记录，可能未通过过滤或质量未知，不能据此排除变异。',
              'REF-only calls may be filtered or of unknown quality. These records cannot rule out variation.',
            )
          }}
        </p>
        <p v-if="result.missing">
          {{
            l(
              '部分或全部 GT 缺失，无法确认这些记录的基因型。',
              'Incomplete or missing GT. The genotype for these records is unknown.',
            )
          }}
        </p>
        <p v-if="result.unsupported">
          {{
            l(
              '有记录的等位基因、倍性或格式不受支持，未纳入 ALT 列表。',
              'Unsupported alleles, ploidy or record formats are excluded from the ALT list.',
            )
          }}
        </p>
      </div>
      <article v-for="({ row: r, link, parts }, i) in cards" class="locus-allele" :key="i">
        <div class="row wrap">
          <span class="tag">{{ r.kind }}</span
          ><span class="mono">ALT #{{ r.index }}</span>
          <span :class="['status', { warn: r.filter !== 'PASS' }]">{{
            r.filter === '.' ? l('未标注过滤结果', 'No filter status') : r.filter
          }}</span>
          <span v-if="r.filter !== 'PASS'" class="small caution">{{
            l('未确认通过过滤，请复核。', 'Filter pass unconfirmed. Review required.')
          }}</span>
        </div>
        <div class="change">
          <div>
            <small>REF</small><b>{{ r.reference }}</b>
          </div>
          <ArrowRight :size="18" aria-hidden="true" />
          <div>
            <small>ALT</small><b>{{ r.alt }}</b>
          </div>
        </div>
        <div class="metrics">
          <div>
            <small>{{ l('基因型', 'Genotype') }} · GT</small><b>{{ r.gt }}</b
            ><span>{{ zyg[r.zygosity] }}</span>
          </div>
          <div>
            <small>{{ l('读段深度', 'Depth') }} · DP</small><b>{{ r.dp ?? unknown }}</b>
          </div>
          <div>
            <small>{{ l('基因型质量', 'Genotype quality') }} · GQ</small><b>{{ r.gq ?? unknown }}</b>
          </div>
          <div>
            <small>{{ l('位点质量', 'Site quality') }} · QUAL</small><b>{{ r.qual ?? unknown }}</b>
          </div>
        </div>
        <div class="reads">
          <div class="row wrap">
            <strong>{{ l('读段支持', 'Read support') }} · AD</strong>
            <span class="ref">REF {{ r.ref_depth ?? unknown }}</span>
            <span class="alt">ALT #{{ r.index }} {{ r.alt_depth ?? unknown }}</span>
          </div>
          <div v-if="parts" class="bar" aria-hidden="true">
            <i :style="{ width: parts.reference + '%' }" /><i :style="{ width: parts.alternate + '%' }" />
          </div>
          <small>{{
            l(
              '只比较 REF 和本条 ALT 的读段数，不含其他 ALT。缺失或无法解析的样本字段保留未知，不从总深度推算。',
              'Only REF and this ALT are compared. Missing or unreadable sample fields stay unknown. No counts are inferred from total depth.',
            )
          }}</small>
        </div>
        <div class="sources">
          <div class="row wrap">
            <strong><BookOpen :size="16" /> ClinVar</strong>
            <span v-if="r.count === null" class="small muted">{{ l('未查询', 'Not queried') }}</span>
            <template v-else>
              <span class="small muted">{{ selectedDb?.date }} · {{ selectedDb?.sha256.slice(0, 12) }}</span>
              <span v-if="r.conflict" class="status warn">{{ l('有冲突', 'Conflicting evidence') }}</span>
              <span class="small">{{
                r.count
                  ? l('精确匹配', 'Exact matches') + ' · ' + r.count
                  : l('此版本无精确匹配', 'No exact match in this release')
              }}</span>
            </template>
            <button v-if="link" type="button" class="btn sm locus-compare" @click="emit('compare', link)">
              <GitCompare :size="15" />{{ l('比较数据库版本', 'Compare releases') }}
            </button>
          </div>
          <div class="record" v-for="(ev, j) in r.evidence" :key="j">
            <strong>Variation ID {{ ev.variation_id }}</strong>
            <span>{{ l('分类', 'Classification') }} · {{ ev.classification ?? unknown }}</span>
            <span>{{ l('审核状态', 'Review status') }} · {{ ev.review ?? unknown }}</span>
            <span v-if="ev.condition">{{ l('收录条目', 'Condition') }} · {{ ev.condition }}</span>
            <span v-if="ev.conflicts" class="caution">{{ l('冲突', 'Conflicts') }} · {{ ev.conflicts }}</span>
          </div>
          <small v-if="r.count && r.count > r.evidence.length">{{
            l('仅展示前 3 条。', 'First three shown.')
          }}</small>
        </div>
      </article>
      <div class="row wrap" v-if="result.total > pageSize">
        <button class="btn sm" :disabled="!page" @click="inspect(page - 1)">
          {{ l('上一页', 'Previous') }}
        </button>
        {{ page + 1 }} / {{ Math.ceil(result.total / pageSize) }}
        <button class="btn sm" :disabled="(page + 1) * pageSize >= result.total" @click="inspect(page + 1)">
          {{ l('下一页', 'Next') }}
        </button>
      </div>
      <p class="small muted">
        {{
          l(
            '只按记录起点查询，含未通过过滤的条目。变异卡支持单倍体或二倍体，REF 和各 ALT 为 1–100 个 A、C、G、T 碱基，多等位记录按 GT 中的不同 ALT 分列。ClinVar 按同版本坐标与 REF、ALT 原文检索，未做归一化。缺失、冲突或未命中均不代表正常。仅供研究，不用于诊断。',
            'Lookup uses record start and includes filtered calls. Variant cards require haploid or diploid GT, with REF and every ALT 1–100 bases (A, C, G, T). Distinct ALT indices in GT are listed separately. ClinVar uses exact build, position, REF and ALT without normalization. Missing or conflicting evidence is inconclusive. Research only, no diagnosis.',
          )
        }}
      </p>
    </div>
  </section>
</template>
<style scoped>
.locus {
  container-type: inline-size;
  overflow-wrap: anywhere;
  font-variant-numeric: tabular-nums;
}
p {
  margin: 0;
}
h2,
.manage,
.sources strong,
.favorites {
  display: inline-flex;
  align-items: center;
  gap: 7px;
}
h2 {
  font-size: 18px;
}
h2 svg,
.sources svg,
.ref,
.big strong {
  color: var(--primary);
}
.manage {
  align-self: start;
}
#locus-refresh,
.locus-compare,
.favorites {
  margin-left: auto;
}
.inputs {
  display: grid;
  grid-template-columns: 1.4fr 1fr 1.3fr 1.5fr auto;
  align-items: end;
  gap: 10px;
}
.field {
  font-size: 13px;
  color: var(--text-2);
  min-width: 0;
}
.select,
.input {
  min-width: 0;
  width: 100%;
}
.helper .tag {
  white-space: normal;
  height: auto;
  padding: 4px 7px;
}
.favorites {
  max-width: 100%;
}
.favorites .select {
  height: 30px;
  width: auto;
  max-width: 65%;
}
.invalid {
  color: var(--danger);
}
.summary,
.metrics,
.change {
  display: grid;
  gap: 12px;
}
.summary {
  padding: 14px;
  background: linear-gradient(105deg, var(--primary-soft), var(--card-2));
  border-radius: 12px;
  grid-template-columns: 1.6fr repeat(5, 1fr);
}
.summary strong {
  display: block;
  font-size: 17px;
}
small,
.metrics span {
  display: block;
  font-size: 12px;
  color: var(--text-2);
}
.locus-allele {
  border: 1px solid var(--border);
  border-radius: 14px;
  padding: 16px;
  display: grid;
  gap: 14px;
}
.status {
  padding: 2px 7px;
  font-size: 12px;
  border-radius: 6px;
  color: var(--success);
  background: var(--success-soft);
}
.warn,
.caution {
  color: var(--warning);
}
.warn {
  background: var(--warning-soft);
}
.change {
  grid-template-columns: 1fr auto 1fr;
  align-items: center;
  color: var(--text-2);
}
.change > div {
  padding: 9px 14px;
  background: var(--primary-soft);
  border-radius: 10px;
  color: var(--primary);
}
.change > div:last-child {
  background: var(--violet-soft);
  color: var(--violet);
}
.change b {
  font: 600 18px/1.4 var(--mono);
}
.metrics {
  grid-template-columns: repeat(4, 1fr);
}
.metrics b {
  font-size: 17px;
  margin-right: 7px;
}
.metrics span {
  display: inline;
}
.reads,
.sources,
.record {
  display: grid;
  gap: 8px;
}
.reads .row {
  font-size: 13px;
  gap: 12px;
}
.alt {
  color: var(--violet);
}
.bar {
  display: flex;
  height: 8px;
  gap: 2px;
  overflow: hidden;
  border-radius: 8px;
}
.bar i {
  background: var(--primary);
}
.bar i + i {
  background: var(--violet);
}
.sources {
  border-top: 1px solid var(--border);
  padding-top: 12px;
}
.record {
  background: var(--card-2);
  padding: 10px 12px;
  border-radius: 10px;
  font-size: 13px;
  gap: 4px;
}
@container (max-width:820px) {
  .inputs {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }
  #locus-run {
    grid-column: 1/-1;
  }
  .summary {
    grid-template-columns: repeat(3, 1fr);
  }
}
@container (max-width:515px) {
  .inputs {
    grid-template-columns: 1fr;
  }
  .summary,
  .metrics {
    grid-template-columns: repeat(2, 1fr);
  }
  .locus-allele {
    padding: 12px;
  }
  #locus-refresh,
  .favorites {
    margin-left: 0;
  }
  .locus-compare {
    width: 100%;
  }
  .change {
    gap: 6px;
  }
}
</style>
