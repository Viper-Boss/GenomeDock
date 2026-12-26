<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { ref, shallowRef, computed, onBeforeUnmount, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { calibrate, limit, template } from './TraitChina'
import { percent } from './TraitCalibration'
const props = defineProps<{ scores: number[] }>()
const { locale } = useI18n()
const l = (zh: string, en: string) => (locale.value === 'en' ? en : zh)
const study = shallowRef<ReturnType<typeof calibrate>>()
const current = computed(() => study.value?.apply(props.scores))
const consent = ref(false),
  error = ref(false)
let ticket = 0
function reset() {
  ticket++
  study.value = undefined
  error.value = false
  consent.value = false
}
watch(() => props.scores, reset)
onBeforeUnmount(reset)
function download() {
  const url = URL.createObjectURL(new Blob([JSON.stringify(template(), null, 2)], { type: 'application/json' }))
  const a = document.createElement('a')
  a.href = url
  a.download = 'GD-iris-CN-template.json'
  a.click()
  setTimeout(() => URL.revokeObjectURL(url), 1000)
}
async function load(e: Event) {
  const el = e.target as HTMLInputElement,
    f = el.files?.[0]
  el.value = ''
  if (!f || !consent.value) return
  study.value = undefined
  error.value = false
  const id = ++ticket
  try {
    if (f.size > limit) throw Error()
    const data = await f.text()
    if (id === ticket) study.value = calibrate(data)
  } catch {
    if (id === ticket) error.value = true
  }
}
</script>
<template>
  <div id="eye-china" class="stack small">
    <b>{{ l('中国人群 · 本地校准预览', 'China · local calibration preview') }}</b>
    <div>
      {{
        l(
          '福建汉族研究（235 人，24 位点检测）报告棕色虹膜推断准确率 99.6%。缺少本版模型分段实测数据，不能作为你的准确率。',
          'A Fujian Han study (235 people, 24-marker assay) reported 99.6% accuracy for brown irises. It lacks matched score bands for this model. This figure cannot give your accuracy.',
        )
      }}
      · PMID 39382917
    </div>
    <details @toggle="!($event.target as HTMLDetailsElement).open && reset()">
      <summary>{{ l('用本地照片判读汇总数据校准', 'Calibrate with local photo-label aggregates') }}</summary>
      <div class="stack">
        <span>{{
          l(
            '按最高分颜色分开，蓝或棕，分段左闭右开，末段包含 100%。每个非空段拟合和验证各至少 30 人。test_sse 填验证集原始最高分与命中值的平方误差之和。只在当前页面计算，不写入 PDF。',
            'Separate blue and brown top calls. Bands include the lower edge and only the last includes 100%. Each used band requires ≥30 per split. test_sse sums squared errors of original winning scores vs observed hits on the holdout. Page only, excluded from PDF.',
          )
        }}</span>
        <button class="btn sm" id="cn-template" @click="download">
          {{ l('下载空白 JSON 模板', 'Download blank JSON template') }}
        </button>
        <label
          ><input type="checkbox" id="cn-consent" v-model="consent" @change="!consent && reset()" />{{
            l(
              '已获授权，仅含中国研究队列匿名汇总，照片独立判读，使用本版六位点模型，拟合与验证样本互不重叠且无亲缘关系。',
              'Authorized anonymous Chinese cohort aggregates only, independently graded photos and this six-marker version. Disjoint, unrelated calibration and test samples.',
            )
          }}</label
        >
        <label
          >{{ l('选择汇总文件（最多 16 KiB）', 'Choose aggregate (≤16 KiB)')
          }}<input id="cn-file" type="file" :disabled="!consent" accept=".json" @change="load"
        /></label>
        <div role="alert" v-if="error">
          {{
            l(
              '数据不符合模板。请检查版本、分段、人数及验证误差。',
              'Check model, bands, counts and holdout errors against the template.',
            )
          }}
        </div>
        <div v-if="study" class="stack" id="cn-result">
          <b
            >{{ study.cohort }} · {{ study.source }} · {{ study.release }} ·
            {{ study.top === 'brown' ? l('棕色', 'Brown') : l('蓝色', 'Blue') }}</b
          >
          <span
            >{{ l('独立验证人数', 'Holdout') }} {{ study.total }} · Brier {{ study.raw.toFixed(5) }} →
            {{ study.fitted.toFixed(5) }} {{ l('（越低越好）', '(lower is better)') }}</span
          >
          <div v-if="current" id="cn-current">
            {{ l('对应分段的拟合命中率', 'Fitted band agreement') }} {{ percent(current.rate) }} ({{ current.hits }}/{{
              current.n
            }}) · {{ l('验证命中', 'Observed') }} {{ current.correct }}/{{ current.test }} · Wilson 95%
            {{ percent(current.observed.low) }} – {{ percent(current.observed.high) }}
          </div>
          <div v-else>
            {{
              l(
                '当前颜色或分数未覆盖，或验证误差未同时在总体与对应段下降。未应用校准。',
                'Colour or score not covered, or no improvement both overall and in this band. Calibration withheld.',
              )
            }}
          </div>
          <small>{{
            l(
              '仅限所选队列。验证误差下降仍可能来自抽样波动，保留原始分数。',
              'Selected cohort only. Sampling variation may explain any improvement. Original scores retained.',
            )
          }}</small>
          <button class="btn sm" @click="reset">{{ l('清除汇总', 'Clear aggregates') }}</button>
        </div>
        <span v-else>{{ l('尚无本地中国队列校准。', 'No local Chinese cohort calibration loaded.') }}</span>
      </div>
    </details>
  </div>
</template>
<style scoped>
#eye-china {
  border-top: 1px solid var(--border);
  padding-top: 10px;
  overflow-wrap: anywhere;
}
input[type='file'] {
  display: block;
  width: 100%;
  max-width: 100%;
}
summary {
  cursor: pointer;
}
</style>
