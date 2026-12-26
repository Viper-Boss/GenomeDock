<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { ref, onBeforeUnmount } from 'vue'
import { useI18n } from 'vue-i18n'
import type { FixedPair } from './KinshipModel'
import { linkageTemplate, parseLinkage, type LinkageInput } from './KinshipLinkage'
const { locale } = useI18n()
const l = (a: string, b: string) => (locale.value === 'en' ? b : a)
const props = defineProps<{ pair: FixedPair; disabled: boolean }>()
const emit = defineEmits<{ change: [value?: LinkageInput] }>()
const candidate = ref<LinkageInput>()
const failed = ref(false)
let ticket = 0
onBeforeUnmount(() => ++ticket)
function download() {
  const link = document.createElement('a')
  link.href = URL.createObjectURL(
    new Blob([JSON.stringify(linkageTemplate(props.pair), null, 2)], { type: 'application/json' }),
  )
  link.download = 'GenomeDock-LD-template.json'
  try {
    link.click()
  } finally {
    setTimeout(() => URL.revokeObjectURL(link.href), 1000)
  }
}
async function pick(e: Event) {
  const id = ++ticket
  const el = e.target as HTMLInputElement
  const file = el.files?.[0]
  el.value = ''
  failed.value = false
  candidate.value = undefined
  emit('change')
  if (!file) return
  try {
    if (file.size > 16384 || !file.name.toLowerCase().endsWith('.json')) throw new Error()
    const data = parseLinkage(await file.text(), props.pair)
    if (id === ticket) {
      candidate.value = data
      emit('change', data)
    }
  } catch {
    if (id === ticket) failed.value = true
  }
}
</script>
<template>
  <div class="stack small link-input">
    <strong>{{
      l(
        '单独研究两个同染色体位点。联合 PI 与 GD22 CPI 不得相乘。',
        'Study two sites on one chromosome separately. Never multiply joint PI by GD22 CPI.',
      )
    }}</strong>
    <button class="btn sm" id="kin-ld-template" :disabled="disabled" @click="download">
      {{ l('下载两位点 JSON 模板', 'Download linkage JSON template') }}
    </button>
    <div>
      {{
        l(
          '模板中的位点可以替换。按物理位置从小到大填入同一染色体的两个 rsID。需提供已获授权的来源、版本和重组图谱。',
          'You may replace the example sites. List two rsIDs on the same chromosome in ascending position order. Supply authorized sources, version and recombination map.',
        )
      }}
    </div>
    <details>
      <summary>{{ l('填写计数与重组率', 'Counts and recombination fraction') }}</summary>
      {{
        l(
          'counts 依次填 00、01、10、11 的正整数单倍型计数，0 为 REF，1 为 ALT。总数需等于两个位点的 AN，10 + 11 对应第一位点 AC，01 + 11 对应第二位点 AC。recombination 填 0 至 0.5 的小数。请勿自行猜测。',
          'Use positive haplotype counts in 00, 01, 10, 11 order. 0 means REF and 1 means ALT. Total must match both AN values. Counts 10 + 11 give first AC, 01 + 11 give second AC. Use a documented recombination fraction between 0 and 0.5.',
        )
      }}
    </details>
    <label
      >{{
        l(
          '本地汇总 JSON（最多 16 KiB，勿含个人信息）',
          'Local aggregate JSON (16 KiB max, no personal information)',
        )
      }}
      <input type="file" accept=".json" :disabled="disabled" id="kin-ld-file" @change="pick" />
    </label>
    <div v-if="failed" class="notice warn" role="alert">
      {{
        l(
          '请核对模板、人群、位点顺序、计数、重组率及三项来源信息。',
          'Check the template, cohort, site order, counts, recombination fraction and source fields.',
        )
      }}
    </div>
    <div v-if="candidate" class="stack">
      <b
        >{{ candidate.rsids.join(' · ') }} · {{ candidate.counts.join(' / ') }} · θ =
        {{ candidate.recombination }}</b
      >
      <span>{{ l('频率', 'Frequency') }} · {{ candidate.source }} · {{ candidate.release }}</span>
      <span>{{ l('重组图谱', 'Map') }} · {{ candidate.map_source }}</span>
      <span>{{
        l(
          '仅在确认并点击比较后提交给本机或 NAS，不保存至频率库。',
          'Sent only to your device or NAS when you confirm and run. Not added to the panel library.',
        )
      }}</span>
    </div>
  </div>
</template>
<style scoped>
.link-input {
  padding: 14px;
  background: var(--card-2);
  border-radius: var(--radius-sm);
}
input {
  display: block;
  min-width: 0;
  max-width: 100%;
  margin-top: 5px;
}
summary {
  cursor: pointer;
  color: var(--primary);
}
</style>
