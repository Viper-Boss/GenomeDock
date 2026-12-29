<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, shallowRef, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { ArrowRight, Database, Download, GitCompareArrows, RefreshCw } from 'lucide-vue-next'
import { api, request } from '../../api/client'
import {
  allele,
  evidenceDiff,
  fields,
  reviewSnapshot,
  snapshots,
  type Build,
  type Snapshot,
  type Evidence,
  type EvidenceLocus,
} from './evidenceChanges'

const props = defineProps<{ locus?: EvidenceLocus }>()
const { locale } = useI18n()
const l = (zh: string, en: string) => (locale.value === 'en' ? en : zh)
const releases = shallowRef<Snapshot[]>([])
const assembly = ref<Build | ''>('')
const compatible = computed(() => (assembly.value ? snapshots(releases.value, assembly.value) : []))
const from = ref(''),
  to = ref('')
const first = computed(() => compatible.value.find((x) => x.sha256 === from.value))
const second = computed(() => compatible.value.find((x) => x.sha256 === to.value))
const chrom = ref(''),
  pos = ref<number | ''>(''),
  reference = ref(''),
  alt = ref('')
const query = computed(() =>
  assembly.value && pos.value !== ''
    ? allele({
        assembly: assembly.value,
        chr: chrom.value,
        pos: pos.value,
        reference: reference.value,
        alt: alt.value,
      })
    : undefined,
)
const refreshing = ref(false),
  busy = ref(false),
  listError = ref(false),
  lookupError = ref(false)
const result = shallowRef<ReturnType<typeof evidenceDiff>>()
const confirming = ref(false)
const exportError = ref(false)
const ready = computed(
  () =>
    query.value && first.value && second.value && from.value !== to.value && !refreshing.value && !busy.value,
)
const status = computed(() => ({
  onlyA: l('仅 A 匹配', 'Only A matched'),
  onlyB: l('仅 B 匹配', 'Only B matched'),
  same: l('所查字段一致', 'Compared fields identical'),
  changed: l('记录有变化', 'Records differ'),
}))
const labels = computed(() => ({
  classification: l('分类', 'Classification'),
  review: l('审查状态', 'Review status'),
  condition: l('相关条目', 'Condition'),
  conflicts: l('冲突详情', 'Conflict details'),
}))
const life = new AbortController()
let pending: AbortController | undefined
function invalidate() {
  pending?.abort()
  pending = undefined
  busy.value = false
  result.value = undefined
  confirming.value = exportError.value = false
  lookupError.value = false
}
function exportReview() {
  if (!confirming.value || !ready.value || !result.value || !query.value || !first.value || !second.value)
    return
  confirming.value = exportError.value = false
  try {
    const data = reviewSnapshot(query.value, first.value, second.value, result.value)
    const link = document.createElement('a')
    link.download = 'GenomeDock-ClinVar.json'
    const url = URL.createObjectURL(new Blob([JSON.stringify(data, null, 2)], { type: 'application/json' }))
    try {
      link.href = url
      link.click()
    } finally {
      setTimeout(() => URL.revokeObjectURL(url), 1000)
    }
  } catch {
    exportError.value = true
  }
}
function clear() {
  invalidate()
  chrom.value = reference.value = alt.value = ''
  pos.value = ''
}
function choose() {
  const [latest, prior] = compatible.value
  from.value = prior?.sha256 ?? ''
  to.value = latest?.sha256 ?? ''
}
watch([from, to, chrom, pos, reference, alt], invalidate, { flush: 'sync' })
watch(
  assembly,
  () => {
    clear()
    choose()
  },
  { flush: 'sync' },
)
watch(
  () => props.locus,
  (loc) => {
    clear()
    if (!loc) return
    assembly.value = loc.assembly
    chrom.value = loc.chr
    pos.value = loc.pos
    reference.value = loc.reference
    alt.value = loc.alt
  },
  { immediate: true, deep: true },
)
onBeforeUnmount(() => {
  life.abort()
  invalidate()
})
async function refresh() {
  if (refreshing.value) return
  invalidate()
  listError.value = false
  refreshing.value = true
  releases.value = []
  try {
    const data = await request<Snapshot[]>('GET', '/api/v1/clinvar', undefined, life.signal)
    if (life.signal.aborted) return
    releases.value = data
    choose()
  } catch {
    if (!life.signal.aborted) listError.value = true
  } finally {
    refreshing.value = false
  }
}
onMounted(refresh)
async function compare() {
  if (!ready.value || !query.value) return
  invalidate()
  busy.value = true
  const job = new AbortController()
  pending = job
  const locus = query.value
  const read = (sha256: string) =>
    api.post<Evidence[]>('/api/v1/clinvar/query', { ...locus, sha256 }, job.signal)
  try {
    const [a, b] = await Promise.all([read(from.value), read(to.value)])
    if (!job.signal.aborted) result.value = evidenceDiff(a, b)
  } catch {
    if (!job.signal.aborted) {
      lookupError.value = true
      job.abort()
    }
  } finally {
    if (job === pending) {
      busy.value = false
      pending = undefined
    }
  }
}
</script>
<template>
  <section class="card ec stack" id="evidence-changes">
    <header class="row wrap">
      <h3><GitCompareArrows :size="19" /> {{ l('ClinVar 证据变化', 'ClinVar evidence changes') }}</h3>
      <button id="ec-refresh" type="button" class="btn sm" :disabled="refreshing" @click="refresh">
        <RefreshCw :size="14" />{{
          refreshing ? l('读取中…', 'Loading…') : l('刷新本地库', 'Refresh snapshots')
        }}
      </button>
    </header>
    <p class="muted small">
      {{
        l(
          '输入一个变异，比较两个本地快照里的记录。仅在确认查询后读取该位点，无需联网。',
          'Compare one variant in two local snapshots. The locus is queried only on confirmation. Works offline.',
        )
      }}
    </p>
    <form class="stack" autocomplete="off" @submit.prevent="compare">
      <div class="builds">
        <label
          >{{ l('参考版本', 'Assembly') }}
          <select id="ec-build" class="select" v-model="assembly">
            <option value="">{{ l('请选择版本', 'Choose a build') }}</option>
            <option v-for="build in ['GRCh37', 'GRCh38'] as const" :key="build" :value="build">
              {{ build }} · {{ snapshots(releases, build).length }}
            </option>
          </select>
        </label>
        <label
          >{{ l('A · 对照快照', 'A · Baseline') }}
          <select id="ec-from" class="select" v-model="from" :disabled="!compatible.length">
            <option value="">{{ l('选择快照', 'Choose a snapshot') }}</option>
            <option v-for="db in compatible" :key="db.sha256" :value="db.sha256">
              {{ db.date }} · {{ db.sha256.slice(0, 10) }}
            </option>
          </select>
        </label>
        <ArrowRight class="arrow" :size="17" aria-hidden="true" />
        <label
          >{{ l('B · 比较快照', 'B · Comparison') }}
          <select id="ec-to" class="select" v-model="to" :disabled="!compatible.length">
            <option value="">{{ l('选择快照', 'Choose a snapshot') }}</option>
            <option v-for="db in compatible" :key="db.sha256" :value="db.sha256">
              {{ db.date }} · {{ db.sha256.slice(0, 10) }}
            </option>
          </select>
        </label>
      </div>
      <div v-if="listError" class="notice err" role="alert">
        {{ l('无法读取本地库，请刷新重试。', 'Unable to read the local snapshots. Refresh and retry.') }}
      </div>
      <div
        class="notice wrap"
        v-else-if="!refreshing && (!releases.length || (assembly && compatible.length < 2))"
      >
        <Database :size="16" />
        {{
          l(
            '需要同一参考版本的两份不同快照。已有单份库时可先查询单版。',
            'Two distinct snapshots for one assembly are required. A single release can be searched separately.',
          )
        }}
        <router-link to="/tools?tab=research"
          >{{ l('管理或查询 ClinVar', 'Manage or query ClinVar') }} →</router-link
        >
      </div>
      <p class="small muted" v-else-if="first && second && from === to">
        {{ l('请选两份不同的快照。', 'Choose two different snapshots.') }}
      </p>
      <p class="small muted" v-else-if="first && second && first.date >= second.date">
        {{
          l(
            'B 的日期不晚于 A，仅按所选顺序比较。同日快照请核对哈希值。',
            'B is not newer than A. Compare in the selected order. Check hashes for same-day snapshots.',
          )
        }}
      </p>
      <div class="coordinates">
        <label
          >{{ l('染色体', 'Chromosome')
          }}<input
            class="input"
            id="ec-chr"
            :disabled="!assembly"
            :spellcheck="false"
            v-model="chrom"
            placeholder="chr1"
        /></label>
        <label
          >{{ l('位置（从 1 起）', 'Position (1-based)')
          }}<input
            class="input"
            id="ec-pos"
            :disabled="!assembly"
            type="number"
            step="1"
            min="1"
            max="4294967295"
            v-model.number="pos"
        /></label>
        <label
          >REF
          <input
            class="input"
            id="ec-ref"
            :disabled="!assembly"
            :spellcheck="false"
            v-model="reference"
            placeholder="A"
        /></label>
        <label
          >ALT
          <input
            class="input"
            id="ec-alt"
            :disabled="!assembly"
            :spellcheck="false"
            v-model="alt"
            placeholder="G"
        /></label>
      </div>
      <div class="row wrap actions">
        <small class="muted">{{
          l(
            '仅按位置和 REF、ALT 精确匹配。两序列须不同，各限 1–10,000 个 A/C/G/T/N，不自动归一化或跨版本转换。',
            'Exact position and REF/ALT only. Use distinct alleles of 1–10,000 A/C/G/T/N bases each. No normalization or liftover.',
          )
        }}</small>
        <button id="ec-clear" type="button" class="btn" @click="clear">
          {{ busy ? l('取消并清空', 'Cancel and clear') : l('清空', 'Clear') }}
        </button>
        <button id="ec-submit" class="btn primary" :disabled="!ready">
          {{ busy ? l('查询中…', 'Searching…') : l('对比证据', 'Compare evidence') }}
        </button>
      </div>
    </form>
    <div v-if="lookupError" role="alert" class="notice err">
      {{
        l(
          '无法完整读取两份快照。请核对输入和本地库。单份快照匹配超过 50 条时不显示部分结果。',
          'Could not read both snapshots in full. Check the inputs and libraries. No partial results are shown if either snapshot has more than 50 matches.',
        )
      }}
    </div>
    <section v-if="result && first && second && query" id="ec-result" class="stack">
      <strong role="status"
        >{{ assembly }} · {{ query.chrom }}:{{ query.pos }} · {{ query.reference }} → {{ query.alternate }} ·
        {{ result.length }} {{ l('个变异编号', 'Variation IDs') }}</strong
      >
      <div class="notice" v-if="!result.length">
        {{ l('两版均无精确匹配，证据未知。', 'No exact match in either snapshot. Evidence unknown.') }}
      </div>
      <article v-for="item in result" :key="item.id" :data-variation="item.id" class="stack">
        <div class="row wrap">
          <b>ClinVar #{{ item.id }}</b>
          <span class="tag" :class="{ gray: item.state === 'same', violet: item.state === 'changed' }">{{
            status[item.state]
          }}</span>
          <small v-if="item.changed.length">{{ item.changed.map((k) => labels[k]).join(' · ') }}</small>
          <small v-else-if="item.state === 'changed'">{{
            l('记录数量或字段组合发生变化', 'Record counts or field combinations differ')
          }}</small>
        </div>
        <div class="sides">
          <div class="side" v-for="(records, i) in [item.before, item.after]" :key="i">
            <h4 class="row wrap">
              {{ i === 0 ? 'A' : 'B' }} · {{ i === 0 ? first.date : second.date }}
              <span v-if="records.length === 1 && records[0].conflict" class="flag">
                {{ l('存在冲突', 'Conflicting evidence') }}
              </span>
            </h4>
            <p v-if="first.date === second.date" class="small muted">
              SHA-256 · {{ (i === 0 ? first : second).sha256.slice(0, 10) }}…
            </p>
            <p v-if="!records.length" class="muted small">
              {{ l('本版未匹配此编号，证据未知。', 'No match for this ID. Evidence unknown.') }}
            </p>
            <dl v-for="(record, j) in records" :key="j">
              <dt v-if="records.length > 1 && record.conflict" class="flag">{{ l('存在冲突', 'Conflicting evidence') }}</dt>
              <dd v-if="records.length > 1 && record.conflict" hidden />
              <template v-for="field in fields" :key="field">
                <template v-if="field !== 'conflicts' || record.conflict || record.conflicts">
                  <dt :class="{ changed: item.changed.includes(field) }">{{ labels[field] }}</dt>
                  <dd>{{ record[field] || l('未知', 'Unknown') }}</dd>
                </template>
              </template>
            </dl>
          </div>
        </div>
      </article>
      <details>
        <summary>{{ l('查看快照来源与校验值', 'Snapshot provenance and checksums') }}</summary>
        <p class="small muted" v-for="(db, i) in [first, second]" :key="db.sha256">
          {{ i === 0 ? 'A' : 'B' }} · ClinVar · {{ db.assembly }} · {{ db.date }} · SHA-256 {{ db.sha256 }}
        </p>
      </details>
      <div class="row wrap">
        <button
          id="ec-export"
          type="button"
          class="btn sm"
          :disabled="!ready || confirming"
          @click="confirming = true"
        >
          <Download :size="15" />{{ l('导出对比快照 · JSON', 'Export comparison · JSON') }}
        </button>
        <small v-if="exportError && !confirming" role="alert">{{
          l(
            '无法发起下载，请检查本地下载权限。',
            'Could not start the download. Check local download permissions.',
          )
        }}</small>
      </div>
      <div v-if="confirming" class="export-warning" @keydown.esc="confirming = false">
        <p id="ec-warning" role="alert">
          {{
            l(
              '文件含敏感信息，包括位点、等位序列及证据记录。将以明文保存到本机，请避免共享或云同步目录。',
              'The file contains sensitive data including the locus, alleles and evidence. It will be saved locally as plain text. Avoid shared or cloud-synced folders.',
            )
          }}
        </p>
        <div class="row wrap">
          <button id="ec-cancel" type="button" class="btn sm" @click="confirming = false">
            {{ l('取消', 'Cancel') }}
          </button>
          <button
            id="ec-confirm"
            type="button"
            class="btn sm primary"
            aria-describedby="ec-warning"
            @click="exportReview"
          >
            {{ l('确认保存到本机', 'Confirm local download') }}
          </button>
        </div>
      </div>
      <small class="muted">{{
        l(
          '按 Variation ID 比较收录字段的原文，同一编号可有多条记录。仅一侧匹配也可能源于编号或表示方式变化。缺失不代表正常，冲突不能直接下结论。仅供研究，无法判断个人携带或诊断。',
          'Grouped by Variation ID using original field text. One-sided matches can reflect changes in identifiers or representation. Missing or conflicting evidence is inconclusive. Research only. No carrier status or diagnosis can be inferred.',
        )
      }}</small>
    </section>
  </section>
</template>
<style scoped>
.ec {
  container-type: inline-size;
  min-width: 0;
  gap: 16px;
  overflow-wrap: anywhere;
}
header {
  justify-content: space-between;
}
h3 {
  display: flex;
  align-items: center;
  gap: 8px;
  font-size: 17px;
}
h3 svg,
a,
summary {
  color: var(--primary);
}
summary {
  cursor: pointer;
  font-size: 13px;
}
p,
h4 {
  margin: 0;
}
.builds,
.coordinates,
.sides {
  display: grid;
  gap: 12px;
  align-items: end;
}
.builds {
  grid-template-columns: minmax(130px, 0.65fr) minmax(0, 1fr) auto minmax(0, 1fr);
}
.coordinates {
  grid-template-columns: repeat(4, minmax(0, 1fr));
}
label {
  display: grid;
  gap: 6px;
  font-size: 13px;
  color: var(--text-2);
  font-weight: 600;
  min-width: 0;
}
.input,
.select {
  width: 100%;
  color: var(--text);
  font-size: 14px;
  font-weight: 400;
}
.arrow {
  margin-bottom: 10px;
  color: var(--text-3);
}
.actions small {
  flex: 1 1 290px;
}
small {
  line-height: 1.65;
}
#ec-result {
  border-top: 1px solid var(--border);
  padding-top: 18px;
}
article {
  padding-block: 8px;
}
.sides {
  align-items: stretch;
  grid-template-columns: repeat(2, minmax(0, 1fr));
}
.side {
  border-radius: 12px;
  padding: 16px;
  background: var(--card-2);
  border: 1px solid var(--border);
}
h4 {
  font-size: 14px;
  min-height: 26px;
  color: var(--primary);
  margin-bottom: 10px;
}
.side:last-child h4 {
  color: var(--violet);
}
dl {
  display: grid;
  grid-template-columns: auto minmax(0, 1fr);
  gap: 9px 14px;
  font-size: 13px;
  margin: 0;
}
dl + dl {
  margin-top: 12px;
  padding-top: 12px;
  border-top: 1px dashed var(--border-strong);
}
dt {
  color: var(--text-2);
}
dd {
  margin: 0;
}
.changed {
  color: var(--violet);
  font-weight: 650;
}
.flag {
  grid-column: 1/-1;
  background: var(--warning-soft);
  color: var(--warning);
  padding: 3px 8px;
  font-size: 12px;
  line-height: 18px;
  border-radius: 6px;
  font-weight: 600;
}
.export-warning {
  display: grid;
  gap: 10px;
  border-radius: 10px;
  background: var(--warning-soft);
  font-size: 14px;
  padding: 14px;
}
details p {
  margin-top: 8px;
  font-family: var(--mono);
}
@container (max-width:680px) {
  .builds,
  .coordinates {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }
  .arrow {
    display: none;
  }
  .builds label:first-child {
    grid-column: 1/-1;
  }
  .sides {
    grid-template-columns: minmax(0, 1fr);
  }
}
@container (max-width:425px) {
  .builds {
    grid-template-columns: minmax(0, 1fr);
  }
  .side {
    padding: 12px;
  }
  dl {
    grid-template-columns: minmax(0, 1fr);
    gap: 4px;
  }
  dd + dt {
    margin-top: 5px;
  }
}
</style>
