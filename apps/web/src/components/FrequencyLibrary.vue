<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { api, ApiError } from '../api/client'
import { isPooled, samplingLabel } from './FrequencyLabels'
import {
  fixedPair,
  isGd110,
  type FixedPair,
  sharesChromosome,
  parsePanel,
  template,
  type Panel,
  type PanelInput,
} from './KinshipModel'

defineProps<{ disabled: boolean }>()
const emit = defineEmits<{ select: [panel: Panel | undefined, pair?: FixedPair] }>()
const { locale } = useI18n()
const l = (zh: string, en: string) => (locale.value === 'en' ? en : zh)
const panels = ref<Panel[]>([])
const selected = ref('')
const current = computed(() => panels.value.find((p) => p.id === selected.value))
const build = ref(''),
  version = ref(''),
  group = ref('')
const versions = computed(() => [...new Set(panels.value.filter((p) => p.builtin).map((p) => p.release))].sort())
function panelGroup(p: Panel) {
  return !p.builtin ? 'custom' : isPooled(p.population) ? 'pooled' : 'cohort'
}
const filtered = computed(() =>
  panels.value.filter(
    (p) =>
      (!build.value || p.assembly === build.value) &&
      (!version.value || (p.builtin && p.release === version.value)) &&
      (!group.value || panelGroup(p) === group.value),
  ),
)
function resetFilters() {
  build.value = ''
  version.value = ''
  group.value = ''
  choose('')
}
const sampleSize = computed(() => {
  const n = current.value?.markers.map((m) => m.an / 2) ?? []
  const min = Math.min(...n),
    max = Math.max(...n)
  return min === max ? String(min) : min + '–' + max
})
const uploading = ref(false),
  busy = ref(false),
  removing = ref(false),
  licensed = ref(false)
const candidate = ref<PanelInput>()
const error = ref('')
const route = '/api/v1/frequencies'
const imported = ref(false)
function choose(id: string) {
  removing.value = false
  imported.value = false
  selected.value = id
  if (id) {
    uploading.value = false
    candidate.value = undefined
    licensed.value = false
  }
  error.value = ''
  try {
    const p = current.value
    emit('select', p, p ? fixedPair(p, panels.value) : undefined)
  } catch {
    selected.value = ''
    emit('select', undefined)
    error.value = l(
      '无法核对同版本、同人群的内置 GD22 子集。请刷新频率库。',
      'Cannot verify the matching built-in GD22 subset. Refresh the panel list.',
    )
  }
}
async function change(action: 'import' | 'list' | 'delete') {
  const panel = candidate.value
  const target = current.value
  if (
    busy.value ||
    (action === 'import' && (!panel || !licensed.value)) ||
    (action === 'delete' && (!target || target.builtin || !removing.value))
  )
    return
  busy.value = true
  error.value = ''
  choose('')
  try {
    if (action === 'list') {
      panels.value = await api.post<Panel[]>(route, { action })
    } else if (action === 'import') {
      const result = await api.post<Panel>(route, { action, panel, licensed: true })
      panels.value = [...panels.value.filter((p) => p.id !== result.id), result]
      candidate.value = undefined
      licensed.value = false
      uploading.value = false
      resetFilters()
      imported.value = true
    } else {
      await api.post(route, { action, id: target!.id })
      panels.value = panels.value.filter((p) => p.id !== target!.id)
    }
  } catch (e) {
    error.value =
      e instanceof ApiError
        ? l(e.body.message_zh, e.body.message_en)
        : l('频率库操作失败，请检查本地服务。', 'Panel request failed. Check your local service.')
  } finally {
    busy.value = false
  }
}
onMounted(() => change('list'))
async function pick(e: Event) {
  const el = e.target as HTMLInputElement
  const file = el.files?.[0]
  el.value = ''
  candidate.value = undefined
  licensed.value = false
  error.value = ''
  if (!file) return
  busy.value = true
  choose('')
  try {
    if (file.size > 65536 || !file.name.toLowerCase().endsWith('.json')) throw new Error()
    candidate.value = parsePanel(await file.text())
  } catch {
    error.value = l(
      '请选择符合模板的汇总频率 JSON（最大 64 KiB），请勿导入样本文件。',
      'Select an aggregate frequency JSON matching the template (64 KiB maximum). Do not import sample files.',
    )
  } finally {
    busy.value = false
  }
}
function toggleImport() {
  uploading.value = !uploading.value
  candidate.value = undefined
  licensed.value = false
  error.value = ''
  choose('')
}
function sample() {
  const a = document.createElement('a')
  a.href = URL.createObjectURL(new Blob([JSON.stringify(template, null, 2)], { type: 'application/json' }))
  a.download = 'GenomeDock-synthetic-panel.json'
  try {
    a.click()
  } finally {
    setTimeout(() => URL.revokeObjectURL(a.href), 1000)
  }
}
</script>

<template>
  <fieldset class="stack library" :disabled="busy || disabled" :aria-busy="busy">
    <legend>{{ l('本地人群频率库', 'Local population frequencies') }}</legend>
    <small class="muted">{{
      l(
        'GD110 需全部通过质控，只有预设的 GD22 子集参与 CPI，另外 88 个位点不累计。',
        'GD110 requires all sites to pass quality checks. Only the fixed GD22 subset enters CPI. The other 88 sites are excluded.',
      )
    }}</small>
    <div class="filters">
      <label class="field"
        >{{ l('参考版本', 'Assembly') }}
        <select class="select" id="kin-build-filter" v-model="build" @change="choose('')">
          <option value="">{{ l('全部', 'All') }}</option>
          <option>GRCh37</option>
          <option>GRCh38</option>
          <option value="sandbox">{{ l('合成练习', 'Synthetic') }}</option>
        </select>
      </label>
      <label class="field"
        >{{ l('内置版本', 'Built-in release') }}
        <select class="select" id="kin-version-filter" v-model="version" @change="choose('')">
          <option value="">{{ l('不限版本', 'Any version') }}</option>
          <option v-for="v in versions" :key="v" :value="v">{{ v.replace('1000G Phase 3 · ', '') }}</option>
        </select>
      </label>
      <label class="field"
        >{{ l('样本范围', 'Cohort type') }}
        <select class="select" id="kin-group-filter" v-model="group" @change="choose('')">
          <option value="">{{ l('全部', 'All') }}</option>
          <option value="cohort">{{ l('单个人群', 'Single cohort') }}</option>
          <option value="pooled">{{ l('人群超组', 'Superpopulation') }}</option>
          <option value="custom">{{ l('本地导入', 'Imported') }}</option>
        </select>
      </label>
    </div>
    <div role="status" class="row wrap small" v-if="imported">
      {{ l('已保存。请手动选择要使用的频率库。', 'Saved. Select a panel explicitly to use it.') }}
    </div>
    <div class="row wrap small" v-if="!busy && !filtered.length">
      {{ l('没有匹配项。', 'No matching panels.') }}
      <button v-if="build || version || group" class="btn sm" @click="resetFilters">
        {{ l('重置筛选', 'Reset filters') }}
      </button>
    </div>
    <label class="field"
      >{{ l('选择人群与位点组合', 'Select a population panel') }} · {{ filtered.length }}
      <select
        id="kin-panel"
        class="select"
        :value="selected"
        @change="choose(($event.target as HTMLSelectElement).value)"
      >
        <option value="">
          {{ l('请选择与参考及人群匹配的频率库', 'Choose a matching build and population') }}
        </option>
        <option v-for="p in filtered" :key="p.id" :value="p.id">
          {{ p.assembly }} · {{ p.builtin ? samplingLabel(p.population, locale === 'en') : p.population }} ·
          {{ p.release }} · {{ p.sha256.slice(0, 8) }}
        </option>
      </select>
    </label>
    <template v-if="current">
      <div id="kin-subset-info" v-if="isGd110(current)" class="notice">
        {{
          l(
            '采用同一参考版本和人群的内置 GD22，每条常染色体一个标记。其余位点可能连锁，不能累乘 110 个 PI。',
            'The built-in GD22 uses the same build and cohort, with one marker per autosome. Other sites may be linked. Never combine all 110 PIs.',
          )
        }}
      </div>
      <div v-else-if="sharesChromosome(current)" class="notice">
        {{
          l(
            '同一染色体含多个标记，独立性未经验证。只显示单个位点 PI，不合并 CPI。',
            'Multiple markers share a chromosome. Independence is unverified. Only individual PI values are available. No CPI.',
          )
        }}
      </div>
      <div v-if="current.builtin && isPooled(current.population)" class="notice warn">
        {{
          l(
            '人群超组合并多个采样群体，可能掩盖群体间频率差异。不能据此判断个人祖源。',
            'Superpopulations pool multiple cohorts and can obscure frequency differences. They cannot identify a person’s ancestry.',
          )
        }}
      </div>
      <div v-if="current.builtin" class="small">
        <b>{{ samplingLabel(current.population, locale === 'en') }}</b> · {{ sampleSize }}
        {{ l('人 / 位点', 'participants per marker') }}
        <p>
          {{
            l(
              '1000 Genomes 第三阶段样本人群。两种参考版本共用同一批计数。不能按住址或国籍直接选定人群。没有适用的资料时，请关闭指数计算。',
              'Phase 3 sampling cohorts share counts across builds. Residence or nationality does not establish applicability. Disable indices if no panel is appropriate.',
            )
          }}
        </p>
      </div>
      <div class="small">
        {{ current.source }} · {{ current.markers.length }} {{ l('个位点', 'markers') }} ·
        {{
          current.builtin ? l('内置', 'Built-in') : l('本地导入，来源未核实', 'Local import, source unverified')
        }}
      </div>
      <div v-if="current.assembly === 'sandbox'" class="notice warn">
        {{
          l(
            '合成练习库只能搭配合成参考，不能用于真实样本。',
            'Synthetic exercises only. Use a synthetic reference and samples.',
          )
        }}
      </div>
      <details>
        <summary>{{ l('核对来源与频率', 'Review source and frequencies') }}</summary>
        <div class="small stack">
          <div>{{ current.assembly }} · {{ current.population }} · {{ current.release }}</div>
          <code>SHA-256 {{ current.sha256 }}</code>
          <div class="scroll">
            <table class="table num">
              <thead>
                <tr>
                  <th>rsID</th>
                  <th>{{ l('位置', 'Locus') }}</th>
                  <th>REF → ALT</th>
                  <th>AC / AN</th>
                  <th>AF</th>
                </tr>
              </thead>
              <tbody>
                <tr v-for="m in current.markers" :key="m.rsid">
                  <td>{{ m.rsid }}</td>
                  <td>{{ m.chromosome }}:{{ m.pos }}</td>
                  <td>{{ m.reference }} → {{ m.alt }}</td>
                  <td>{{ m.ac }} / {{ m.an }}</td>
                  <td>{{ (m.ac / m.an).toPrecision(5) }}</td>
                </tr>
              </tbody>
            </table>
          </div>
        </div>
      </details>
      <div class="row wrap" v-if="!current.builtin">
        <button id="kin-remove" class="btn sm" v-if="!removing" @click="removing = true">
          {{ l('删除此频率库', 'Delete panel') }}
        </button>
        <template v-else>
          <span>{{ l('从本地数据库删除该组合？', 'Delete this panel from the local database?') }}</span>
          <button class="btn sm" @click="removing = false">{{ l('取消', 'Cancel') }}</button>
          <button id="kin-remove-confirm" class="btn sm" @click="change('delete')">
            {{ l('确认删除', 'Confirm deletion') }}
          </button>
        </template>
      </div>
    </template>
    <div class="row wrap">
      <button id="kin-add" class="btn sm" @click="toggleImport">
        {{ uploading ? l('关闭导入', 'Close import') : l('导入频率库', 'Import panel') }}
      </button>
      <button class="btn sm" @click="change('list')">{{ l('刷新列表', 'Refresh') }}</button>
      <button class="btn sm" @click="sample">{{ l('下载合成模板', 'Get template') }}</button>
    </div>
    <div v-if="uploading" class="stack small">
      <div>
        {{
          l(
            '只导入有权使用的汇总数据。每条常染色体最多一个预选的双等位 SNP，位置从 1 开始。AC 为 ALT 计数，AN 为总等位基因数。',
            'Import authorized aggregate data only. One preselected biallelic SNP per autosome at most, 1-based positions. AC counts ALT alleles, AN counts all alleles.',
          )
        }}
      </div>
      <label class="field"
        >{{ l('本地汇总 JSON，不含个人信息', 'Local aggregate JSON without personal data') }}
        <input id="kin-import-file" type="file" accept=".json" @change="pick" />
      </label>
      <template v-if="candidate">
        <div>
          {{ candidate.assembly }} · {{ candidate.population }} · {{ candidate.release }} ·
          {{ candidate.source }} · {{ candidate.markers.length }} {{ l('个位点', 'markers') }}
        </div>
        <label class="row"
          ><input type="checkbox" id="kin-licensed" v-model="licensed" />{{
            l(
              '已核对来源、许可和数据内容，允许保存至本机或 NAS。',
              'I verified provenance, license and contents and authorize storage on this device or NAS.',
            )
          }}</label
        >
        <button id="kin-import" class="btn sm" :disabled="!licensed" @click="change('import')">
          {{ l('确认导入', 'Confirm import') }}
        </button>
      </template>
    </div>
    <div role="alert" v-if="error" class="notice warn">{{ error }}</div>
  </fieldset>
</template>

<style scoped>
.library {
  border: 1px solid var(--border);
  border-radius: var(--radius-sm);
  padding: 12px;
  margin: 0;
  min-width: 0;
  background: var(--card-2);
}
legend {
  font-weight: 600;
}
.filters {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(min(100%, 145px), 1fr));
  gap: 8px;
}
.field {
  display: grid;
  gap: 5px;
  min-width: 0;
}
select,
input[type='file'] {
  min-width: 0;
  max-width: 100%;
}
input {
  accent-color: var(--primary);
}
summary {
  cursor: pointer;
  color: var(--primary);
}
.scroll {
  overflow: auto;
  max-height: 22rem;
}
td,
th {
  white-space: nowrap;
}
</style>
