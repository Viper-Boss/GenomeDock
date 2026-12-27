<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { computed, onDeactivated, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { Eye, EyeOff } from 'lucide-vue-next'
import type { FileRecord, ReferenceRecord } from '../api/types'

const props = defineProps<{
  first?: FileRecord | null
  second?: FileRecord | null
  paired?: boolean
  reference?: ReferenceRecord
}>()
const { locale } = useI18n()
const en = computed(() => locale.value === 'en')
const open = ref(false)
function hide() {
  open.value = false
}
onDeactivated(hide)
watch(() => [props.first, props.second, props.paired, props.reference], hide, { flush: 'sync' })
</script>
<template>
  <div v-if="first?.path || second?.path || reference?.fasta_path" class="check-paths">
    <button
      type="button"
      class="btn sm"
      :data-test="reference ? 'pack-ref-path' : 'pack-file-paths'"
      :aria-expanded="open"
      @click="open = !open"
    >
      <component :is="open ? EyeOff : Eye" :size="15" aria-hidden="true" />
      {{
        open
          ? en
            ? 'Hide paths'
            : '隐藏路径'
          : reference
            ? en
              ? 'Check reference path'
              : '核对参考路径'
            : en
              ? 'Check file paths'
              : '核对文件路径'
      }}
    </button>
    <div v-if="open" class="paths small">
      <div v-if="first?.path">
        <b>{{ paired ? 'R1' : 'FASTQ' }}</b
        ><code>{{ first.path }}</code>
      </div>
      <div v-if="second?.path">
        <b>R2</b><code>{{ second.path }}</code>
      </div>
      <div v-if="reference?.fasta_path">
        <b>FASTA</b><code>{{ reference.fasta_path }}</code>
      </div>
    </div>
  </div>
</template>
<style scoped>
.check-paths {
  min-width: 0;
}
.paths {
  padding: 10px 12px;
  margin-top: 8px;
  background: var(--primary-soft);
  border-radius: 10px;
  display: grid;
  gap: 8px;
}
.paths div {
  display: grid;
  gap: 8px;
  grid-template-columns: 4em minmax(0, 1fr);
}
.paths b {
  color: var(--primary);
}
code {
  overflow-wrap: anywhere;
  white-space: pre-wrap;
  unicode-bidi: isolate;
}
</style>
