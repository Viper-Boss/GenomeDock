<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { useI18n } from 'vue-i18n'
import { ListFilter } from 'lucide-vue-next'
import type { filterSummary } from './callNotes'

defineProps<{ id?: string; disabled?: boolean; panel?: boolean; summary?: ReturnType<typeof filterSummary> }>()
const allow = defineModel<boolean>()
const { locale } = useI18n()
const l = (zh: string, en: string) => locale.value === 'en' ? en : zh
</script>
<template>
  <section class="vcf-policy" :class="{ caution: allow || summary?.hint }">
    <template v-if="summary">
      <strong><ListFilter :size="16" />{{ summary.title }}</strong>
      <div v-for="line in summary.lines" :key="line">{{ line }}</div>
      <small v-if="summary.hint">{{ summary.hint }}</small>
    </template>
    <template v-else>
      <label>
        <input type="checkbox" autocomplete="off" :id="id" v-model="allow" :disabled="disabled || panel" />
        {{ l('兼容模式 · 允许未过滤的位点（FILTER=.）', 'Compatibility mode · Allow unfiltered sites (FILTER=.)') }}
      </label>
      <small v-if="panel">{{ l('亲权指数模型仅允许 FILTER=PASS。', 'Index models require FILTER=PASS.') }}</small>
      <small v-else>{{ l('默认只用 PASS。“.” 表示未做过滤，质量仍需核实。仅在确认文件来源后启用，明确过滤失败的记录始终排除。',
        'PASS only by default. A dot means no filters were applied. Verify the source before enabling. Failed records are always excluded.') }}</small>
    </template>
  </section>
</template>
<style scoped>
.vcf-policy { display: grid; gap: 5px; padding: 12px; border-radius: var(--radius-sm); background: var(--card-2); border: 1px solid var(--border); font-variant-numeric: tabular-nums; overflow-wrap: anywhere; }
.vcf-policy label, strong { display: flex; align-items: flex-start; gap: 8px; }
.vcf-policy label { cursor: pointer; }
.vcf-policy input { margin: 4px 0 0; accent-color: var(--primary); }
.vcf-policy small { color: var(--text-2); }
.vcf-policy.caution { background: var(--warning-soft); }
.vcf-policy.caution small { color: var(--warning); }
.vcf-policy svg { flex-shrink: 0; margin-top: 3px; }
</style>
