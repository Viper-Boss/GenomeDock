<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'
import { Clock3, ScanLine, Pause, RotateCcw } from 'lucide-vue-next'
import { bytes, duration } from '../utils/format'
import { phases, type Progress } from './useChipScan'

const props = defineProps<{
  progress?: Progress
  paused?: { completed: number; chromosomes: number }
  stale: boolean
  pausing: boolean
  cancelling: boolean
}>()
const { locale } = useI18n()
const l = (zh: string, en: string) => locale.value === 'en' ? en : zh
const fmt = (v: number) => v.toLocaleString(locale.value === 'en' ? 'en-US' : 'zh-CN')
const phase = computed(() => props.cancelling ? 'cancelling' : props.paused ? 'paused'
  : props.pausing ? 'pausing' : props.progress?.phase ?? 'idle')
const caption = computed(() => phases[phase.value][locale.value === 'en' ? 1 : 0])
const p = computed(() => props.stale ? undefined : props.progress)
const gauge = computed(() => {
  if (props.paused || !p.value || props.cancelling) return
  const s = p.value
  const checking = s.phase === 'checking'
  const total = checking ? s.check_bytes : s.total
  const current = checking ? s.checked_bytes : s.processed
  if (!total || current == null) return
  const unit = checking ? bytes : fmt
  return {
    value: current, total, count: unit(current) + ' / ' + unit(total),
    label: checking ? l('文件校验', 'Input check') : l('已扫描位点', 'Sites scanned'),
    percent: Math.floor(1000 * (current / total)) / 10 + '%',
  }
})
</script>
<template>
  <section class="scan-panel" id="chip-progress" :aria-label="l('扫描进度','Scan progress')">
    <div class="row wrap">
      <Pause v-if="paused" :size="18" />
      <ScanLine v-else :size="18" />
      <strong aria-live="polite">{{ caption }}</strong>
      <span class="tag" v-if="p?.chrom && (phase === 'scanning' || phase === 'verifying')">{{ l('染色体', 'Chr') }} {{ p.chrom }}</span>
      <span class="spacer" />
      <b v-if="gauge">{{ gauge.percent }}</b>
    </div>
    <template v-if="paused">
      <div>{{ l('已完成的染色体', 'Completed chromosomes') }} {{ paused.completed }} / {{ paused.chromosomes }}</div>
      <small>{{ l('可继续扫描。下次打开请重选同一芯片、比对文件和参考，重新授权并启用断点。未完成的染色体会重算。', 'Continue here, or reopen with the same chip, alignment and reference. Authorize again and enable checkpoints. Unfinished chromosomes are rescanned.') }}</small>
    </template>
    <template v-else-if="stale && !cancelling">
      <small role="alert">{{ l('暂时无法读取进度，正在重试。任务可能仍在运行。', 'Progress unavailable. Retrying while the scan may still be running.') }}</small>
    </template>
    <template v-else-if="p && !cancelling">
      <template v-if="gauge">
        <div class="bar" role="progressbar" :aria-label="gauge.label" :aria-valuemin="0" :aria-valuemax="gauge.total" :aria-valuenow="gauge.value">
          <div :style="{ width: gauge.percent }" />
        </div>
        <div class="row wrap"><span>{{ gauge.label }}</span><b>{{ gauge.count }}</b></div>
      </template>
      <div class="details" v-if="p.phase !== 'idle'">
        <span v-if="p.chromosomes">{{ l('已完成染色体', 'Chromosomes done') }} <b>{{ p.completed }} / {{ p.chromosomes }}</b></span>
        <span v-if="p.resumed"><RotateCcw :size="14" />{{ l('已恢复染色体', 'Restored chromosomes') }} <b>{{ p.resumed }}</b></span>
        <span><Clock3 :size="14" />{{ l('用时','Elapsed') }} <b>{{ duration(p.elapsed_seconds) }}</b></span>
        <span>{{ l('预计剩余','Est. remaining') }} <b id="chip-eta">{{ phase === 'pausing' ? '—' : duration(p.eta_seconds) }}</b></span>
      </div>
    </template>
  </section>
</template>
<style scoped>
.scan-panel {
  display: grid; gap: 11px; padding: 16px;
  background: linear-gradient(110deg, var(--primary-soft), var(--card-2));
  border: 1px solid var(--border); border-radius: var(--radius-sm);
  font-variant-numeric: tabular-nums; overflow-wrap: anywhere;
}
.scan-panel strong, .scan-panel svg, .scan-panel .row:first-child b { color: var(--primary); }
.bar { height: 8px; border-radius: 12px; background: var(--border); overflow: hidden; }
.bar div { height: 100%; border-radius: inherit; background: var(--primary); }
.details { display: flex; flex-wrap: wrap; gap: 8px 20px; font-size: 13px; }
.details span { display: inline-flex; align-items: center; gap: 6px; flex-wrap: wrap; }
</style>
