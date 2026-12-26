<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { ref, computed, watch, onBeforeUnmount } from 'vue'
import { useI18n } from 'vue-i18n'
import { Ruler, FileDown, ShieldCheck } from 'lucide-vue-next'
import { calibrate, cmTemplate, type Scale } from './HeightCalibration'
const props = defineProps<{ scale: Scale; score: number; disabled: boolean }>()
const { locale } = useI18n()
const l = (a: string, b: string) => (locale.value === 'en' ? b : a)
const model = ref<ReturnType<typeof calibrate>>()
const age = ref<number | string>(''),
  sex = ref('')
const consent = ref(false),
  confirmed = ref(false),
  busy = ref(false)
const error = ref('')
let ticket = 0
function reset() {
  ticket++
  model.value = undefined
  confirmed.value = false
  busy.value = false
  error.value = ''
  age.value = ''
  sex.value = ''
}
function revoke() {
  consent.value = false
  reset()
}
watch(() => [props.scale, props.score], revoke)
onBeforeUnmount(revoke)
watch([age, sex], () => (confirmed.value = false), { flush: 'sync' })
const cm = computed(() => model.value?.estimate(props.score, Number(age.value), sex.value))
async function load(e: Event) {
  const input = e.target as HTMLInputElement
  const file = input.files?.[0]
  input.value = ''
  reset()
  if (!file || !consent.value || props.disabled) return
  const id = ticket
  busy.value = true
  try {
    if (file.size > 16384 || !file.name.toLowerCase().endsWith('.json')) throw Error('file')
    const text = await file.text()
    if (ticket === id) model.value = calibrate(text, props.scale)
  } catch (e) {
    if (id === ticket) error.value = e instanceof Error && e.message === 'validation' ? 'validation' : 'schema'
  } finally {
    if (id === ticket) busy.value = false
  }
}
function download() {
  const a = document.createElement('a')
  a.href = URL.createObjectURL(
    new Blob([JSON.stringify(cmTemplate(props.scale), null, 2)], { type: 'application/json' }),
  )
  a.download = props.scale.model + '-height-template.json'
  try {
    a.click()
  } finally {
    setTimeout(() => URL.revokeObjectURL(a.href), 1000)
  }
}
</script>
<template>
  <details id="height-cm" @toggle="!($event.target as HTMLDetailsElement).open && revoke()">
    <summary>
      <Ruler :size="17" /> {{ l('成年身高估计 · 需要本地校准', 'Adult height estimate · Local calibration required') }}
    </summary>
    <div class="stack">
      <p>
        {{
          l(
            '原始分数没有厘米单位。公开研究缺少同版原始分数与实测身高的完整换算参数。没有适用的校准表时，请保留原始评分。',
            'Raw scores have no cm units. Published studies lack the full conversion for these raw scores. Keep the score if you have no suitable calibration.',
          )
        }}
      </p>
      <div class="row wrap">
        <button class="btn sm" id="cm-template" @click="download">
          <FileDown :size="15" />{{ l('下载空白模板', 'Blank template') }}
        </button>
        <span class="muted">{{ scale.model }} · {{ scale.assembly }} · JSON ≤ 16 KiB</span>
      </div>
      <details>
        <summary>{{ l('校准表要填什么？', 'Preparing calibration data') }}</summary>
        <p>
          {{
            l(
              '按同一性别、成年年龄范围和适用东亚队列分开制表。只使用相同版本完整原始分数与实测站立身高。拟合组和独立验证组各至少 100 人，互不重叠且无近亲。填写人数、评分均值、样本标准差和范围、身高均值及样本标准差（厘米）、两者的 Pearson 相关系数。请勿填写个人记录。',
              'Use a single applicable East Asian sex and adult age stratum. Use complete raw scores from this version and measured standing height. Supply two independent sets of at least 100 unrelated adults each, with counts, score means, sample SDs and ranges, height means and sample SDs (cm), and Pearson correlations. No individual records.',
            )
          }}
        </p>
      </details>
      <label
        ><input type="checkbox" id="cm-allow" v-model="consent" @change="!consent && reset()" />
        {{
          l(
            '我有权使用这份匿名汇总表。仅在当前页面处理，关闭后清除。',
            'I can use these anonymous aggregates. Process only on this page and clear on close.',
          )
        }}</label
      >
      <label v-if="consent"
        >{{ l('导入校准表', 'Import calibration') }}
        <input type="file" id="cm-file" accept=".json" :disabled="disabled || busy" @change="load"
      /></label>
      <div v-if="error" class="notice warn" role="alert">
        {{
          error === 'validation'
            ? l(
                '独立验证未通过，不能估算。请核对误差、偏差和评分范围。',
                'Holdout validation failed. Check error, bias and range.',
              )
            : l(
                '无法核对校准表，请检查模型摘要、单位、样本统计与授权声明。',
                'Check the model hash, units, cohort summaries and declarations.',
              )
        }}
      </div>
      <template v-if="model">
        <div class="source">
          <b>{{ model.cohort }} · {{ model.release }}</b> · {{ model.source }}<br />
          {{ l('拟合 / 独立验证', 'Fit / holdout') }} {{ model.n }} / {{ model.testN }} ·
          {{ l('评分适用范围', 'Score range') }} {{ model.low.toPrecision(5) }} – {{ model.high.toPrecision(5) }}
          <br />{{ l('验证集均方根误差', 'Holdout RMSE') }} {{ model.rmse.toFixed(2) }} cm ·
          {{ l('平均偏差', 'Bias') }} {{ model.bias.toFixed(2) }} cm ·
          {{ l('仅用拟合组均值的误差', 'Fit mean baseline RMSE') }} {{ model.baseline.toFixed(2) }} cm
        </div>
        <div class="row wrap">
          <label
            >{{ l('测量年龄（周岁）', 'Age in years') }}
            <input id="cm-age" type="number" min="18" max="120" step="1" v-model="age" class="input"
          /></label>
          <label
            >{{ l('研究性别分组', 'Study sex stratum') }}
            <select class="select" v-model="sex" id="cm-sex">
              <option value="">{{ l('请选择', 'Choose') }}</option>
              <option value="female">{{ l('女性', 'Female') }}</option>
              <option value="male">{{ l('男性', 'Male') }}</option>
            </select></label
          >
        </div>
        <div v-if="cm == null" class="notice warn">
          {{
            l(
              '仅限分数、年龄和性别均在校准范围内的成年人。',
              'Only adults within the calibrated score, age and sex stratum are eligible.',
            )
          }}
          {{ model.minAge }}–{{ model.maxAge }} · {{ model.sex === 'female' ? l('女性', 'Female') : l('男性', 'Male') }}
        </div>
        <template v-else>
          <label
            ><input type="checkbox" id="cm-confirm" v-model="confirmed" :disabled="disabled" />
            {{
              l(
                '我已核实研究来源、独立性与人群适用性，同意本次成年身高研究估计。',
                'I verified provenance, independence and population fit and consent to this adult estimate.',
              )
            }}</label
          >
          <div id="cm-result" v-if="confirmed" role="status">
            <div class="row">
              <ShieldCheck :size="17" />{{
                l('成年身高条件均值 · 研究预览', 'Mean adult height at this score · Research')
              }}
            </div>
            <strong>{{ cm.toFixed(1) }} cm</strong>
            <div>
              {{
                l(
                  '个体可能明显偏离均值。验证误差不代表个人预测区间。营养、年龄、环境与测量方式都会影响结果。不能用于预测儿童成长或医疗决策。',
                  'Individuals may differ substantially. Validation error is not a personal prediction interval. Age, nutrition, environment and measurement matter. Do not use for child growth or medical decisions.',
                )
              }}
            </div>
          </div>
        </template>
      </template>
    </div>
  </details>
</template>
<style scoped>
summary {
  cursor: pointer;
  font-weight: 600;
  color: var(--primary);
}
summary svg {
  vertical-align: middle;
  margin-right: 5px;
}
#height-cm {
  border-top: 1px solid var(--border);
  padding-top: 12px;
  line-height: 1.7;
}
.stack {
  margin-top: 10px;
}
p {
  margin: 0;
}
input {
  max-width: 100%;
}
#cm-age {
  width: 90px;
}
.source,
#cm-result {
  padding: 14px;
  border-radius: 12px;
  background: var(--card);
}
#cm-result {
  background: var(--primary-soft);
}
strong {
  display: block;
  font-size: 26px;
  color: var(--deep);
}
</style>
