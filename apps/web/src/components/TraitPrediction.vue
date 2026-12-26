<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import TraitChina from './TraitChina.vue'
import { calibrationBins, eyeBand, percent } from './TraitCalibration'
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'
const props = defineProps<{ topic: string; prediction: Prediction }>()
const { locale } = useI18n()
const l = (zh: string, en: string) => (locale.value === 'en' ? en : zh)
const missing = computed(() =>
  l('所需位点缺失或质量不足，无法估计。请查看下方分型。', 'Missing or rejected calls. Review the markers below.'),
)
const abo = computed(() => ({
  insufficient: missing.value,
  unsupported: missing.value,
  phase: l(
    '三个标记均为杂合。不能确定 B 相关标记和缺失是否在同一条染色体上。',
    'All three markers are heterozygous. The phase of B markers relative to the deletion is unknown.',
  ),
  conflict: l('标记组合与常见模式不一致。', 'Marker combination outside the common patterns.'),
}))
const colors = computed(() => [l('蓝色', 'Blue'), l('中间色', 'Intermediate'), l('棕色', 'Brown')])
const eye = computed(() => {
  const s = props.prediction.scores
  if (!s) return ''
  const winner = s.findIndex((x) => x >= 0.7)
  return winner < 0 ? l('没有明显倾向', 'Inconclusive') : colors.value[winner]
})
const band = computed(() => eyeBand(props.prediction.scores))
const shade = computed(() => props.prediction.pigment)
</script>
<script lang="ts">
export interface Prediction {
  model?: string
  min?: number
  max?: number
  score?: number | null
  summary_zh?: string
  summary_en?: string
  candidate?: 'A' | 'B' | 'AB' | 'O' | null
  reason?: 'insufficient' | 'phase' | 'conflict' | 'unsupported' | null
  scores?: number[] | null
  pigment?: number | null
  red?: { cases: number; total: number; reason?: never } | { reason: 'phase' | 'unsupported' } | null
}
export function validPrediction(topic: string, p?: Prediction, poly?: { rs: string; status: string }[]): boolean {
  if (!p || typeof p !== 'object') return false
  if (poly) {
    const h = topic === 'height'
    const ids = h ? ['rs724016', 'rs1042725', 'rs4896582', 'rs10946808'] : ['rs16891982', 'rs1426654', 'rs2424984']
    if (
      (!h && topic !== 'skin') ||
      poly.length !== ids.length ||
      !ids.every((id) => poly.some((r) => r.rs === id)) ||
      p.model !== (h ? 'height4-lettre-2008-v1' : 'skin3-valenzuela-2011-v1') ||
      p.min !== (h ? -2.44 : 49) ||
      p.max !== (h ? 0.73 : 67.1)
    )
      return false
    if (p.reason === null) {
      if (
        typeof p.score !== 'number' ||
        !Number.isFinite(p.score) ||
        p.score < p.min ||
        p.score > p.max ||
        poly.some((r) => r.status !== 'called')
      )
        return false
    } else if (p.score !== null || !['insufficient', 'conflict'].includes(p.reason ?? '')) return false
  } else if (p.model !== undefined || p.score !== undefined) return false
  if (['texture', 'earwax', 'lactose', 'height', 'skin', 'alcohol'].includes(topic))
    return (
      (p.reason === null || p.reason === 'insufficient' || p.reason === 'conflict' || p.reason === 'unsupported') &&
      [p.summary_zh, p.summary_en].every((v) => typeof v === 'string' && v.length > 0 && v.length <= 400)
    )
  if (topic === 'blood')
    return p.candidate === null
      ? ['phase', 'insufficient', 'conflict'].includes(p.reason ?? '')
      : ['A', 'B', 'AB', 'O'].includes(p.candidate ?? '') && p.reason === null
  if (topic === 'eyes')
    return (
      p.scores === null ||
      (Array.isArray(p.scores) &&
        p.scores.length === 3 &&
        p.scores.every((x) => Number.isFinite(x) && x >= 0 && x <= 1) &&
        Math.abs(p.scores.reduce((a, b) => a + b, 0) - 1) < 1e-8)
    )
  const r = p.red
  return (
    topic === 'hair' &&
    (p.pigment === null || (typeof p.pigment === 'number' && p.pigment >= 4486.59 && p.pigment <= 18534.41)) &&
    (r === null ||
      (!!r &&
        (r.reason === 'phase' ||
          r.reason === 'unsupported' ||
          ('cases' in r &&
            Number.isInteger(r.cases) &&
            Number.isInteger(r.total) &&
            r.cases >= 0 &&
            r.cases <= r.total &&
            r.total > 0))))
  )
}
</script>
<template>
  <section id="trait-estimate" class="estimate stack" aria-live="polite">
    <header class="row wrap">
      <b>{{
        ['texture', 'lactose', 'earwax', 'height', 'skin', 'alcohol'].includes(topic)
          ? l('个人位点解读', 'Marker interpretation')
          : l('个人预测', 'Personal estimate')
      }}</b>
      <span class="tag gray">{{ l('实验模型', 'Experimental') }}</span>
    </header>
    <div v-if="prediction.summary_zh && prediction.summary_en">
      <div v-if="prediction.model" id="poly-score">
        <strong>{{
          prediction.score == null
            ? l('无法评分', 'Score unavailable')
            : prediction.score + (topic === 'height' ? ' cm' : ' CIE L*')
        }}</strong>
        <small v-if="prediction.score != null">
          · {{ l('公式范围', 'Formula range') }} {{ prediction.min }} … {{ prediction.max }}</small
        >
        <div>
          <small
            >{{ prediction.model }} ·
            {{ topic === 'height' ? 'Lettre 2008 · Table 1' : 'Valenzuela 2011 · Table 3' }}</small
          >
        </div>
      </div>
      {{ l(prediction.summary_zh, prediction.summary_en) }}
    </div>
    <template v-else-if="topic === 'blood'">
      <strong>{{
        prediction.candidate
          ? l('常见 ABO 候选 · ' + prediction.candidate, 'Common ABO candidate · ' + prediction.candidate)
          : l('无法判定', 'Inconclusive')
      }}</strong>
      <div v-if="prediction.reason">{{ abo[prediction.reason] }}</div>
      <div>
        {{
          l(
            '按三处标记的常见组合估计，可能遗漏罕见或弱表达亚型及其他基因影响。未检测 RhD。请勿用于医疗、输血或配血。',
            'Three common markers may miss rare or weak subgroups and effects of other genes. RhD was not tested. Never use for medical care, transfusion or matching.',
          )
        }}
      </div>
      <small>ABO · 3 SNP/indel · PMC12432810 · PMC3732019</small>
    </template>
    <template v-else-if="topic === 'eyes'">
      <strong>{{ prediction.scores ? eye : l('无法估计', 'Unavailable') }}</strong>
      <div v-if="!prediction.scores">{{ missing }}</div>
      <template v-else>
        <div v-for="(x, i) in prediction.scores" :key="i" class="band">
          <span>{{ colors[i] }}</span
          ><span class="track"><span :style="{ width: x * 100 + '%' }" /></span><b>{{ (100 * x).toFixed(1) }}%</b>
        </div>
        <div>
          {{
            l(
              '各条为模型相对得分。最高分低于 70% 时不选颜色。中间色包含多种色调，区分能力较弱。',
              'Bars show model scores. No category is selected below 70%. Intermediate shades are especially hard to distinguish.',
            )
          }}
        </div>
        <div v-if="band" class="cohort stack" id="eye-calibration">
          <b>{{ l('EUREYE 欧洲队列 · 最高分分段校准', 'EUREYE Europe · top-score calibration') }}</b>
          <div>
            {{ l('所在分段', 'Score band') }} {{ band.range }} · {{ l('与实测一致', 'Observed agreement') }}
            {{ band.hits }} / {{ band.n }} ({{ percent(band.rate) }})
          </div>
          <small
            >{{ l('分段比例的 95% Wilson 区间', '95% Wilson interval for this group') }} {{ percent(band.low) }} –
            {{ percent(band.high) }}</small
          >
          <details>
            <summary>{{ l('查看全部分段和样本范围', 'Show all bands and coverage') }}</summary>
            <p>
              {{
                l(
                  '7 个欧洲地区共 3,840 人，2,975 人达到 70% 阈值。合并了相邻命中率倒置的分段。蓝色和棕色合计，不用于中间色。',
                  'Across seven European sites, 2,975 of 3,840 reached 70%. Adjacent bands with reversed rates were pooled. Blue and brown combined. No intermediate estimates.',
                )
              }}
            </p>
            <div class="band" v-for="b in calibrationBins" :key="b.lo" :class="{ selected: b.lo === band.lo }">
              <span>{{ b.range }}</span
              ><span>{{ b.hits }} / {{ b.n }}</span
              ><b>{{ percent(b.rate) }}</b>
            </div>
            <small>Walsh et al. · PMID 21813346 · Table 2</small>
          </details>
        </div>
      </template>
      <div>
        {{
          l(
            '部分公开示例与本地模型得分有差异。欧洲队列比例不是个人准确率。小规模外部样本未显示校准改善，保留原始三类得分，不跨人群套用。',
            'Some published examples differ. Cohort rates do not give personal accuracy. A small external check showed no improvement. Original scores are retained without transfer to other populations.',
          )
        }}
      </div>
      <TraitChina v-if="prediction.scores" :scores="prediction.scores" />
      <small
        >IrisPlex · {{ l('六位点验证研究参数', 'Six-marker validation model') }} · Walsh et al. · PMID 20947461</small
      >
    </template>
    <template v-else>
      <b>{{ l('色素深浅 · 头发总黑色素模型', 'Hair shade · total melanin model') }}</b>
      <template v-if="shade != null">
        <strong>{{ shade.toFixed(1) }}</strong>
        <div class="scale">
          <span :style="{ left: Math.max(0, Math.min(100, ((shade - 4486.6) / 14047.8) * 100)) + '%' }" />
        </div>
        <div class="ends">
          <span>{{ l('较浅', 'Lighter') }}</span
          ><span>{{ l('较深', 'Darker') }}</span>
        </div>
        <div>
          {{
            l(
              '刻度是三个位点所有组合的模型输出范围。数值越大，估计色素越多。它不是实测值或人群百分位。',
              'Scale spans all possible three-marker outputs. Higher scores indicate more estimated pigment. These are model units, not measurements or population percentiles.',
            )
          }}
        </div>
      </template>
      <div v-else>{{ missing }}</div>
      <div>
        {{
          l(
            '独立测试集仅解释 25.2% 的差异。人群、年龄与环境会影响发色，不能据此确定金、棕或黑发。',
            'The model explained only 25.2% of variance in an independent test set. Population, age and environment affect hair colour. It cannot reliably assign blond, brown or black.',
          )
        }}
      </div>
      <small>Valenzuela et al. · 10.4172/2157-7145.1000139 · Table 3</small>
      <b>{{ l('红发相关证据 · MC1R', 'Red hair evidence · MC1R') }}</b>
      <div v-if="!prediction.red">{{ missing }}</div>
      <div v-else-if="prediction.red.reason">
        {{
          prediction.red.reason === 'phase'
            ? l('多个标记杂合，无法确定相位。', 'Multiple heterozygotes with unknown phase.')
            : l('该组合超出当前对照表范围，不能排除红发。', 'No matching comparison. Red hair cannot be ruled out.')
        }}
      </div>
      <div v-else>
        {{
          l(
            '英国研究中，携带对应纯合变异的样本里有',
            'Among carriers of the corresponding homozygous variant in the UK study,',
          )
        }}
        <b>{{ prediction.red.cases }} / {{ prediction.red.total }}</b>
        {{
          l(
            '报告为红发。这是队列观察人数，不能当作个人概率。',
            'reported red hair. Cohort counts do not give a personal probability.',
          )
        }}
      </div>
      <small>Morgan et al. · 10.1038/s41467-018-07691-z · Supplementary Table 2</small>
    </template>
  </section>
</template>
<style scoped>
.estimate {
  background: var(--card-2);
  padding: 18px;
  border: 1px solid var(--border);
  border-radius: 14px;
  gap: 10px;
  line-height: 1.5;
  font-size: 14px;
}
.estimate strong {
  font-size: 22px;
  color: var(--primary);
}
.estimate small,
.ends {
  color: var(--text-2);
}
.band {
  display: grid;
  grid-template-columns: 7em minmax(0, 1fr) 4em;
  align-items: center;
  gap: 8px;
}
.band b {
  text-align: right;
  font-variant-numeric: tabular-nums;
}
.track,
.track span,
.scale {
  height: 9px;
  background: var(--border);
  display: block;
  border-radius: 5px;
}
.track span {
  background: var(--primary);
}
.cohort {
  padding: 14px;
  background: var(--card-2);
  border-radius: 10px;
  overflow-wrap: anywhere;
}
.cohort summary {
  cursor: pointer;
  color: var(--primary);
}
.cohort .band {
  grid-template-columns: 1fr 1fr auto;
  padding: 4px 0;
  font-variant-numeric: tabular-nums;
}
.selected {
  font-weight: 700;
  color: var(--primary);
}
.scale {
  position: relative;
  background: linear-gradient(90deg, #f5dfa0, #af7544, #33241d);
  margin: 4px 6px;
}
.scale span {
  position: absolute;
  top: 50%;
  width: 13px;
  height: 13px;
  transform: translate(-50%, -50%);
  border: 2px solid white;
  box-shadow: 0 0 0 2px #364454;
  border-radius: 50%;
  background: #364454;
}
.ends {
  display: flex;
  justify-content: space-between;
  font-size: 12px;
}
</style>
