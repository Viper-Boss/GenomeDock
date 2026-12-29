<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { computed, ref, onMounted, onBeforeUnmount, onDeactivated, watch, nextTick } from 'vue'
import { useI18n } from 'vue-i18n'
import { Download, ShieldCheck, Play, Eraser, UsersRound, Cpu, FileText } from 'lucide-vue-next'
import ChipKinship from '../components/ChipKinship.vue'
import VcfFilter from '../components/VcfFilter.vue'
import { FilterMismatch } from '../components/callNotes'
import { api, ApiError } from '../api/client'
import { registered, verifiedReferences } from '../components/kinshipFiles'
import { summary, type Comparison } from '../components/KinshipReport'
import KinshipJoint from '../components/KinshipJoint.vue'
import type { JointStudy } from '../components/KinshipJoint'
import KinshipLinkage from '../components/KinshipLinkage.vue'
import { permitsLinkage, type LinkageInput } from '../components/KinshipLinkage'
import FrequencyLibrary from '../components/FrequencyLibrary.vue'
import { sharesChromosome, type Panel, type FixedPair } from '../components/KinshipModel'

const { locale } = useI18n()
const chipMode = ref(false)
const chip = ref<InstanceType<typeof ChipKinship>>()
const l = (zh: string, en: string) => (locale.value === 'en' ? en : zh)
const choices = ref<{ id: string; name: string }[]>([])
const references = ref<{ id: string; name: string }[]>([])
const listError = ref('')
const selected = ref(['', '', '']),
  reference = ref('')
const consent = ref([false, false, false]),
  minor = ref(''),
  guardian = ref(false),
  purpose = ref(false)
const modelEnabled = ref(false)
const allowUnfiltered = ref(false)
const panel = ref<Panel>()
const fixed = ref<FixedPair>()
const linked = ref(false),
  linkConsent = ref(false)
const linkage = ref<LinkageInput>()
const whole = ref(false),
  jointConsent = ref(false),
  regularizationConsent = ref(false),
  joint = ref<JointStudy>()
const jointAllowed = computed(
  () =>
    !!joint.value &&
    (!joint.value.requiresRegularization || (joint.value.builtin === true && regularizationConsent.value)),
)
function setJoint(data?: JointStudy) {
  joint.value = data
  jointConsent.value = false
}
watch(
  regularizationConsent,
  () => {
    jointConsent.value = false
    invalidate()
  },
  { flush: 'sync' },
)
watch(whole, () => setJoint(), { flush: 'sync' })
function setLinkage(data?: LinkageInput) {
  linkage.value = data
  linkConsent.value = false
}
watch(linked, () => setLinkage(), { flush: 'sync' })
function selectPanel(p?: Panel, pair?: FixedPair) {
  whole.value = false
  setJoint()
  linked.value = false
  setLinkage()
  panel.value = p
  fixed.value = pair
}
const multiple = computed(() => panel.value && sharesChromosome(panel.value))
const modelConsent = ref(false),
  populationConsent = ref(false)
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
const result = ref<{
  data: Comparison
  date: Date
  fixed?: FixedPair
  linkage?: LinkageInput
  joint?: JointStudy
}>()
const report = computed(
  () =>
    result.value &&
    summary(
      result.value.data,
      locale.value === 'en',
      result.value.date,
      result.value.fixed,
      result.value.linkage,
      result.value.joint,
      allowUnfiltered.value,
    ),
)
const ready = computed(
  () =>
    !!(
      selected.value[0] &&
      !(modelEnabled.value && allowUnfiltered.value) &&
      selected.value[1] &&
      reference.value &&
      new Set(selected.value).size === 3 &&
      selected.value.every((id, i) => !id || consent.value[i]) &&
      (minor.value === 'none' || (minor.value === 'child' && guardian.value)) &&
      purpose.value &&
      (!whole.value ||
        (!linked.value && permitsLinkage(fixed.value) && jointAllowed.value && jointConsent.value)) &&
      (!linked.value || (permitsLinkage(fixed.value) && linkage.value && linkConsent.value)) &&
      (!modelEnabled.value || (panel.value && modelConsent.value && populationConsent.value))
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
  jointConsent.value = false
  regularizationConsent.value = false
  linkConsent.value = false
  modelConsent.value = false
  populationConsent.value = false
  invalidate()
}
function clear() {
  chip.value?.clear()
  selected.value = ['', '', '']
  modelEnabled.value = false
  selectPanel()
  reference.value = ''
  revoke()
}
watch(chipMode, clear, { flush: 'sync' })
watch([selected, reference, modelEnabled], () => { allowUnfiltered.value = false }, { deep: true, flush: 'sync' })
watch(allowUnfiltered, revoke, { flush: 'sync' })
onDeactivated(clear)
watch(
  modelEnabled,
  () => {
    selectPanel()
  },
  { flush: 'sync' },
)
watch([selected, reference, modelEnabled, panel, linked, linkage, whole, joint], revoke, {
  deep: true,
  flush: 'sync',
})
watch(
  minor,
  () => {
    guardian.value = false
  },
  { flush: 'sync' },
)
watch(
  [consent, minor, guardian, purpose, modelConsent, populationConsent, linkConsent, jointConsent],
  invalidate,
  {
    deep: true,
    flush: 'sync',
  },
)
async function load() {
  if (loading.value) return
  clear()
  listError.value = ''
  loading.value = true
  try {
    const files = await registered('vcf_gz')
    references.value = await verifiedReferences()
    choices.value = files
  } catch {
    references.value = []
    choices.value = []
    listError.value = l(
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
        allow_unfiltered: allowUnfiltered.value,
        consent_right: consent.value[1],
        ...(third_id ? { third_id, consent_third: consent.value[2] } : {}),
        minor: minor.value === 'none' ? 'none' : 'authorized',
        research_only: purpose.value,
        ...(whole.value && joint.value
          ? {
              joint: joint.value.requiresRegularization
                ? { ...joint.value.input, regularize: true }
                : joint.value.input,
              confirm_joint: jointConsent.value,
              ...(joint.value.requiresRegularization
                ? { confirm_regularization: regularizationConsent.value }
                : {}),
            }
          : {}),
        ...(linked.value && linkage.value ? { linkage: linkage.value, confirm_linkage: linkConsent.value } : {}),
        ...(modelEnabled.value && panel.value
          ? { panel_id: panel.value.id, confirm_model: modelConsent.value && populationConsent.value }
          : {}),
      },
      controller.signal,
    )
    if (ticket !== generation) return
    const date = new Date()
    if (
      !!data.third !== !!third_id ||
      !!data.model !== modelEnabled.value ||
      (data.model &&
        (data.model.sha256 !== panel.value?.sha256 ||
          data.model.assembly !== panel.value.assembly ||
          data.model.expected !== panel.value.markers.length ||
          data.model.multiple_per_chromosome !== multiple.value ||
          (multiple.value && !panel.value.builtin) ||
          data.chromosomes !== new Set(panel.value.markers.map((m) => m.chromosome)).size ||
          data.per_chromosome.some((chr) => {
            const markers = panel.value!.markers.filter(
              (m) => String(m.chromosome) === chr.chrom.replace(/^chr/, ''),
            )
            return markers.length === 0 || chr.comparable > markers.length
          }) ||
          data.model.rows.some(
            (row) =>
              !panel.value!.markers.some(
                (m) =>
                  m.rsid === row.rsid &&
                  String(m.chromosome) === row.chrom.replace(/^chr/, '') &&
                  m.pos === row.pos &&
                  Math.abs(m.ac / m.an - row.alt_frequency) < 1e-12,
              ),
          )))
    )
      throw new Error()
    summary(data, false, date, fixed.value, linkage.value, joint.value, allowUnfiltered.value)
    result.value = { data, date, fixed: fixed.value, linkage: linkage.value, joint: joint.value }
    await nextTick()
    if (ticket === generation) document.getElementById('kin-report')?.focus()
  } catch (e) {
    if (ticket === generation)
      failure.value =
        e instanceof FilterMismatch
          ? l('无法核实 VCF 过滤策略，请检查本地服务版本后重试。', 'Could not verify VCF filtering. Check the local service version and retry.')
          : e instanceof ApiError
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
        <p v-if="chipMode">
          {{ l(
            '先检查微基因等芯片原始文件，再与另一人的全基因组 VCF、BAM / CRAM 或芯片数据核对。无法确认或排除亲子关系。',
            'Review raw chip data, then compare with another chip, a WGS VCF or aligned reads (BAM / CRAM). Cannot establish or exclude parentage.',
          ) }}
        </p>
        <p v-else>
          {{
            l(
              '选择两人比较共有位点，或加入第三人检查遗传一致性。无法确认或排除亲子关系。',
              'Compare sites for two people or add a third to check inheritance. Cannot establish or exclude parentage.',
            )
          }}
        </p>
      </div>
      <span class="spacer" />
      <button id="kin-clear" class="btn" :disabled="loading && !chipMode" @click="clear">
        <Eraser :size="15" />{{ busy || chip?.busy ? l('取消并清空', 'Cancel and clear') : l('清空本页', 'Clear session') }}
      </button>
    </header>
    <div class="kin-modes" role="group" :aria-label="l('选择数据来源，切换会清空本页', 'Data source. Switching clears this session.')">
      <button id="kin-mode-vcf" class="btn" :aria-pressed="!chipMode" @click="chipMode = false">
        <FileText :size="17" />{{ l('VCF 双人或三人', 'Two or three VCFs') }}
      </button>
      <button id="kin-mode-chip" class="btn" :aria-pressed="chipMode" @click="chipMode = true">
        <Cpu :size="17" />{{ l('微基因 / 其他芯片', 'WeGene / other chips') }}
      </button>
      <small class="muted">{{ l('切换模式会清空本页', 'Switching clears this session') }}</small>
    </div>
    <div class="notice">
      <ShieldCheck :size="18" />{{
        l(
          '仅在本机或 NAS 处理。请勿秘密采样。切换文件会重置授权，离开页面会清除报告。',
          'Runs on this device or NAS. No covert sampling. Changing inputs resets consent. Leaving clears the report.',
        )
      }}
    </div>
    <ChipKinship v-if="chipMode" ref="chip" :choices="choices" :references="references" :loading="loading"
      :list-error="listError" @reload="load" />
    <template v-else>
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
          <VcfFilter id="kin-unfiltered" v-model="allowUnfiltered" :panel="modelEnabled"
            :disabled="busy || saving || !selected[0] || !selected[1] || !reference" />
          <label class="check"
            ><input type="checkbox" id="kin-model" v-model="modelEnabled" :disabled="busy || saving || allowUnfiltered" />
            {{ l('选用人群频率库，研究亲权指数', 'Explore parentage indices with a population panel') }}
          </label>
          <template v-if="modelEnabled">
            <div class="notice warn">
              {{
                l(
                  '开启后所有统计仅覆盖预选位点。需要在全部预选位点均有明确分型的 VCF，须保留纯合参考记录。请在查看结果前确定面板。',
                  'Panel mode restricts all statistics to preselected sites. Use VCFs called at every panel site, including homozygous reference calls. Choose a panel before viewing results.',
                )
              }}
            </div>
            <FrequencyLibrary :disabled="busy || saving" @select="selectPanel" />
            <template v-if="fixed">
              <template v-if="permitsLinkage(fixed)">
                <label class="check">
                  <input id="kin-ld" v-model="linked" type="checkbox" :disabled="busy || saving || whole" />
                  {{
                    l(
                      '两位点连锁研究（LD 与重组率，可选）',
                      'Two-locus linkage study (LD and recombination, optional)',
                    )
                  }}
                </label>
                <KinshipLinkage
                  v-if="linked"
                  :key="fixed.full.id"
                  :pair="fixed"
                  :disabled="busy || saving"
                  @change="setLinkage"
                />
                <label class="check">
                  <input type="checkbox" id="kin-joint" v-model="whole" :disabled="busy || saving || linked" />
                  {{
                    l(
                      'GD110 全面板联合模型（一阶近似，与两位点研究二选一）',
                      'GD110 joint model (first-order approximation, alternative to the two-site study)',
                    )
                  }}
                </label>
                <KinshipJoint
                  v-if="whole"
                  :pair="fixed"
                  :key="fixed.full.id"
                  :disabled="busy || saving"
                  @change="setJoint"
                />
              </template>
              <div class="muted small" v-else>
                {{
                  l(
                    '连锁与联合模型仅适用于 GD110 单个人群，合并人群不支持。',
                    'Linkage studies require a single GD110 cohort. Pooled populations are unsupported.',
                  )
                }}
              </div>
            </template>
          </template>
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
          <template v-if="modelEnabled">
            <label class="check"
              ><input type="checkbox" id="kin-population-consent" :disabled="!panel" v-model="populationConsent" />
              {{
                l(
                  '已事先选定位点、核实数据来源和参考版本，确认该人群频率适用于此次研究并获准使用。',
                  'I preselected these sites, checked provenance and assembly, and confirmed this population panel is applicable and authorized for this study.',
                )
              }}
            </label>
            <label class="check"
              ><input type="checkbox" id="kin-model-consent" :disabled="!panel" v-model="modelConsent" />
              {{
                fixed
                  ? l(
                      '同意基础模型仅对预设的 22 个位点按独立假设计算 CPI，另 88 个不计入基础指数。假设随机婚配且替代家长无亲缘关系，未建模突变、分型错误或人群结构。',
                      'I agree to baseline CPI for the 22 fixed markers only, assuming independence, random mating and an unrelated alternative parent. The other 88 are excluded. Mutations, call errors and population structure are unmodeled.',
                    )
                  : multiple
                    ? l(
                        '同意逐位点模型，假设随机婚配且替代家长无亲缘关系。未考虑突变、分型错误和人群分层。只查看单个位点 PI，不合并 CPI。',
                        'I agree to individual-site analysis assuming random mating and an unrelated alternative parent. Mutations, call errors and population structure are unmodeled. No combined CPI.',
                      )
                    : l(
                        '我同意使用简化模型。假设位点独立、随机婚配、替代家长无亲缘关系。未考虑突变、分型错误和人群分层。指数不能作为亲子概率。',
                        'I agree to the simplified model assuming independent markers, random mating and an unrelated alternative parent. Mutation, calling error and population structure are unmodeled. Indices are not parentage probabilities.',
                      )
              }}
            </label>
            <label class="check" v-if="whole && joint?.requiresRegularization">
              <input type="checkbox" id="kin-regularization-consent" v-model="regularizationConsent" />
              {{
                l(
                  '另行同意对内置含零位点对使用收缩近似（k = 1），并比较 k = 0.5 与 2。了解其不确定性，结果不能作为亲子概率或法医结论。',
                  'I separately consent to shrinkage for built-in pairs with zero counts (k = 1), with sensitivity checks at 0.5 and 2. I understand the uncertainty. This provides no parentage probability or forensic conclusion.',
                )
              }}
            </label>
            <label class="check" v-if="whole">
              <input type="checkbox" id="kin-joint-consent" :disabled="!jointAllowed" v-model="jointConsent" />
              {{
                l(
                  '已获授权并核实位点、人群、样本来源和图谱。接受一阶马尔可夫近似、双亲同图谱与染色体间独立假设。联合指数不得与 GD22 或其他指数叠加。',
                  'I verified permission, sites, cohort, sample source and map. I accept a first-order Markov approximation, a shared parental map and independent chromosomes. Never combine this index with GD22 or other indices.',
                )
              }}
            </label>
            <label class="check" v-if="linked">
              <input id="kin-ld-consent" type="checkbox" :disabled="!linkage" v-model="linkConsent" />
              {{
                l(
                  '已获许可并核实相同人群、样本、位点与图谱来源，同意采用双亲相同重组率的简化模型。联合 PI 独立解读。',
                  'I have permission and verified the cohort, sample set, loci and map sources. I accept a shared parental recombination fraction and will interpret joint PI separately.',
                )
              }}
            </label>
          </template>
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
    <div class="notice warn" role="alert" v-if="listError || failure">{{ listError || failure }}</div>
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
      <VcfFilter v-if="report.filtering" :summary="report.filtering" />
      <section v-if="report.model" class="model-card stack" id="kin-index">
        <h3>{{ report.model.title }}</h3>
        <strong>{{ report.model.notes[0] }}</strong>
        <div>{{ report.model.coverage }} · {{ report.model.badge }}</div>
        <div class="counts" v-if="report.model.metrics.length">
          <div v-for="[key, n] in report.model.metrics" :key="key">
            <span>{{ key }}</span
            ><b>{{ n }}</b>
          </div>
        </div>
        <div>{{ report.model.notes[5] }}</div>
        <details>
          <summary>
            {{ l('查看假设、计算方法与频率库指纹', 'Review assumptions, method and panel digest') }}
          </summary>
          <div class="stack small">
            <div v-for="note in report.model.notes.slice(1, 5)" :key="note">{{ note }}</div>
            <code>SHA-256 {{ report.model.sha256 }}</code>
            <code id="kin-subset-hash" v-if="report.model.subsetSha"
              >GD22 SHA-256 {{ report.model.subsetSha }}</code
            >
          </div>
        </details>
        <details v-if="report.model.rows.length">
          <summary>
            {{ l('查看单个位点 PI（敏感，仅本页显示）', 'Inspect per-site PI (sensitive, on screen only)') }}
          </summary>
          <div class="scroll">
            <table class="table num">
              <thead>
                <tr>
                  <th v-for="col in report.model.headers" scope="col" :key="col">{{ col }}</th>
                </tr>
              </thead>
              <tbody>
                <tr v-for="row in report.model.rows" :key="row[0]">
                  <td v-for="(value, i) in row" :key="i">{{ value }}</td>
                </tr>
              </tbody>
            </table>
          </div>
          <small>{{
            l(
              'AF 为人群 ALT 频率。使用未舍入的数值计算指数。',
              'AF is population ALT frequency. Calculations use unrounded values.',
            )
          }}</small>
        </details>
      </section>
      <section class="model-card stack" v-if="report.joint" id="kin-joint-report">
        <h3>{{ report.joint.title }}</h3>
        <strong class="notice warn">{{ report.joint.warning }}</strong>
        <div v-if="report.joint.metrics.length" class="counts">
          <div v-for="[name, value] in report.joint.metrics" :key="name">
            <span>{{ name }}</span
            ><b>{{ value }}</b>
          </div>
        </div>
        <div v-if="report.joint.sensitivity" id="kin-sensitivity" class="stack">
          <h4>{{ report.joint.sensitivity.title }}</h4>
          <div class="counts">
            <div v-for="[name, value] in report.joint.sensitivity.metrics" :key="name">
              <span>{{ name }}</span
              ><b>{{ value }}</b>
            </div>
          </div>
          <div v-for="line in report.joint.sensitivity.notes" :key="line" class="small">{{ line }}</div>
        </div>
        <details v-if="report.joint.contributions.length" id="kin-contributions">
          <summary>{{ report.joint.contributionLabel }}</summary>
          <dl>
            <div v-for="[chrom, value] in report.joint.contributions" :key="chrom">
              <dt>{{ chrom }}</dt>
              <dd>{{ value }}</dd>
            </div>
          </dl>
        </details>
        <div v-for="line in report.joint.notes" :key="line" class="small">{{ line }}</div>
        <details v-if="report.joint.hashes.length">
          <summary>
            {{
              l('相邻位点汇总、遗传图距与图谱压缩包指纹', 'Aggregate, genetic distance and map archive digests')
            }}
          </summary>
          <div class="stack">
            <code v-for="[label, hash] in report.joint.hashes" :key="label">{{ label }} SHA-256 {{ hash }}</code>
          </div>
        </details>
      </section>
      <section class="model-card stack" v-if="report.linkage" id="kin-ld-report">
        <h3>{{ report.linkage.title }}</h3>
        <strong class="notice warn">{{ report.linkage.warning }}</strong>
        <div v-if="report.linkage.metrics.length" class="counts">
          <div v-for="[name, value] in report.linkage.metrics" :key="name">
            <span>{{ name }}</span
            ><b>{{ value }}</b>
          </div>
        </div>
        <div v-for="line in report.linkage.notes" :key="line" class="small">{{ line }}</div>
        <code v-if="report.linkage.sha256">LD SHA-256 {{ report.linkage.sha256 }}</code>
      </section>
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
    </template>
  </div>
</template>

<style scoped>
.kin-modes {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 8px;
}
.kin-modes .btn[aria-pressed="true"] {
  color: var(--primary);
  border-color: var(--primary);
  background: var(--primary-soft);
}
.kin-modes .btn {
  min-height: 40px;
  white-space: normal;
  height: auto;
  max-width: 100%;
}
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
.model-card .scroll {
  max-height: 24rem;
}
.model-card {
  padding: 14px;
  background: var(--card-2);
  border-radius: var(--radius-sm);
  border: 1px solid var(--border);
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
#kin-contributions dl {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(min(100%, 155px), 1fr));
  gap: 6px 14px;
  font-variant-numeric: tabular-nums;
}
#kin-contributions dl div {
  display: flex;
  justify-content: space-between;
  border-bottom: 1px solid var(--border);
  padding: 6px 0;
}
#kin-contributions dd {
  font-weight: 600;
  margin: 0;
}
#kin-joint-report .counts {
  grid-template-columns: repeat(auto-fit, minmax(min(100%, 276px), 1fr));
}
#kin-joint-report .counts b {
  font-size: 18px;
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
