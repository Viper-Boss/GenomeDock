<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { computed, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { ChartColumn, Download, Search } from 'lucide-vue-next'
import ChromosomeMap from './ChromosomeMap.vue'
import ObservedDepth from './ObservedDepth.vue'
import type { Job, FileRecord } from '../api/types'
import { bins as labels, report, html } from './qcExport'
import { summarize, type Coverage } from './genomeSummary'

const props = defineProps<{ jobs: Job[]; file: string; reference: string; vcfs: FileRecord[] }>()
defineEmits<{ browse: [name: string, bounds?: [number, number]] }>()
const { locale } = useI18n()
const l = (zh: string, en: string) => (locale.value === 'en' ? en : zh)
const summary = computed(() => summarize(props.jobs))
const query = ref('')
const num = (v: number | null) => (v == null ? '—' : v.toLocaleString(locale.value, { maximumFractionDigits: 2 }))
const pct = (v: number | null) => (v == null ? '—' : num(v) + '%')
const rows = computed(
  () => summary.value?.rows.filter((r) => r.name.toLowerCase().includes(query.value.toLowerCase())) ?? [],
)
const max = computed(
  () => summary.value?.rows.reduce((n: number, r: Coverage) => Math.max(n, r.mean_depth), 1) ?? 1,
)
const exporting = ref(false),
  failure = ref(false)
async function download(format: 'pdf' | 'html') {
  if (!summary.value || exporting.value) return
  failure.value = false
  exporting.value = true
  try {
    const data = report(summary.value, locale.value === 'en')
    const blob =
      format === 'pdf'
        ? await (await import('./qcPdf')).pdf(data)
        : new Blob([html(data)], { type: 'text/html;charset=utf-8' })
    saveFile(blob, format)
  } catch {
    failure.value = true
  } finally {
    exporting.value = false
  }
}
function save() {
  const s = summary.value
  if (!s) return
  // Names of custom contigs can contain identifiers. Export ordinals instead.
  const data = {
    ...s,
    rows: s.rows.map((r, index) => ({
      ordinal: index + 1,
      length: r.end,
      covered: r.cov_bases,
      depth: r.mean_depth,
      coverage_percent: r.coverage_pct,
    })),
    depth_bins: labels,
  }
  saveFile(new Blob([JSON.stringify(data, null, 2)], { type: 'application/json' }), 'json')
}
function saveFile(blob: Blob, format: string) {
  const a = document.createElement('a')
  a.href = URL.createObjectURL(blob)
  a.download = 'GenomeDock-WGS-QC.' + format
  a.click()
  setTimeout(() => URL.revokeObjectURL(a.href), 1000)
}
</script>
<template>
  <section class="card report stack" v-if="summary">
    <div class="row wrap">
      <ChartColumn class="icon" :size="20" /><strong>{{ l('全基因组综合质控', 'Whole-genome QC') }}</strong>
      <span class="tag ok">{{ l('结构检查通过', 'Quickcheck passed') }}</span
      ><span class="spacer" />
      <button class="btn sm" @click="save"><Download :size="14" />{{ l('导出摘要', 'Export JSON') }}</button>
    </div>
    <div class="row wrap small">
      <button
        class="btn sm"
        v-for="ext in ['pdf', 'html'] as const"
        :key="ext"
        :disabled="exporting"
        @click="download(ext)"
      >
        <Download :size="14" />{{ l('导出 ', 'Export ') + ext.toUpperCase() }}
      </button>
      <span class="muted">{{
        l(
          '仅在本地生成，序列以编号代替，最多列出前 200 条。',
          'Generated locally with sequence numbers. First 200 rows included.',
        )
      }}</span>
      <span role="alert" v-if="failure">{{ l('导出失败，请重试。', 'Export failed. Please retry.') }}</span>
    </div>
    <div class="kpis">
      <div>
        <small>{{ l('平均深度', 'Mean depth') }}</small
        ><b>{{ num(summary.depth) }}×</b>
      </div>
      <div>
        <small>{{ l('覆盖广度 ≥1×', 'Breadth ≥1×') }}</small
        ><b>{{ pct(summary.breadth_percent) }}</b>
      </div>
      <div>
        <small>{{ l('主读段比对率', 'Primary mapped') }}</small
        ><b>{{ pct(summary.mapped_percent) }}</b>
      </div>
      <div>
        <small>{{ l('主读段重复标记率', 'Marked duplicates') }}</small
        ><b>{{ pct(summary.duplicate_percent) }}</b>
      </div>
    </div>
    <div class="small muted">
      {{ l('所有头部序列按长度加权', 'Length-weighted across all header sequences') }} ·
      {{ num(summary.bases) }} bp · {{ num(summary.primary) }} {{ l('条主读段', 'primary reads') }} ·
      {{ l('平均读长', 'Mean length') }} {{ num(summary.length) }} bp ·
      {{ l('平均碱基质量', 'Mean base quality') }} {{ num(summary.quality) }}
    </div>
    <div class="small muted" data-test="depth-basis">
      {{
        l(
          '平均深度除以参考全长，包括 N 区、未覆盖位置，以及女性样本的 Y 染色体，因此会低于常说的“30×”。只算已覆盖位置时为 ',
          'Mean depth is divided by the full reference length, including N runs, uncovered positions and chromosome Y in female samples, so it reads lower than a nominal 30×. Over covered positions only: ',
        )
      }}{{ summary.covered_depth === null ? '—' : num(summary.covered_depth) + '×' }}
    </div>
    <div class="small notice" v-if="summary.duplicate_percent === 0 || summary.duplicate_percent === null">
      {{
        l(
          '未检测到重复标记或缺少统计。请确认已标记重复，不能据此认定没有重复。',
          'No duplicate flags or counts available. Check that duplicates were marked.',
        )
      }}
    </div>
    <ChromosomeMap
      :rows="summary.rows"
      :file="file"
      :reference="reference"
      :vcfs="vcfs"
      @open="(chr, bounds) => $emit('browse', chr, bounds)"
    />
    <div class="split">
      <ObservedDepth :histogram="summary.histogram" :same-reads="summary.same_reads" />
      <section>
        <div class="row wrap">
          <h3>{{ l('染色体覆盖', 'Sequence coverage') }}</h3>
          <span class="spacer" />
          <label class="row"
            ><Search :size="15" /><input
              class="input"
              v-model="query"
              :aria-label="l('筛选染色体', 'Filter sequences')"
              placeholder="chr…"
          /></label>
        </div>
        <div class="scroll">
          <button
            class="bar"
            type="button"
            v-for="r in rows"
            :key="r.name"
            :disabled="!file"
            @click="$emit('browse', r.name)"
            :title="r.name + ' · ' + l('浏览区间', 'Explore region')"
          >
            <span>{{ r.name }}</span>
            <div class="rail"><div :style="{ width: (r.mean_depth * 100) / max + '%' }" /></div>
            <b>{{ num(r.mean_depth) }}×</b><span>{{ pct(r.coverage_pct) }}</span>
          </button>
          <small v-if="!rows.length">{{ l('无匹配序列', 'No matches') }}</small>
        </div>
        <p class="muted small">
          {{
            l(
              '条形代表平均深度，百分比为覆盖广度。点选序列可浏览区间。',
              'Bars show depth, percentages show breadth. Select a sequence to browse.',
            )
          }}
        </p>
      </section>
    </div>
    <small class="muted"
      >samtools {{ summary.samtools ?? '—' }} ·
      {{
        l(
          '比对率和重复标记率来自 Flagstat，包含全部主读段。平均读长和碱基质量不计重复读段（旧版结果除外）。结构检查不保证文件完整，平均深度不代表每个位点都可靠。',
          'Mapping and duplicate rates come from Flagstat and include all primary reads. Mean length and base quality exclude duplicates, except in older results. Quickcheck cannot prove integrity. Mean depth cannot establish reliability at each site.',
        )
      }}</small
    >
  </section>
  <p class="notice" v-else>
    {{ l('缺少同一次分析的完整结果，无法合成报告。', 'Complete results for one analysis are required.') }}
  </p>
</template>
<style scoped>
.report {
  font-variant-numeric: tabular-nums;
}
.icon {
  color: var(--primary);
}
.kpis,
.split {
  display: grid;
  gap: 14px;
  grid-template-columns: repeat(4, minmax(0, 1fr));
}
.kpis > div {
  background: var(--bg);
  padding: 14px;
  border-radius: 12px;
}
.kpis small {
  color: var(--text-2);
}
.kpis b {
  display: block;
  font-size: clamp(18px, 2vw, 28px);
  letter-spacing: -0.03em;
}
.split {
  grid-template-columns: minmax(0, 1fr) minmax(0, 1.3fr);
  gap: 28px;
}
h3 {
  font-size: 14px;
  margin: 8px 0;
}
button.bar {
  display: grid;
  align-items: center;
  gap: 10px;
  font-size: 13px;
  padding: 6px 0;
  width: 100%;
  border: 0;
  background: none;
  color: inherit;
  cursor: pointer;
  grid-template-columns: minmax(55px, 1fr) minmax(32px, 2fr) auto auto;
}
.bar span {
  overflow: hidden;
  text-overflow: ellipsis;
  text-align: left;
  white-space: nowrap;
}
button.bar:hover:not(:disabled) {
  color: var(--primary);
}
button.bar:disabled { cursor: default; }
.scroll {
  max-height: 235px;
  overflow: auto;
}
.rail {
  background: var(--border);
  height: 9px;
  border-radius: 6px;
  overflow: hidden;
}
.rail div {
  height: 100%;
  background: #16aa91;
  border-radius: 6px;
}
input.input {
  width: 90px;
  height: 30px;
}
@media (max-width: 940px) {
  .kpis {
    grid-template-columns: 1fr 1fr;
  }
  .split {
    grid-template-columns: minmax(0, 1fr);
    gap: 6px;
  }
}
@media (max-width: 520px) {
  .kpis {
    gap: 8px;
  }
  .kpis > div {
    padding: 9px;
  }
  button.bar {
    gap: 6px;
    grid-template-columns: minmax(36px, 1fr) minmax(10px, 1fr) auto auto;
  }
}
</style>
