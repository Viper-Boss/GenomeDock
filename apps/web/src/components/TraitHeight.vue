<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { computed, ref, onBeforeUnmount, watch } from 'vue'
import HeightEstimate from './HeightEstimate.vue'
import { useI18n } from 'vue-i18n'
import { api, ApiError } from '../api/client'
const props = defineProps<{ profile: string; disabled: boolean }>()
const { locale } = useI18n()
const l = (zh: string, en: string) => (locale.value === 'en' ? en : zh)
const models = [
  {
    id: 'PGS002803',
    assembly: 'GRCh37',
    variants: 990792,
    total: 955806,
    bytes: 23972101,
    sha: '7f058628b955c385d37bad89eb3531233e6d257cdfe282970d01a69676b56cb7',
    source: 'Yengo et al. · Nature 2022',
  },
  {
    id: 'PGS002748',
    assembly: 'GRCh38',
    variants: 251,
    total: 251,
    bytes: 3696,
    sha: '25dae89b414a1854aa726def5eb05c9e99ecf9a6b3524ae1a1239a19d189aa91',
    source: 'Chiou et al. · BMC Medicine 2022',
  },
]
type Meta = { model: string; sha256: string; bytes: number; offline: boolean; ready: boolean }
const reasons = ['missing', 'quality', 'genotype', 'duplicate', 'mismatch', 'contig'] as const
type Result = Record<(typeof reasons)[number], number> & {
  assembly: string
  model: string
  sha256: string
  edition: number
  total: number
  variants: number
  zero: number
  called: number
  score: number | null
  min_score: number
  max_score: number
  weight_coverage: number
}
const names = computed(() => [
  l('未记录', 'Absent'),
  l('质量不足', 'Quality'),
  l('分型异常', 'Genotype'),
  l('重复', 'Duplicate'),
  l('不匹配', 'Mismatch'),
  l('序列未核实', 'Unverified sequence'),
])
const choice = ref(0)
const selected = computed(() => models[choice.value])
const terms = ref(false),
  consent = ref(false)
const meta = ref<Meta>(),
  result = ref<Result>()
const error = ref(''),
  pending = ref('')
let abort: AbortController | undefined
function clear() {
  abort?.abort()
  abort = undefined
  result.value = undefined
  pending.value = ''
  error.value = ''
  consent.value = false
}
function reset() {
  clear()
  meta.value = undefined
  terms.value = false
}
watch(choice, reset, { flush: 'sync' })
watch(() => props.profile, reset, { flush: 'sync' })
onBeforeUnmount(reset)
async function run(action: 'status' | 'download' | 'height_pgs') {
  if (props.disabled || pending.value) return
  const m = selected.value
  if (action === 'height_pgs' && (!props.profile || !consent.value || !meta.value?.ready)) return
  if (action === 'download' && (!terms.value || meta.value?.offline !== false || meta.value.ready)) return
  clear()
  const controller = new AbortController()
  abort = controller
  pending.value = action
  const signal = controller.signal
  try {
    if (action === 'height_pgs') {
      const r = await api.post<Result>(
        '/api/v1/profiles',
        { action, model: m.id, id: props.profile, consent: true, research_only: true },
        signal,
      )
      if (signal.aborted) return
      const counts = [r.called, ...reasons.map((k) => r[k])]
      if (
        r.model !== m.id ||
        r.sha256 !== m.sha ||
        r.assembly !== m.assembly ||
        r.edition !== 1 ||
        r.total !== m.total ||
        r.variants !== m.variants ||
        r.zero !== m.variants - m.total ||
        counts.some((c) => !Number.isSafeInteger(c) || c < 0) ||
        counts.reduce((a, b) => a + b, 0) !== m.total ||
        ![r.weight_coverage, r.min_score, r.max_score].every(Number.isFinite) ||
        r.min_score > r.max_score ||
        r.weight_coverage < 0 ||
        r.weight_coverage > 1 ||
        (r.called === m.total
          ? r.score !== r.min_score || r.score !== r.max_score || r.weight_coverage !== 1
          : r.score !== null)
      )
        throw Error()
      result.value = r
    } else {
      meta.value = undefined
      const r = await api.post<Meta>(
        '/api/v1/height-models',
        { model: m.id, action, ...(action === 'download' ? { accept_terms: true } : {}) },
        signal,
      )
      if (signal.aborted) return
      if (
        r.model !== m.id ||
        r.sha256 !== m.sha ||
        r.bytes !== m.bytes ||
        typeof r.offline !== 'boolean' ||
        typeof r.ready !== 'boolean' ||
        (action === 'download' && !r.ready)
      )
        throw Error()
      meta.value = r
    }
  } catch (e) {
    if (!signal.aborted)
      error.value =
        e instanceof ApiError
          ? l(e.body.message_zh, e.body.message_en)
          : l('无法核对本地模型或结果，请检查版本。', 'Could not verify the local model or result. Check the version.')
  } finally {
    if (!signal.aborted) pending.value = ''
  }
}
const fmt = (v: number) => v.toLocaleString('en-US', { maximumSignificantDigits: 8 })
</script>
<template>
  <details id="height-pgs" @toggle="!($event.target as HTMLDetailsElement).open && reset()">
    <summary>
      {{ l('东亚人群身高多基因评分', 'Height scores from East Asian studies') }} ·
      {{ l('独立研究预览', 'Separate research preview') }}
    </summary>
    <div class="stack small">
      <div class="row wrap">
        <label
          >{{ l('选择与档案一致的参考版本', 'Match your profile reference') }}
          <select id="pgs-model" class="select" v-model="choice" :disabled="!!pending || disabled">
            <option v-for="(m, i) in models" :key="m.id" :value="i">
              {{ m.assembly }} · {{ m.id }} · {{ fmt(m.variants) }} {{ l('项', 'rows') }}
            </option>
          </select></label
        >
        <button class="btn sm" id="pgs-check" @click="run('status')" :disabled="!!pending || disabled">
          {{ l('检查本地模型', 'Check local model') }}
        </button>
      </div>
      <div>
        {{ selected.source }} ·
        {{
          choice === 0
            ? l(
                '东亚研究 472,730 人，另在英国生物样本库 2,246 名东亚血统参与者中评估。排除 34,986 项零权重。',
                '472,730 East Asian participants. Evaluated in 2,246 UK Biobank participants of East Asian ancestry. Excludes 34,986 zero weights.',
              )
            : l(
                '台湾生物样本库 251 位点模型，使用独立的权重和量纲。',
                'Taiwan Biobank 251-site model with its own weights and scale.',
              )
        }}
      </div>
      <code>https://www.pgscatalog.org/score/{{ selected.id }}/</code>
      <div v-if="meta" class="stack">
        <code>SHA-256 · {{ meta.sha256 }}</code>
        <template v-if="!meta.ready">
          <div v-if="meta.offline" class="notice warn">
            {{ l('完全离线模式下无法下载缺少的模型。', 'Missing model. Downloads disabled offline.') }}
          </div>
          <template v-else>
            <label
              ><input type="checkbox" id="pgs-terms" v-model="terms" />
              {{
                l(
                  '我已核对 PGS Catalog 与作者的使用条件并同意从 ftp.ebi.ac.uk 获取公开权重。仅发送模型请求，对方可见 IP。',
                  'I verified the Catalog and author terms and authorize fetching public weights from ftp.ebi.ac.uk. Only the model is requested. The host sees my IP.',
                )
              }}</label
            >
            <button class="btn" id="pgs-download" :disabled="!terms || disabled || !!pending" @click="run('download')">
              {{ l('下载并校验', 'Download and verify') }} · {{ fmt(selected.bytes) }} B
            </button>
          </template>
        </template>
        <template v-else>
          <b id="pgs-ready">{{ l('模型已校验，可离线使用', 'Verified model ready offline') }}</b>
          <div>
            {{
              l(
                '需包含参考纯合位点的单样本 VCF。仅列出变异的文件通常无法完整评分。每次计算可能需要数分钟。不得合并不同模型、推算儿童成长或人群排名。',
                'Requires a single-sample VCF with explicit reference calls. Variant-only files usually lack required sites. May take minutes. Do not combine scores or infer growth or population rank.',
              )
            }}
          </div>
          <template v-if="!result && pending !== 'height_pgs'"
            ><label
              ><input
                type="checkbox"
                id="pgs-consent"
                v-model="consent"
                :disabled="!!pending || disabled"
                @change="!consent && clear()"
              />{{
                l(
                  '已获授权在此档案中单独核对以下数量的位点，仅供研究，结果不写入综合报告',
                  'Authorized for this profile and research only. Excluded from the combined report. Sites checked',
                )
              }}
              · {{ fmt(selected.total) }}</label
            >
            <button
              id="pgs-run"
              class="btn primary"
              :disabled="disabled || !consent || !!pending"
              @click="run('height_pgs')"
            >
              {{ l('本地计算身高评分', 'Calculate height score locally') }}
            </button></template
          >
        </template>
      </div>
      <div v-if="pending" role="status">
        {{
          pending === 'height_pgs'
            ? l('正在分批读取本地档案…', 'Reading local profile in batches…')
            : l('核对模型中…', 'Verifying model…')
        }}
      </div>
      <div v-if="error" role="alert" class="notice warn">{{ error }}</div>
      <div v-if="result" id="pgs-result" role="status" class="stack">
        <div class="metrics">
          <div>
            {{ l('合格位点', 'Passing calls') }}<b>{{ fmt(result.called) }} / {{ fmt(result.total) }}</b>
          </div>
          <div>
            {{ l('绝对权重覆盖率', 'Absolute weight covered')
            }}<b
              >{{
                result.weight_coverage < 1 && result.weight_coverage > 0.9999
                  ? '<100'
                  : fmt(100 * result.weight_coverage)
              }}%</b
            >
          </div>
          <div>
            {{ l('原始加权和', 'Raw weighted sum')
            }}<b>{{ result.score === null ? l('数据不足', 'Insufficient data') : fmt(result.score) }}</b>
          </div>
        </div>
        <template v-if="result.score === null">
          <div class="row wrap">
            <span v-for="(key, i) in reasons" :key="key">{{ names[i] }} · {{ fmt(result[key]) }}</span>
          </div>
          <div>
            {{
              l(
                '未知位点按每处 0 至 2 份计算的理论范围，不代表置信区间。',
                'Mathematical bounds allowing 0–2 copies per unknown site. No confidence level is implied.',
              )
            }}
            {{ fmt(result.min_score) }} … {{ fmt(result.max_score) }}
          </div>
        </template>
        <div>
          {{
            l(
              '原始评分不能直接当作身高。不同人群、年龄和成长环境会影响适用性。',
              'The raw score alone is not a height. Population, age and environment affect transferability.',
            )
          }}
        </div>
      </div>
      <HeightEstimate
        v-if="result && result.score !== null"
        :scale="result"
        :score="result.score"
        :disabled="disabled"
      />
      <button class="btn sm" v-if="pending || error || result" @click="clear">
        {{
          pending
            ? l('取消请求并清空（服务端读取可能继续）', 'Cancel and clear (server may continue)')
            : l('清空结果', 'Clear result')
        }}
      </button>
    </div>
  </details>
</template>
<style scoped>
details {
  border: 1px solid var(--border);
  background: var(--card-2);
  padding: 14px;
  border-radius: var(--radius-sm);
  overflow-wrap: anywhere;
  min-width: 0;
}
summary {
  font-weight: 650;
  cursor: pointer;
}
summary + div {
  margin-top: 14px;
}
.metrics {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(min(200px, 100%), 1fr));
  gap: 10px;
}
.metrics div {
  background: var(--card);
  padding: 12px;
  border-radius: var(--radius-sm);
}
.metrics b {
  font-size: 17px;
  display: block;
  margin-top: 6px;
  color: var(--primary);
}
label,
select {
  max-width: 100%;
  min-width: 0;
}
select {
  display: block;
  margin-top: 6px;
}
</style>
