<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'
import type { Job } from '../api/types'
const props = defineProps<{ job: Job }>()
const { locale } = useI18n()
const l = (zh:string,en:string) => locale.value === 'en' ? en : zh
const fmt = (v: unknown, unit = '') => typeof v === 'number' && Number.isFinite(v)
  ? (unit === '%' ? v * 100 : v).toLocaleString(locale.value, { maximumFractionDigits: 3 }) + unit : '—'
const metrics = computed(() => {
  const j = props.job, r = j.result
  if (j.state !== 'completed' || !r) return []
  if (j.kind === 'coverage' || r.tool_id === 'mosdepth_depth') return [
    [l('平均测序深度','Mean depth'), fmt(r.mean_depth ?? r.parsed?.total?.mean,'×')],
    [l('统计长度','Bases assessed'), fmt(r.total_length ?? r.parsed?.total?.length)]]
  if (j.kind === 'vcf_stats') return [
    [l('样本','Samples'),fmt(r.counts?.['number of samples'])],
    [l('变异记录','Records'),fmt(r.counts?.['number of records'])],
    [l('单碱基变化','SNPs'),fmt(r.counts?.['number of SNPs'])],
    [l('插入或缺失','Indels'),fmt(r.counts?.['number of indels'])],
    [l('基因型缺失率','Missing genotypes'),fmt(r.missing_fraction,'%')]]
  if (r.tool_id === 'fastp_qc') {
    const s = r.parsed?.summary
    return [[l('输入读段','Input reads'),fmt(s?.before_filtering?.total_reads)],
      [l('保留读段','Retained reads'),fmt(s?.after_filtering?.total_reads)],
      [l('过滤后 Q30 碱基比例','Q30 after filtering'),fmt(s?.after_filtering?.q30_rate,'%')]]
  }
  if (r.tool_id === 'seqkit_stats') {
    const row = r.parsed?.rows?.[0]
    return [[l('序列数','Sequences'),fmt(row?.num_seqs)],[l('总碱基数','Bases'),fmt(row?.sum_len)]]
  }
  return []
})
function exportSummary() {
  const j = props.job
  const tool = j.result?.tool_id || (j.kind === 'vcf_stats' ? 'bcftools' : 'samtools')
  const version = j.result?.engine_version ?? j.tool_versions?.[tool]?.version ?? null
  const payload = { kind: j.kind, tool, version, finished: j.finished_at, metrics: Object.fromEntries(metrics.value) }
  const a = document.createElement('a')
  a.download = 'GenomeDock-QC.json'
  a.href = URL.createObjectURL(new Blob([JSON.stringify(payload,null,2)],{type:'application/json'}))
  a.click()
  setTimeout(()=>URL.revokeObjectURL(a.href), 1000)
}
</script>
<template>
  <section v-if="metrics.length" class="card stack" style="padding:16px">
    <b>{{ l('数据质量概览','Data quality') }}</b>
    <div v-for="[label,value] in metrics" :key="label" class="row small"><span>{{ label }}</span><span class="spacer"/><b class="num">{{ value }}</b></div>
    <small class="muted">{{ l('— 表示没有可用结果。平均值不能说明每个位点都可靠，缺失不代表正常。','A dash means unavailable. Averages cannot establish reliability at each site. Missing data is inconclusive.') }}</small>
    <button class="btn sm" @click="exportSummary">{{ l('导出指标摘要 · 不含样本名','Export metrics · No sample names') }}</button>
  </section>
</template>
