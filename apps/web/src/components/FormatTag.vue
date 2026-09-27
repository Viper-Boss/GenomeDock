<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { computed } from 'vue'
const props = defineProps<{ format: string }>()
const label = computed(() => props.format.replace('_gz', '.gz').toUpperCase())
const cls = computed(() => {
  if (['cram', 'bam', 'sam'].includes(props.format)) return 'violet'
  if (props.format.startsWith('vcf') || props.format === 'bcf') return 'ok'
  if (props.format.startsWith('fasta')) return 'warn'
  return 'gray'
})
</script>
<template>
  <span class="tag" :class="cls">{{ label }}</span>
</template>
