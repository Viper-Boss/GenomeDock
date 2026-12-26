<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { ref, shallowRef, computed, onBeforeUnmount, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { calibrate, limit, template, photoBenchmark } from './TraitChina'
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
watch(() => props.scores, reset, { deep: true })
function brier(x: { raw: number; upper: number; bounded: boolean }) {
  return x.bounded ? '[' + x.raw.toFixed(5) + ' – ' + x.upper.toFixed(5) + ']' : x.raw.toFixed(5)
}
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
          '福建汉族研究（235 人，24 位点检测）报告棕色虹膜推断准确率 99.6%，AUC 为 0.923。公开摘要没有本版分段实测数据，无法据此校准你的分数。',
          'A Fujian Han study (235 people, 24-marker assay) reported 99.6% accuracy for brown irises and an AUC of 0.923. The abstract lacks matched score bands for this model, so we cannot calibrate your score from it.',
        )
      }}
      · PMID 39382917
    </div>
    <details @toggle="!($event.target as HTMLDetailsElement).open && reset()">
      <summary>{{ l('用本地照片判读汇总数据校准', 'Calibrate with local photo-label aggregates') }}</summary>
      <div class="stack">
        <span>{{
          l(
            '按最高分颜色分开，蓝或棕，分段左闭右开，末段包含 100%。每个非空段拟合和验证各至少 30 人。test_sse 填验证集原始最高分与命中值的平方误差之和。只有计数时填 null，程序会计算误差范围。只在当前页面计算，不写入 PDF。',
            'Separate blue and brown top calls. Bands include the lower edge and only the last includes 100%. Each used band requires ≥30 per split. test_sse sums squared errors of original winning scores vs observed hits on the holdout. Use null for counts alone to bound the error. Page only, excluded from PDF.',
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
            >{{ l('独立验证人数', 'Holdout') }} {{ study.total }} · Brier {{ brier(study) }} →
            {{ study.fitted.toFixed(5) }} {{ l('（越低越好）', '(lower is better)') }}</span
          >
          <small v-if="study.bounded">{{
            l(
              '方括号给出原始误差的可能范围，只有拟合误差低于下界才算改善。',
              'Brackets bound the original error. The fitted error must fall below the lower bound to count as an improvement.',
            )
          }}</small>
          <details id="cn-bins">
            <summary>{{ l('逐段查看验证结果', 'Inspect each holdout band') }}</summary>
            <div v-for="bin in study.bins" :key="bin.lo" class="bin">
              <b
                >{{ bin.lo }}–{{ bin.hi === 100 ? '' : '<' }}{{ bin.hi }}% ·
                {{ bin.improved ? l('通过误差检查', 'Passed error checks') : l('暂不采用', 'Withheld') }}</b
              >
              <span
                >{{ l('拟合命中率', 'Fit') }} {{ percent(bin.rate) }} · {{ l('验证命中', 'Holdout') }}
                {{ bin.correct }}/{{ bin.test }} · Wilson 95% {{ percent(bin.observed.low) }} –
                {{ percent(bin.observed.high) }}</span
              >
              <span>Brier {{ brier(bin) }} → {{ bin.fitted.toFixed(5) }}</span>
            </div>
          </details>
          <div v-if="current" id="cn-current">
            {{ l('拟合组命中率', 'Fitted group agreement') }} {{ percent(current.rate) }} ({{ current.hits }}/{{
              current.n
            }}) · {{ l('验证命中', 'Observed') }} {{ current.correct }}/{{ current.test }} · Wilson 95%
            {{ percent(current.observed.low) }} – {{ percent(current.observed.high) }}
          </div>
          <div v-else>
            {{
              l(
                '当前颜色或分数未覆盖，或未能确认总体、合并组和原分段的验证误差均下降。未应用校准。',
                'Colour or score not covered, or improvement unconfirmed overall, in the pooled group or in this band. Calibration withheld.',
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
    <details id="cn-photo">
      <summary>
        {{ l('中国实测资料 · 为什么还不能直接校准？', 'Chinese study data · Why can’t we calibrate directly?') }}
      </summary>
      <div class="stack">
        <b>{{
          l(
            '北京同仁医院 · 2,239 位对照患者双眼照片',
            'Beijing Tongren Hospital · Both eyes of 2,239 clinical controls',
          )
        }}</b>
        <div v-for="g in photoBenchmark.grades" :key="g.grade" class="grade">
          <span>{{ l('等级', 'Grade') }} {{ g.grade }}</span>
          <span class="track" aria-hidden="true"><span :style="{ width: percent(g.share) }"></span></span>
          <span>{{ g.n }} {{ l('眼', 'eyes') }} · {{ percent(g.share) }}</span>
        </div>
        <span>{{
          l(
            '这 4,478 只眼的五级照片分布只描述该临床样本。同一人的两眼有关联，五级也不能换算成模型的三种颜色。缺少配对分数，未用于拟合。',
            'These five photo grades describe 4,478 eyes in a clinical sample. Paired eyes are correlated. Grades cannot be mapped to the three model colours. No paired scores, excluded from fitting.',
          )
        }}</span>
        <small
          >© Zhang et al. (2021) · Front. Cell Dev. Biol. · 10.3389/fcell.2021.713209 · CC BY ·
          {{ l('按表 1 计数重算占比', 'Shares recalculated from Table 1') }}</small
        >
        <span
          >{{
            l(
              '另一项研究覆盖 17 个人群的 2,666 名成年男性，公开摘要给出的是模型预测分布，没有同分段照片命中数。',
              'A separate study of 2,666 adult men in 17 populations reports prediction distributions in its abstract, without photo agreement counts by score band.',
            )
          }}
          · PMID 31833288</span
        >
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
.grade {
  display: grid;
  grid-template-columns: auto minmax(0, 1fr) auto;
  align-items: center;
  gap: 0.65rem;
  font-variant-numeric: tabular-nums;
}
.track,
.track span {
  display: block;
  height: 0.55rem;
  border-radius: 1rem;
  background: var(--border);
}
.track span {
  background: var(--primary, #4980d3);
}
.bin {
  display: grid;
  padding-block: 0.4rem;
  border-bottom: 1px solid var(--border);
  font-variant-numeric: tabular-nums;
}
</style>
