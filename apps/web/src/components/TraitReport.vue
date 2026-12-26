<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { ref, onBeforeUnmount, onMounted } from 'vue'
import { useI18n } from 'vue-i18n'
import { api } from '../api/client'
import { summarize, type TraitResult, type Report } from './TraitSummary'
import { topics } from '../views/TraitsLibrary'
const { locale } = useI18n()
const l = (a: string, b: string) => (locale.value === 'en' ? b : a)
const profiles = ref<{ alias: string; id: string; active: boolean }[]>([])
const id = ref(''),
  consent = ref(false),
  busy = ref(false),
  error = ref(false),
  loading = ref(true)
const summary = ref<Report>()
let controller: AbortController | undefined
function reset() {
  controller?.abort()
  controller = undefined
  summary.value = undefined
  consent.value = false
  busy.value = false
  error.value = false
}
function clear() {
  reset()
  profiles.value = []
  id.value = ''
  loading.value = false
}
async function load() {
  const control = (controller = new AbortController())
  loading.value = true
  try {
    const values = await api.post<typeof profiles.value>('/api/v1/profiles', { action: 'list' }, control.signal)
    if (!control.signal.aborted) profiles.value = values.filter((x) => x.active)
  } catch {
    if (!control.signal.aborted) error.value = true
  } finally {
    if (!control.signal.aborted) loading.value = false
  }
}
onMounted(() => {
  window.addEventListener('pagehide', clear)
  void load()
})
onBeforeUnmount(() => {
  window.removeEventListener('pagehide', clear)
  clear()
})
async function save() {
  if (!id.value || !consent.value || busy.value) return
  const control = (controller = new AbortController())
  const en = locale.value === 'en'
  busy.value = true
  error.value = false
  summary.value = undefined
  try {
    const batch = await api.post<TraitResult[]>(
      '/api/v1/profiles',
      { action: 'trait_report', extended: true, polygenic: true, id: id.value, consent: true, predict: true },
      control.signal,
    )
    if (control.signal.aborted) return
    const r = summarize(batch, en)
    const { traitPdf } = await import('./TraitPdf')
    if (control.signal.aborted) return
    const file = await traitPdf(r)
    if (control.signal.aborted) return
    const url = URL.createObjectURL(file)
    try {
      const a = document.createElement('a')
      a.href = url
      a.download = 'GenomeDock-traits.pdf'
      a.click()
      summary.value = r
    } finally {
      window.setTimeout(() => URL.revokeObjectURL(url), 30000)
    }
  } catch {
    if (!control.signal.aborted) error.value = true
  } finally {
    if (!control.signal.aborted) busy.value = false
  }
}
</script>
<template>
  <section class="card stack" id="trait-report-panel">
    <h2>{{ l('九项综合报告', 'Nine-trait report') }}</h2>
    <div class="muted">{{ topics.map((t) => l(...t.label)).join(' · ') }}</div>
    <p>
      {{
        l(
          '使用一个档案重新核对 24 个不同位点，生成三页 PDF。包含研究估计、质量概览与出处，省略档案名、路径和原始分型。缺失项保留为未知。',
          'Review 24 distinct markers in one profile. The three-page PDF includes research estimates, quality and sources. Missing values remain unknown. No profile alias, paths or raw genotypes.',
        )
      }}
    </p>
    <div v-if="loading">{{ l('正在读取授权档案…', 'Loading active profiles…') }}</div>
    <template v-else-if="profiles.length">
      <div class="row wrap">
        <select
          id="report-profile"
          class="select"
          :aria-label="l('报告档案', 'Report profile')"
          v-model="id"
          autocomplete="off"
          @change="reset"
        >
          <option value="">{{ l('选择已授权档案', 'Choose an authorized profile') }}</option>
          <option v-for="x in profiles" :key="x.id" :value="x.id">{{ x.alias }}</option>
        </select>
        <button type="button" class="btn primary" id="report-save" :disabled="busy || !consent || !id" @click="save">
          {{
            busy
              ? l('核对位点并生成报告…', 'Checking calls and preparing…')
              : l('生成并下载 PDF', 'Generate and download PDF')
          }}
        </button>
        <button v-if="busy" class="btn" @click="reset">{{ l('取消并清空', 'Cancel and clear') }}</button>
      </div>
      <label class="notice"
        ><input id="report-consent" type="checkbox" v-model="consent" :disabled="!id" @change="!consent && reset()" />
        {{
          l(
            '我已获准分析这九项特征（含身高四位点和肤色三位点评分）并导出敏感报告。了解结果只供研究，不能用于医疗或身份判断。关闭页面不会删除下载的副本。',
            'I have permission to analyze all nine traits (including four-site height and three-site pigmentation scores) and export this sensitive report for research only. No medical or identity determinations. Downloaded copies persist after closing.',
          )
        }}</label
      >
    </template>
    <div v-else-if="!error">
      {{ l('没有已授权档案。', 'No authorized profiles.') }}
      <router-link to="/profiles">{{ l('管理档案', 'Manage profiles') }}</router-link>
    </div>
    <p role="alert" v-if="error">
      {{
        l(
          '无法生成完整报告。请检查授权、参考、VCF 和本地服务后重试。',
          'Cannot complete the report. Check permission, reference, VCF and local service.',
        )
      }}
    </p>
    <div v-if="summary" role="status" class="stack">
      <b
        >{{ l('已生成 PDF', 'PDF generated') }} · {{ summary.assembly }} · {{ summary.usable }} /
        {{ summary.expected }} {{ l('个位点可用', 'usable sites') }}</b
      >
      <div class="summaries">
        <article v-for="c in summary.cards" :key="c.title">
          <div class="small muted">{{ c.title }} · {{ c.called }} / {{ c.expected }}</div>
          <b>{{ c.summary }}</b>
          <p>{{ c.detail }}</p>
          <small>{{ c.source }}</small>
        </article>
      </div>
    </div>
  </section>
</template>
<style scoped>
select {
  max-width: 100%;
}
h2,
p {
  margin: 0;
}
h2 {
  font-size: 18px;
}
.summaries {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(min(100%, 300px), 1fr));
  gap: 14px;
}
article {
  background: var(--card-2);
  padding: 16px;
  border: 1px solid var(--border);
  border-radius: 12px;
  min-width: 0;
  font-size: 14px;
}
article b {
  display: block;
  color: var(--primary);
  font-size: 17px;
  margin: 6px 0;
}
article p {
  white-space: pre-line;
}
article small {
  display: block;
  color: var(--text-2);
  margin-top: 8px;
}
</style>
