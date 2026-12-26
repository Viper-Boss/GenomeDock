<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { computed, ref, onMounted, onBeforeUnmount, watch, nextTick } from 'vue'
import { useI18n } from 'vue-i18n'
import { Download, ShieldCheck, Play, Eraser, UsersRound } from 'lucide-vue-next'
import { api, ApiError } from '../api/client'
import type { FileRecord, ReferenceRecord } from '../api/types'
import { summary, type Comparison } from '../components/KinshipReport'

const { locale } = useI18n()
const l = (zh: string, en: string) => (locale.value === 'en' ? en : zh)
const choices = ref<{ id: string; name: string }[]>([])
const references = ref<{ id: string; name: string }[]>([])
const selected = ref(['', '', '']),
  reference = ref('')
const consent = ref([false, false, false]),
  minor = ref(''),
  guardian = ref(false),
  purpose = ref(false)
const roles = computed(() => [
  l('A · 子代', 'A · Offspring'),
  l('B · 待比较的父或母', 'B · Putative parent'),
  l('C · 已知的另一方家长（可选）', 'C · Known other parent (optional)'),
])
const loading = ref(false),
  busy = ref(false),
  saving = ref(false)
const failure = ref(''),
  pdfFailure = ref(false)
const result = ref<{ data: Comparison; date: Date }>()
const report = computed(() => result.value && summary(result.value.data, locale.value === 'en', result.value.date))
const ready = computed(
  () =>
    !!(
      selected.value[0] &&
      selected.value[1] &&
      reference.value &&
      new Set(selected.value).size === 3 &&
      selected.value.every((id, i) => !id || consent.value[i]) &&
      (minor.value === 'none' || (minor.value === 'child' && guardian.value)) &&
      purpose.value
    ),
)
let controller: AbortController | undefined
let generation = 0
function invalidate() {
  ++generation
  controller?.abort()
  controller = undefined
  busy.value = false
  result.value = undefined
  pdfFailure.value = false
  failure.value = ''
}
function revoke() {
  consent.value = [false, false, false]
  minor.value = ''
  guardian.value = false
  purpose.value = false
  invalidate()
}
function clear() {
  selected.value = ['', '', '']
  reference.value = ''
  revoke()
}
watch([selected, reference], revoke, { deep: true, flush: 'sync' })
watch(
  minor,
  () => {
    guardian.value = false
  },
  { flush: 'sync' },
)
watch([consent, minor, guardian, purpose], invalidate, { deep: true, flush: 'sync' })
async function load() {
  if (loading.value) return
  clear()
  loading.value = true
  try {
    const files = []
    let seen = 0
    for (let page = 1; page <= 100; page++) {
      const batch = await api.get<{ items: FileRecord[]; total: number }>(
        '/api/v1/files?format=vcf_gz&page_size=200&page=' + page,
      )
      for (const f of batch.items) {
        if (f.format === 'vcf_gz' && !f.gvcf && f.bgzf && f.exists) files.push({ id: f.id, name: f.display_name })
      }
      seen += batch.items.length
      if (!batch.items.length || seen >= batch.total) break
    }
    const refs = await api.get<ReferenceRecord[]>('/api/v1/references')
    references.value = refs.filter((r) => r.validation_status === 'verified').map(({ id, name }) => ({ id, name }))
    choices.value = files
  } catch {
    failure.value = l(
      '未能读取文件和参考列表，请检查本地服务。',
      'Unable to list inputs. Check the local service.',
    )
  } finally {
    loading.value = false
  }
}
onMounted(() => {
  window.addEventListener('pagehide', clear)
  load()
})
onBeforeUnmount(() => {
  window.removeEventListener('pagehide', clear)
  clear()
})
async function run() {
  if (!ready.value || busy.value || saving.value) return
  invalidate()
  const ticket = generation
  controller = new AbortController()
  busy.value = true
  try {
    const [left_id, right_id, third_id] = selected.value
    const data = await api.post<Comparison>(
      '/api/v1/kinship',
      {
        left_id,
        right_id,
        reference_id: reference.value,
        consent_left: consent.value[0],
        consent_right: consent.value[1],
        ...(third_id ? { third_id, consent_third: consent.value[2] } : {}),
        minor: minor.value === 'none' ? 'none' : 'authorized',
        research_only: purpose.value,
      },
      controller.signal,
    )
    if (ticket !== generation) return
    const date = new Date()
    if (!!data.third !== !!third_id) throw new Error()
    summary(data, false, date)
    result.value = { data, date }
    await nextTick()
    if (ticket === generation) document.getElementById('kin-report')?.focus()
  } catch (e) {
    if (ticket === generation)
      failure.value =
        e instanceof ApiError
          ? l(e.body.message_zh, e.body.message_en)
          : l(
              '无法验证比较结果。请检查样本和参考后重试。',
              'Could not verify the comparison. Check the samples and reference, then retry.',
            )
  } finally {
    if (ticket === generation) {
      busy.value = false
      controller = undefined
    }
  }
}
async function download() {
  if (!report.value || saving.value) return
  const ticket = generation,
    r = report.value
  saving.value = true
  pdfFailure.value = false
  try {
    const { pdf } = await import('../components/KinshipPdf')
    if (ticket !== generation) return
    const blob = await pdf(r)
    if (ticket !== generation) return
    const link = document.createElement('a')
    link.download = 'GenomeDock-IBS.pdf'
    link.href = URL.createObjectURL(blob)
    try {
      link.click()
    } finally {
      setTimeout(() => URL.revokeObjectURL(link.href), 1000)
    }
  } catch {
    if (ticket === generation) pdfFailure.value = true
  } finally {
    saving.value = false
  }
}
</script>

<template>
  <div class="page kin">
    <header class="page-head">
      <div>
        <h1 class="row wrap">
          <UsersRound :size="23" /> {{ l('亲子关系研究', 'Parent–child research') }}
          <span class="tag">{{ l('研究预览', 'Research preview') }}</span>
        </h1>
        <p>
          {{
            l(
              '选择两人比较共有位点，或加入第三人检查遗传一致性。无法确认或排除亲子关系。',
              'Compare sites for two people or add a third to check inheritance. Cannot establish or exclude parentage.',
            )
          }}
        </p>
      </div>
      <span class="spacer" />
      <button id="kin-clear" class="btn" :disabled="loading" @click="clear">
        <Eraser :size="15" />{{ busy ? l('取消并清空', 'Cancel and clear') : l('清空本页', 'Clear session') }}
      </button>
    </header>
    <div class="notice">
      <ShieldCheck :size="18" />{{
        l(
          '仅在本机或 NAS 处理。请勿秘密采样。切换文件会重置授权，离开页面会清除报告。',
          'Runs on this device or NAS. No covert sampling. Changing inputs resets consent. Leaving clears the report.',
        )
      }}
    </div>
    <div class="steps">
      <section class="stack card">
        <h2 class="row">
          <span class="step">1</span>{{ l('选择本地样本', 'Select local samples') }} <span class="spacer" /><button
            class="btn sm"
            :disabled="loading || busy || saving"
            @click="load"
          >
            {{ l('重新加载', 'Reload') }}
          </button>
        </h2>
        <div v-if="loading" role="status">{{ l('正在查找本地文件…', 'Finding local files…') }}</div>
        <template v-else>
          <div class="row wrap small">
            <router-link to="/files">{{ l('登记单样本 VCF', 'Register a single-sample VCF') }} →</router-link>
            <router-link to="/references">{{ l('导入参考', 'Import reference') }} →</router-link>
          </div>
          <div v-if="choices.length < 2 || !references.length" class="notice warn">
            {{
              l(
                '需要两份不同的 BGZF VCF 和一个已验证参考。',
                'Two distinct BGZF VCFs and a verified reference are required.',
              )
            }}
          </div>
          <label class="field" v-for="(role, i) in roles" :key="i"
            >{{ role }}
            <select
              class="select"
              :id="['kin-left', 'kin-right', 'kin-third'][i]"
              :disabled="busy"
              v-model="selected[i]"
              autocomplete="off"
            >
              <option value="">
                {{ i === 2 ? l('只做双人比较', 'Pair only') : l('选择文件', 'Select file') }}
              </option>
              <option
                v-for="(f, j) in choices"
                :key="f.id"
                :value="f.id"
                :disabled="selected.some((v, k) => k !== i && v === f.id)"
              >
                {{ j + 1 }} · {{ f.name }}
              </option>
            </select>
          </label>
          <label class="field"
            >{{ l('共同参考基因组', 'Shared reference') }}
            <select class="select" id="kin-reference" :disabled="busy" v-model="reference" autocomplete="off">
              <option value="">{{ l('选择已验证的参考', 'Select verified reference') }}</option>
              <option v-for="r in references" :key="r.id" :value="r.id">{{ r.name }}</option>
            </select>
          </label>
          <small class="muted">{{
            l(
              '使用已建索引的单样本 .vcf.gz，样本编号须不同。需有 GT、GQ、DP 及常染色体长度和 MD5，支持 GRCh37 / 38。',
              'Use indexed single-sample .vcf.gz files with distinct sample IDs. Requires GT, GQ, DP and autosome lengths and MD5s for GRCh37 / 38.',
            )
          }}</small>
        </template>
      </section>
      <section class="stack card">
        <h2 class="row"><span class="step">2</span>{{ l('确认知情授权', 'Verify informed consent') }}</h2>
        <small class="muted">{{
          l(
            '请先选好文件和参考，再逐一确认所有参与者均已知情、自愿授权本次比较。',
            'Select inputs first. Verify informed, voluntary authorization for this comparison from every participant.',
          )
        }}</small>
        <fieldset class="stack" :disabled="!selected[0] || !selected[1] || !reference || busy">
          <legend>{{ l('样本授权', 'Sample authorization') }}</legend>
          <label v-for="(role, i) in roles.slice(0, selected[2] ? 3 : 2)" :key="i" class="check">
            <input :id="'kin-consent-' + ['a', 'b', 'c'][i]" type="checkbox" v-model="consent[i]" />
            {{ role }} · {{ l('已取得合法授权', 'Consent obtained') }}
          </label>
          <div class="row wrap">
            <label class="check"
              ><input type="radio" name="kin-age" id="kin-adult" value="none" v-model="minor" />{{
                l('均为成年人', 'All adults')
              }}</label
            >
            <label class="check"
              ><input type="radio" name="kin-age" id="kin-child" value="child" v-model="minor" />{{
                l('涉及未成年人', 'Minors involved')
              }}</label
            >
          </div>
          <label class="check" v-if="minor === 'child'"
            ><input type="checkbox" id="kin-guardian" v-model="guardian" />{{
              l(
                '已取得合法监护授权，尊重孩子的意愿，确保符合其最佳利益。',
                'Lawful guardian permission obtained. The child’s wishes and best interests are protected.',
              )
            }}</label
          >
          <label class="check"
            ><input type="checkbox" id="kin-purpose" v-model="purpose" />{{
              l(
                '仅用于研究。了解样本身份未经核验，结果不能用于亲子鉴定或法律用途。',
                'Research only. Sample identity is unverified. Results cannot be used for parentage decisions or legal purposes.',
              )
            }}</label
          >
        </fieldset>
        <button id="kin-run" class="btn primary" :disabled="!ready || busy || saving" @click="run">
          <Play :size="16" />{{
            busy ? l('正在比较…', 'Comparing…') : l('一键比较并生成报告', 'Compare and generate report')
          }}
        </button>
        <small class="muted" role="status">{{
          busy
            ? l('清空会丢弃结果，本地计算可能继续。', 'Clearing discards results. Local computation may continue.')
            : l('原文件只读，报告默认不保存。', 'Source files are read-only. No automatic report saving.')
        }}</small>
      </section>
    </div>
    <div class="notice warn" role="alert" v-if="failure">{{ failure }}</div>
    <article v-if="report" id="kin-report" tabindex="-1" class="card stack" aria-labelledby="kin-title">
      <header class="row wrap">
        <h2 id="kin-title">{{ report.title }}</h2>
        <span class="tag">{{ report.assembly }}</span>
        <span class="spacer" />
        <button id="kin-pdf" class="btn primary" :disabled="saving" @click="download">
          <Download :size="16" />{{ l('导出 PDF', 'Export PDF') }}
        </button>
      </header>
      <small class="muted">{{ report.date }} · {{ report.scope }}</small>
      <small v-if="pdfFailure" role="alert">{{ l('导出失败，请重试。', 'Export failed. Please retry.') }}</small>
      <small>{{
        l(
          'PDF 仅含汇总，不含姓名、文件名、样本编号或位点明细。导出后请妥善保管，清空本页不会删除已下载文件。',
          'PDF contains summaries only. No names, filenames, sample IDs or individual sites. Protect downloaded copies. Clearing the page will not delete them.',
        )
      }}</small>
      <div class="notice warn">{{ report.limits }}</div>
      <template v-for="(counts, i) in [report.counts, report.trioCounts]" :key="i">
        <template v-if="counts.length">
          <h3>{{ i ? 'A + B + C' : 'A + B' }}</h3>
          <div class="counts">
            <div v-for="[key, n] in counts" :key="key">
              <span>{{ key }}</span
              ><b>{{ n }}</b>
            </div>
          </div>
          <div class="notice warn" v-if="i ? report.trioWarning : report.warning">
            {{ i ? report.trioWarning : report.warning }}
          </div>
        </template>
      </template>
      <div class="scroll">
        <table class="table num">
          <thead>
            <tr>
              <th scope="col" v-for="col in report.labels" :key="col">{{ col }}</th>
            </tr>
          </thead>
          <tbody>
            <tr v-for="[label, ...counts] in report.rows" :key="label">
              <th scope="row">{{ label }}</th>
              <td v-for="(n, i) in counts" :key="i">{{ n }}</td>
            </tr>
          </tbody>
        </table>
      </div>
      <details>
        <summary>{{ l('按染色体查看', 'View by chromosome') }}</summary>
        <div class="scroll">
          <table class="table num">
            <thead>
              <tr>
                <th scope="col" v-for="col in report.cols" :key="col">{{ col }}</th>
              </tr>
            </thead>
            <tbody>
              <tr v-for="row in report.chromRows" :key="row[0]">
                <td v-for="(n, i) in row" :key="i">{{ n }}</td>
              </tr>
            </tbody>
          </table>
        </div>
      </details>
      <h3>{{ l('如何理解这些数字', 'Reading the counts') }}</h3>
      <div>{{ report.method }}</div>
      <div class="muted" v-for="note in report.notes" :key="note">{{ note }}</div>
    </article>
  </div>
</template>

<style scoped>
.steps,
.counts {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(min(100%, 350px), 1fr));
  gap: 16px;
}
.kin {
  line-height: 1.55;
  overflow-wrap: anywhere;
}
h2 {
  font-size: 17px;
}
h3 {
  font-size: 15px;
}
.step {
  width: 27px;
  height: 27px;
  border-radius: 50%;
  display: grid;
  place-items: center;
  color: var(--primary);
  background: var(--primary-soft);
}
.field {
  display: grid;
  gap: 5px;
  min-width: 0;
}
select {
  width: 100%;
  min-width: 0;
  text-overflow: ellipsis;
}
fieldset {
  border: 0;
  padding: 0;
  margin: 0;
  min-width: 0;
  flex: 1;
}
legend {
  font-weight: 600;
  padding: 0 0 8px;
}
.check {
  display: flex;
  align-items: flex-start;
  gap: 8px;
  cursor: pointer;
}
input {
  accent-color: var(--primary);
  margin: 4px 0 0;
  flex: none;
}
fieldset:disabled {
  color: var(--text-2);
}
fieldset:disabled label {
  cursor: default;
}
#kin-report {
  scroll-margin-top: 90px;
}
#kin-report:focus-visible {
  outline: 2px solid var(--primary);
}
.counts {
  grid-template-columns: repeat(auto-fit, minmax(min(100%, 160px), 1fr));
  gap: 8px;
}
.counts div {
  padding: 13px;
  background: var(--card-2);
  border: 1px solid var(--border);
  border-radius: var(--radius-sm);
}
.counts span {
  color: var(--text-2);
  font-size: 13px;
}
.counts b {
  display: block;
  font-variant-numeric: tabular-nums;
  font-size: 22px;
}
.scroll {
  overflow: auto;
}
th,
td {
  white-space: nowrap;
}
summary {
  cursor: pointer;
  color: var(--primary);
}
@media print {
  .kin {
    display: none;
  }
}
</style>
