<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { computed, ref, onBeforeUnmount, onMounted } from 'vue'
import { useI18n } from 'vue-i18n'
import { Dna, ShieldCheck } from 'lucide-vue-next'
import TraitHeight from './TraitHeight.vue'
import TraitPrediction, { validPrediction, type Prediction } from './TraitPrediction.vue'
import { api, ApiError } from '../api/client'
const props = defineProps<{ topic: string; title: string }>()
const { locale } = useI18n(),
  l = (a: string, b: string) => (locale.value === 'en' ? b : a)
type Profile = { id: string; alias: string; active: boolean }
type Site = {
  rs: string
  gene: string
  chr: string
  pos: number
  reference: string
  alt: string
  status: string
  genotype: string | null
  dp: number | null
  gq: number | null
  qual: number | null
  summary_zh: string
  summary_en: string
  source: string
}
type Result = { assembly: string; topic: string; edition: number; rows: Site[]; prediction?: Prediction }
const predict = ref(false),
  polygenic = ref(false)
const opened = ref(false),
  busy = ref(false),
  id = ref(''),
  consent = ref(false)
const profiles = ref<Profile[]>([]),
  result = ref<Result>(),
  error = ref('')
const usable = computed(() => result.value?.rows.filter((r) => r.status === 'called' && r.genotype).length || 0)
const reasons = computed<Record<string, string>>(() => ({
  missing: l('该位置没有记录', 'No record at this position'),
  duplicate: l('存在重复或重叠记录', 'Duplicate or overlapping records'),
  mismatch: l('坐标或等位基因与预设不符', 'Position or alleles do not match'),
  quality: l('未通过过滤或缺少足够的质量信息', 'Filtered or insufficient quality information'),
  genotype: l('缺少完整双倍体分型', 'Complete diploid call missing'),
  contig: l('染色体缺失或与参考不匹配', 'Chromosome unavailable or not verified'),
}))
let generation = 0,
  controller: AbortController | undefined
function clearPrediction() {
  result.value = undefined
  polygenic.value = false
}
function reset() {
  ++generation
  controller?.abort()
  controller = undefined
  busy.value = false
  consent.value = false
  predict.value = false
  polygenic.value = false
  error.value = ''
  result.value = undefined
}
function clear() {
  reset()
  id.value = ''
  profiles.value = []
  opened.value = false
}
onMounted(() => window.addEventListener('pagehide', clear))
onBeforeUnmount(() => {
  window.removeEventListener('pagehide', clear)
  clear()
})
async function run(action: 'list' | 'traits') {
  if (busy.value || (action === 'traits' && (!id.value || !consent.value))) return
  const ticket = ++generation
  opened.value = true
  busy.value = true
  error.value = ''
  result.value = undefined
  controller = new AbortController()
  try {
    if (action === 'list') {
      const p = await api.post<Profile[]>('/api/v1/profiles', { action }, controller.signal)
      if (ticket === generation) profiles.value = p.filter((x) => x.active)
    } else {
      const r = await api.post<Result>(
        '/api/v1/profiles',
        {
          action,
          id: id.value,
          consent: true,
          topic: props.topic,
          ...(polygenic.value ? { polygenic: true } : {}),
          ...(predict.value ? { predict: true } : {}),
        },
        controller.signal,
      )
      if (ticket !== generation) return
      if (
        r.topic !== props.topic ||
        r.edition !== (polygenic.value ? 4 : predict.value ? (props.topic === 'eyes' ? 3 : 2) : 1) ||
        (predict.value
          ? !validPrediction(props.topic, r.prediction, polygenic.value ? r.rows : undefined)
          : r.prediction !== undefined) ||
        !['GRCh37', 'GRCh38'].includes(r.assembly) ||
        r.rows.length !==
          (polygenic.value
            ? props.topic === 'height'
              ? 4
              : 3
            : props.topic === 'blood'
              ? 3
              : ['earwax', 'lactose', 'height'].includes(props.topic)
                ? 1
                : ['texture', 'skin', 'alcohol'].includes(props.topic)
                  ? 2
                  : predict.value
                    ? 6
                    : 2)
      )
        throw Error()
      result.value = r
    }
  } catch (e) {
    if (ticket === generation)
      error.value =
        e instanceof ApiError
          ? l(e.body.message_zh, e.body.message_en)
          : l('读取失败。请检查本地服务、档案及索引。', 'Check local service, profile and indexes.')
  } finally {
    if (ticket === generation) {
      busy.value = false
      controller = undefined
    }
  }
}
</script>
<template>
  <section class="card stack personal-trait">
    <div class="row wrap">
      <Dna :size="21" class="icon" />
      <h2>{{ l('个人位点分析', 'Personal markers') }} · {{ title }}</h2>
      <span class="tag gray">{{ l('研究预览', 'Research preview') }}</span
      ><span class="spacer" />
      <button id="trait-open" class="btn" :class="{ primary: !opened }" @click="opened ? clear() : run('list')">
        {{
          opened
            ? busy
              ? l('取消并清空', 'Cancel & clear')
              : l('清空并关闭', 'Clear & close')
            : l('选择本地档案', 'Select local profile')
        }}
      </button>
    </div>
    <div class="muted small">
      {{
        l(
          '默认仅查看位点。可另外授权运行个人预测模型，常规分析每项核对 1 至 6 个位点。身高大规模评分另行授权。使用已验证的 GRCh37 或 GRCh38 参考和单样本 VCF，仅在本机或 NAS 读取。',
          'Standard models use one to six markers. Larger height scores require separate permission. Review calls using a verified GRCh37 or GRCh38 reference and a single-sample VCF on your device or NAS.',
        )
      }}
    </div>
    <template v-if="opened">
      <div class="notice warn" role="alert" v-if="error">{{ error }}</div>
      <div class="row wrap" v-if="profiles.length">
        <select
          class="select"
          id="trait-profile"
          v-model="id"
          @change="reset"
          :aria-label="l('个人档案', 'Profile')"
          autocomplete="off"
        >
          <option value="">{{ l('请选择已授权档案', 'Choose an authorized profile') }}</option>
          <option v-for="p in profiles" :key="p.id" :value="p.id">{{ p.alias }}</option>
        </select>
        <label class="small"
          ><input id="trait-consent" type="checkbox" v-model="consent" :disabled="!id" @change="!consent && reset()" />
          {{
            l(
              '我获准查看此特征的位点记录，了解结果仅供研究。',
              'I am authorized to inspect these markers for research only.',
            )
          }}</label
        >
        <label class="small">
          <input
            id="trait-predict"
            type="checkbox"
            v-model="predict"
            :disabled="!consent || busy"
            @change="clearPrediction"
          />
          {{
            l(
              '另行授权本次个人预测或关联解读，了解模型可能不适用于我',
              'I also authorize a research estimate that may not generalize to me',
            )
          }}
        </label>
        <label v-if="predict && ['height', 'skin'].includes(topic)" class="small">
          <input
            type="checkbox"
            id="trait-polygenic"
            v-model="polygenic"
            :disabled="!consent || busy"
            @change="result = undefined"
          />
          {{
            topic === 'height'
              ? l(
                  '授权读取四个位点，计算相对假设基线的身高差值，无法推算个人身高',
                  'Allow four sites for a height contrast against a hypothetical baseline. Cannot predict stature.',
                )
              : l(
                  '授权读取三个位点，估算上臂内侧皮肤明度，跨人群适用性有限',
                  'Allow three sites to estimate inner upper arm lightness. Transfer across populations is limited.',
                )
          }}
        </label>
        <button id="trait-run" class="btn primary" :disabled="busy || !id || !consent" @click="run('traits')">
          {{ l('分析所选特征', 'Analyze trait markers') }}
        </button>
      </div>
      <TraitHeight v-if="topic === 'height' && id" :key="id" :profile="id" :disabled="busy" />
      <div v-if="busy" role="status">{{ l('正在核对本地数据…', 'Checking local records…') }}</div>
      <div v-else-if="!profiles.length && !error" class="notice">
        {{ l('暂无已授权档案。', 'No active profiles.') }}
        <router-link to="/profiles">{{ l('建立档案或重新授权', 'Create or authorize a profile') }} →</router-link>
      </div>
      <div v-if="result" class="stack" id="trait-result">
        <div class="row wrap" role="status">
          <b>{{ result.assembly }} · {{ l('可用位点', 'Usable markers') }} {{ usable }} / {{ result.rows.length }}</b>
          <span class="muted small"
            >{{ l('正链展示，省略相位', 'Forward strand, phase omitted') }} · v{{ result.edition }}</span
          >
        </div>
        <TraitPrediction v-if="predict && result.prediction" :prediction="result.prediction" :topic="topic" />
        <div class="site-grid">
          <article v-for="s in result.rows" :key="s.rs" class="site">
            <div class="row wrap">
              <b>{{ s.gene }}</b
              ><span class="small">{{ s.rs }}</span
              ><span class="spacer" /><strong class="call" :class="{ unknown: !s.genotype }">{{
                s.status === 'called' && s.genotype ? s.genotype : l('未知', 'Unknown')
              }}</strong>
            </div>
            <div class="small muted">{{ s.chr }}:{{ s.pos }} · {{ s.reference }} → {{ s.alt }}</div>
            <template v-if="s.status === 'called' && s.genotype">
              <div class="quality small">DP {{ s.dp }} · GQ {{ s.gq }} · QUAL {{ s.qual }}</div>
              <p>{{ l(s.summary_zh, s.summary_en) }}</p>
            </template>
            <p v-else>{{ reasons[s.status] || l('无法验证', 'Unverified') }}</p>
            <details>
              <summary class="muted small">{{ l('研究来源', 'Study') }}</summary>
              <code>{{ s.source }}</code>
            </details>
          </article>
        </div>
        <div class="notice small">
          <ShieldCheck :size="15" />
          {{
            l(
              '仅展示 PASS、QUAL ≥ 30、GQ ≥ 30、DP ≥ 10 的明确分型。仅列变异的 VCF 可能没有参考型记录，未检出一律保留为未知。',
              'Only explicit PASS calls with QUAL ≥ 30, GQ ≥ 30 and DP ≥ 10. Variant-only files may omit reference calls. Missing records remain unknown.',
            )
          }}
          {{
            topic === 'blood'
              ? l(
                  '临床 ABO 和 Rh 血型须由专业检测确认，不能据此输血或配血。',
                  'Does not establish ABO or Rh type. Do not use for transfusion or matching.',
                )
              : l(
                  '研究关联受人群背景等因素影响，不能用于医疗判断。',
                  'Associations vary across populations. Do not use for medical decisions.',
                )
          }}
        </div>
      </div>
    </template>
  </section>
</template>
<style scoped>
.personal-trait {
  overflow-wrap: anywhere;
  min-width: 0;
}
h2 {
  font-size: 18px;
  margin: 0;
}
.icon {
  color: var(--primary);
}
select {
  max-width: 100%;
}
.site-grid {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(min(100%, 280px), 1fr));
  gap: 14px;
}
.site {
  padding: 16px;
  background: var(--card-2);
  border-radius: 12px;
  border: 1px solid var(--border);
  font-size: 14px;
}
.call {
  color: var(--primary);
  font-size: 21px;
  letter-spacing: 0.02em;
}
.unknown {
  color: var(--text-2);
  font-size: 15px;
}
.quality {
  margin-top: 10px;
  font-variant-numeric: tabular-nums;
}
.site code {
  white-space: normal;
  font-size: 12px;
}
@media (max-width: 760px) {
  .site-grid {
    grid-template-columns: minmax(0, 1fr);
  }
}
</style>
