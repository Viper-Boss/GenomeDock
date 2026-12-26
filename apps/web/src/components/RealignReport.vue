<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'
import { Download } from 'lucide-vue-next'

type Counts = { primary:number; mapped:number; unmapped:number; paired:number; proper:number; singletons:number; supplementary:number }
interface Result {
  quality:{before:Counts; after:Counts}
  resources:{threads:number; batch_mb:number; sort_mib:number; estimated_mib:number}
  source_build_hint?:string
  target_build_hint?:string
}
const props = defineProps<{result:Result}>()
const { locale } = useI18n()
const l = (zh:string,en:string) => locale.value === 'en' ? en : zh
const before = computed(() => props.result.quality.before)
const after = computed(() => props.result.quality.after)
const plan = computed(() => props.result.resources)
const percent = (n:number,total:number) => total > 0 ? n * 100 / total : null
const rate = (c:Counts) => percent(c.mapped,c.primary)
const text = (n:number|null,pct=false) => n === null ? '—' : pct ? n.toFixed(2)+'%' : n.toLocaleString(locale.value)
const change = computed(() => {
  const a=rate(before.value), b=rate(after.value)
  return a===null || b===null ? null : b-a
})
const rows = computed(() => {
  const a=before.value,b=after.value
  return [
    [l('主读段','Primary reads'),text(a.primary),text(b.primary)],
    [l('已比对','Mapped'),text(a.mapped),text(b.mapped)],
    [l('未比对','Unmapped'),text(a.unmapped),text(b.unmapped)],
    [l('正确配对率','Properly paired'),text(percent(a.proper,a.paired),true),text(percent(b.proper,b.paired),true)],
    [l('仅一端比对','Singletons'),text(a.paired ? a.singletons : null),text(b.paired ? b.singletons : null)],
    [l('补充比对','Supplementary'),text(a.supplementary),text(b.supplementary)],
  ]
})
function exportReport(){
  // Deliberately omit file IDs, hashes, paths, sample names and command lines.
  const counts = (q:Counts) => ({
    primary:q.primary,mapped:q.mapped,unmapped:q.unmapped,paired:q.paired,proper:q.proper,
    singletons:q.singletons,supplementary:q.supplementary,mapped_percent:rate(q),
    properly_paired_percent:percent(q.proper,q.paired),
  })
  const data={schema:'genomedock-realign-qc-v1',method:'samtools flagstat',before:counts(before.value),
    after:counts(after.value),mapped_change_percentage_points:change.value}
  const link=document.createElement('a')
  link.href=URL.createObjectURL(new Blob([JSON.stringify(data,null,2)],{type:'application/json'}))
  link.download='realignment-qc.json'
  link.click()
  setTimeout(()=>URL.revokeObjectURL(link.href),1000)
}
</script>

<template>
  <section class="comparison stack small" aria-labelledby="realign-summary">
    <div class="row wrap">
      <h3 id="realign-summary">{{ l('重新比对质量对比','Realignment quality') }}</h3>
      <span class="spacer" />
      <button class="btn sm" @click="exportReport"><Download :size="14" />{{ l('导出汇总','Export summary') }}</button>
    </div>
    <div class="rates">
      <div v-for="(v,i) in [before,after]" :key="i">
        <div class="muted">{{ i===0 ? l('原比对率','Before') : l('新比对率','After') }}</div>
        <b>{{ text(rate(v),true) }}</b>
        <div class="track" aria-hidden="true"><div :style="{width:(rate(v) ?? 0)+'%'}" /></div>
      </div>
    </div>
    <div class="delta" v-if="change!==null">
      {{ l('比对率变化','Mapping change') }}
      <b>{{ change>0 ? '+' : '' }}{{ change.toFixed(2) }} {{ l('个百分点','pp') }}</b>
    </div>
    <div v-if="change!==null && change<0" class="notice warn" role="status">{{ l('比对率下降，请核对目标参考和未比对读段。','Mapping decreased. Check the target reference and unmapped reads.') }}</div>
    <table>
      <thead><tr><th>{{ l('指标','Metric') }}</th><th>{{ l('原始','Before') }}</th><th>{{ l('重新比对','After') }}</th></tr></thead>
      <tbody><tr v-for="row in rows" :key="row[0]"><th scope="row">{{ row[0] }}</th><td>{{ row[1] }}</td><td>{{ row[2] }}</td></tr></tbody>
    </table>
    <p class="muted">{{ l('比对率按主读段计算，正确配对率按双端主读段计算。— 表示不适用。参考和算法都会影响结果，不能仅凭比对率判断优劣。请重新标记重复并质控。','Mapping uses primary reads. Proper pairing uses paired primary reads. — means not applicable. Reference and aligner differences affect rates. Repeat duplicate marking and QC.') }}</p>
    <div v-if="plan" class="plan">{{ l('调度','Resources') }} · {{ plan.threads }} {{ l('工作线程','workers') }} · {{ l('批量','Batch') }} {{ plan.batch_mb }} Mb · {{ l('排序','Sort') }} {{ plan.sort_mib }} MiB · {{ l('估计内存','Estimated RAM') }} {{ plan.estimated_mib.toLocaleString() }} MiB</div>
  </section>
</template>
<style scoped>
.comparison { padding:16px; background:var(--bg); border:1px solid var(--border); border-radius:14px; gap:12px; font-variant-numeric:tabular-nums; overflow-wrap:anywhere }
h3,p { margin:0 }
h3 { font-size:16px }
.rates { display:grid; grid-template-columns:1fr 1fr; gap:18px }
.rates b { font-size:23px; letter-spacing:-.02em }
.track { margin-top:6px; background:var(--border); border-radius:8px; overflow:hidden }
.track div { height:6px; background:var(--text-3) }
.rates > :last-child .track div { background:var(--primary) }
table { width:100%; border-collapse:collapse; font-size:inherit; table-layout:fixed }
td,th { text-align:right; white-space:normal; padding:6px 3px; border-bottom:1px solid var(--border); font-weight:500 }
th:first-child { text-align:left; width:39% }
thead th { color:var(--text-2); font-weight:600 }
.plan { border-top:1px solid var(--border); padding-top:10px; color:var(--text-2); line-height:1.7 }
@media(max-width:480px){ .comparison{padding:10px} .rates b{font-size:19px} }
</style>
