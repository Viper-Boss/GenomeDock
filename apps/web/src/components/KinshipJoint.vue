<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { computed, onBeforeUnmount, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { api } from '../api/client'
import KinshipMap from './KinshipMap.vue'
import type { FixedPair } from './KinshipModel'
import { phasedTable, jointTemplate, parseJoint, type JointStudy, type JointInput } from './KinshipJoint'

type MapStatus = { ready: boolean; supported: boolean; sha256: string }
const props = defineProps<{ pair: FixedPair; disabled: boolean }>()
const emit = defineEmits<{ change: [study?: JointStudy] }>()
const { locale } = useI18n()
const l = (a: string, b: string) => (locale.value === 'en' ? b : a)
const info = ref<MapStatus>(),
  input = ref<JointInput>()
interface PhaseStatus {
  pairs: number
  available: boolean
  missing_pairs: number
  zero_pairs: number
  inconsistent_pairs: number
  source: string
  release: string
}
const phase = ref<PhaseStatus>()
const table = ref<JointInput>()
const sparseOnly = ref(false)
const displayed = computed(() => table.value?.pairs.filter((row) => !sparseOnly.value || row.counts.includes(0)))
const reading = ref(false),
  builtin = ref(false)
const phaseAbort = new AbortController()
async function loadPhased() {
  if (reading.value || props.disabled) return
  const id = ++ticket
  reading.value = true
  failed.value = false
  input.value = undefined
  builtin.value = false
  phase.value = undefined
  table.value = undefined
  sparseOnly.value = false
  const url = '/api/v1/frequencies'
  const panel_sha256 = props.pair.full.sha256
  try {
    const s = await api.post<PhaseStatus>(url, { action: 'phased_status', panel_sha256 }, phaseAbort.signal)
    if (id !== ticket) return
    const counts = [s.zero_pairs, s.inconsistent_pairs, s.missing_pairs]
    const issues = counts.reduce((a, b) => a + b, 0)
    if (
      s.pairs !== 88 ||
      !counts.every((n) => Number.isSafeInteger(n) && n >= 0) ||
      issues > 88 ||
      s.available !== (issues === 0)
    )
      throw Error()
    phase.value = s
    if (!s.available) {
      if (!s.missing_pairs && !s.inconsistent_pairs) {
        const rows = await api.post<JointInput>(url, { action: 'phased_table', panel_sha256 }, phaseAbort.signal)
        if (id !== ticket) return
        const verified = phasedTable(JSON.stringify(rows), props.pair)
        if (
          verified.release !== s.release ||
          verified.source !== s.source ||
          verified.pairs.filter((p) => p.counts.includes(0)).length !== s.zero_pairs
        )
          throw Error()
        table.value = verified
        builtin.value = true
        input.value = verified
      }
      return
    }
    const data = await api.post<JointInput>(url, { action: 'phased', panel_sha256 }, phaseAbort.signal)
    if (id !== ticket) return
    if (data.release !== s.release || data.source !== s.source) throw Error()
    const parsed = parseJoint(JSON.stringify(data), props.pair)
    table.value = parsed.input
    builtin.value = true
    input.value = parsed.input
  } catch {
    if (id === ticket) failed.value = true
  } finally {
    if (id === ticket) reading.value = false
  }
}
const failed = ref(false)
let ticket = 0

watch(
  [info, input],
  () => {
    const m = info.value
    emit(
      'change',
      m?.ready && m.supported && input.value
        ? {
            input: input.value,
            archive: m.sha256,
            builtin: builtin.value,
            requiresRegularization: builtin.value && !!phase.value?.zero_pairs,
          }
        : undefined,
    )
  },
  { flush: 'sync' },
)
onBeforeUnmount(() => {
  ticket++

  phaseAbort.abort()
})
async function pick(e: Event) {
  const id = ++ticket
  builtin.value = false
  phase.value = undefined
  reading.value = false
  table.value = undefined
  const el = e.target as HTMLInputElement
  const file = el.files?.[0]
  el.value = ''
  failed.value = false
  input.value = undefined
  if (!file) return
  try {
    if (file.size > 65536 || !file.name.toLowerCase().endsWith('.json')) throw new Error()
    const parsed = parseJoint(await file.text(), props.pair)
    if (id === ticket) input.value = parsed.input
  } catch {
    if (id === ticket) failed.value = true
  }
}
function download() {
  const link = document.createElement('a')
  link.download = 'GenomeDock-GD110-adjacent-template.json'
  link.href = URL.createObjectURL(
    new Blob([JSON.stringify(jointTemplate(props.pair), null, 2)], { type: 'application/json' }),
  )
  try {
    link.click()
  } finally {
    setTimeout(() => URL.revokeObjectURL(link.href), 1000)
  }
}
</script>
<template>
  <div class="stack small joint">
    <strong>{{
      l(
        '研究预览。用相邻位点近似整条染色体，不保留远距离关联的全部信息。',
        'Research preview. Adjacent sites approximate each chromosome and may miss long-range associations.',
      )
    }}</strong>
    <KinshipMap :assembly="pair.full.assembly" :disabled="disabled" @change="info = $event" />
    <b>{{ l('汇总单倍型计数 · 同人群 88 对', 'Aggregate haplotype counts · 88 pairs, same cohort') }}</b>
    <div class="row wrap">
      <button class="btn sm primary" id="kin-phased" :disabled="disabled || reading" @click="loadPhased">
        {{ reading ? l('核对中…', 'Checking…') : l('查询内置分相频率', 'Check phased counts') }} ·
        {{ pair.full.population }}
      </button>
      <span>1000 Genomes · Phase 3 · {{ l('本地读取', 'Local only') }}</span>
    </div>
    <div v-if="phase && !phase.available" id="kin-phase-issues" class="notice warn">
      {{
        l(
          '严格模式不计算全面板指数。零计数 / 缺失 / 不匹配的位点对',
          'Strict mode withholds the full index. Pairs with zero / missing / inconsistent counts',
        )
      }}
      · {{ phase.zero_pairs }} / {{ phase.missing_pairs }} / {{ phase.inconsistent_pairs }}。
      {{ l('不要补值或为取得结果而改选其他人群。', 'Do not impute or switch populations to obtain a result.') }}
    </div>
    <div v-if="table" id="kin-phase-table" class="stack">
      <div :id="builtin && !phase?.zero_pairs ? 'kin-phase-ready' : undefined" role="status">
        {{ l('内置数据已核对', 'Verified built-in counts') }} · 88 / 88 · {{ pair.full.markers[0].an }}
        {{ l('条单倍型', 'haplotypes') }} · {{ table.release }}
      </div>
      <div v-if="phase?.zero_pairs" class="stack">
        <strong>{{ l('可选研究模型 · 零计数敏感性分析', 'Optional study · Sensitivity to zero counts') }}</strong>
        <span>{{
          l(
            '未观测到某种组合，不代表它不可能出现。仅在地图就绪并另行授权后，对内置表中含零的位点对做收缩，保留两侧的边际频率。原始表不变，手动导入仍要求全为正数。',
            'An unobserved combination can still exist. With a verified map and separate consent, only built-in pairs with zero counts are shrunk, preserving both marginals. Raw counts stay intact. Imports require positive counts.',
          )
        }}</span>
        <span>{{
          l(
            '主结果用 k = 1。同一批数据再用 k = 0.5 和 2 计算，查看结果对收缩强度的依赖。若不接受，取消全面板模型即可保留 GD22 基础分析。',
            'The main estimate uses k = 1. Repeating the calculation at k = 0.5 and 2 tests sensitivity to this choice. To decline and retain the GD22 baseline, turn off the joint model.',
          )
        }}</span>
        <details>
          <summary>{{ l('如何处理零计数', 'How zero counts are handled') }}</summary>
          <code>(cᵢⱼ + k × pᵢ × pⱼ) / (AN + k)</code>
          <div>
            {{
              l(
                'c 为原始计数，AN 为该队列单倍型总数，p 为各位点在该队列的边际频率。仅含零的位点对按此公式调整四种组合。',
                'c is an observed count, AN the cohort haplotype count and p each site’s marginal frequency in this cohort. The formula applies to all four combinations of each sparse pair.',
              )
            }}
          </div>
        </details>
        <span>{{
          l(
            '数据完整的位点对可在两位点连锁研究中单独使用。',
            'Use eligible pairs separately in the two-locus study.',
          )
        }}</span>
      </div>
      <details>
        <summary>{{ l('查看各对的计数（00 / 01 / 10 / 11）', 'Inspect counts (00 / 01 / 10 / 11)') }}</summary>
        <label v-if="phase?.zero_pairs"
          ><input type="checkbox" style="display: inline" id="kin-zero" v-model="sparseOnly" />
          {{ l('只看含零的位点对', 'Only pairs with zero counts') }}</label
        >
        <div>
          {{
            l('每项为计数及其占比，0 为参考，1 为替代。', 'Counts and frequencies. 0 is reference, 1 alternate.')
          }}
        </div>
        <div class="phase-table" tabindex="0">
          <div v-for="row in displayed" :key="row.rsids.join('-')">
            <span>{{ row.rsids.join(' · ') }}</span
            ><b>{{
              row.counts.map((c) => c + ' (' + ((100 * c) / pair.full.markers[0].an).toFixed(1) + '%)').join(' / ')
            }}</b>
          </div>
        </div>
      </details>
    </div>
    <details>
      <summary>{{ l('改用获授权的本地汇总表', 'Use an authorized local aggregate instead') }}</summary>
      <button class="btn sm" id="kin-joint-template" :disabled="disabled" @click="download">
        {{ l('下载空白 JSON 模板', 'Download blank JSON template') }}
      </button>
      <details>
        <summary>{{ l('如何填写', 'How to fill it in') }}</summary>
        {{
          l(
            '保留模板中的位点顺序。填写 source、release 和每对的 counts（00、01、10、11 四个正整数，0 指 REF，1 指 ALT）。每对总数为 AN，两项 ALT 计数须分别等于 AC。请勿猜测或使用个人数据。',
            'Preserve the marker order. Fill source, release and counts for every pair with positive counts of 00, 01, 10, 11 (0 = REF, 1 = ALT). Totals must equal AN and each ALT count must match AC. Never guess or use individual records.',
          )
        }}
      </details>
      <label
        >{{ l('本地汇总 JSON，最多 64 KiB', 'Local aggregate JSON, 64 KiB maximum')
        }}<input type="file" accept=".json" id="kin-joint-file" :disabled="disabled" @change="pick"
      /></label>
    </details>
    <div v-if="failed" class="notice warn" role="alert">
      {{
        l(
          '请核对人群、来源、版本、88 对位点的顺序及计数。',
          'Check the cohort, source, version, order and counts for all 88 pairs.',
        )
      }}
    </div>
    <div v-if="input">
      {{ input.source }} · {{ input.release }} ·
      {{ l('仅授权后提交至本机或 NAS，不保存。', 'Sent to your device or NAS only with permission. Not stored.') }}
    </div>
  </div>
</template>
<style scoped>
.phase-table {
  max-height: 15rem;
  overflow: auto;
  font-variant-numeric: tabular-nums;
}
.phase-table > div {
  display: flex;
  justify-content: space-between;
  flex-wrap: wrap;
  gap: 6px;
  padding: 5px;
  border-bottom: 1px solid var(--border);
}

.joint {
  background: var(--card-2);
  padding: 14px;
  border-radius: var(--radius-sm);
}
input {
  max-width: 100%;
  display: block;
  margin-top: 4px;
}
summary {
  cursor: pointer;
  color: var(--primary);
}
</style>
