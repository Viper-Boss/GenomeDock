<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'
import { TriangleAlert } from 'lucide-vue-next'
import { sumsBasename } from './packChecksums'

const props = defineProps<{ name: string; directory: string; cram: boolean }>()
const emit = defineEmits<{ choose: [name: string] }>()
const { locale } = useI18n()
const en = computed(() => locale.value === 'en')
const suggestion = computed(() => (props.cram ? 'GenomeDock-reads.cram' : 'GenomeDock-archive.zip'))

// Test the two fields independently. Reuse the exporter and account for the
// portable checker's stricter handling of invisible Unicode characters.
const nameIssue = computed(
  () =>
    sumsBasename('/' + props.name, props.cram) !== props.name ||
    /\p{Default_Ignorable_Code_Point}/u.test(props.name),
)
const directoryIssue = computed(() => {
  const dir = props.directory.trim()
  if (!dir) return false // The service will choose the default output location.
  const separator = /[\\/]$/.test(dir) ? '' : '/'
  const path = dir + separator + suggestion.value
  return sumsBasename(path, props.cram) === null || /\p{Default_Ignorable_Code_Point}/u.test(dir)
})
</script>

<template>
  <div v-if="nameIssue || directoryIssue" class="notice warn hint" data-archive-hint>
    <TriangleAlert :size="16" aria-hidden="true" />
    <div>
      <div role="status">
        <p v-if="nameIssue">
          {{
            en
              ? 'This file name may prevent exporting or using SHA256SUMS.txt on another device.'
              : '这个文件名可能导致无法导出 SHA256SUMS.txt，或换机时无法用清单复查。'
          }}
        </p>
        <p v-if="directoryIssue">
          {{
            en
              ? 'Choose a different output folder to use the checksum list on another device.'
              : '如需用校验清单换机复查，请更换输出目录。'
          }}
        </p>
      </div>
      <button
        v-if="nameIssue"
        type="button"
        class="btn sm"
        data-archive-rename
        @click="emit('choose', suggestion)"
      >
        {{ en ? 'Use a compatible name' : '使用兼容名称' }}
      </button>
    </div>
  </div>
</template>

<style scoped>
.hint {
  line-height: 1.5;
  overflow-wrap: anywhere;
}
.hint svg {
  color: var(--warning);
  flex: none;
  margin-top: 2px;
}
p {
  margin: 0;
}
button {
  margin-top: 7px;
  max-width: 100%;
  white-space: normal;
}
</style>
