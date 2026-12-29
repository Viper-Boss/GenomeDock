<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'
import { Columns2, Check } from 'lucide-vue-next'
import type { PickedFile } from './libraryCheck'
import { validFileId } from './fileCompare'

const props = defineProps<{ file: PickedFile; picked: PickedFile[]; available: boolean; compact?: boolean }>()
defineEmits<{ pick: [file: PickedFile] }>()
const { locale } = useI18n()
const index = computed(() => props.picked.findIndex(x => x.id === props.file.id))
const active = computed(() => index.value !== -1)
const disabled = computed(() => !active.value && (!props.available || !validFileId(props.file.id) || props.picked.length >= 2))
const label = computed(() => {
  const en = locale.value === 'en'
  if (active.value) return en ? 'Remove from comparison' : '取消对比'
  if (!props.available) return en ? 'Unavailable for comparison' : '当前不可对比'
  if (disabled.value) return en ? 'Remove a selection first' : '请先取消一份'
  return en ? 'Select for comparison' : '选入对比'
})
</script>

<template>
  <button
    type="button" class="btn sm compare-pick" :class="{ compact }"
    :data-test="compact ? 'compare-pick' : 'library-pick'"
    :aria-label="label + ' · ' + file.name" :title="label"
    :aria-pressed="active" :disabled="disabled"
    @click.stop="$emit('pick', file)"
  >
    <Check v-if="active" :size="15" aria-hidden="true" />
    <Columns2 v-else :size="15" aria-hidden="true" />
    <span v-if="active">{{ index === 0 ? 'A' : 'B' }}</span>
    <span v-else-if="!compact">{{ locale === 'en' ? 'Compare' : '对比' }}</span>
  </button>
</template>

<style scoped>
.compare-pick { min-height: 34px; white-space: normal; }
.compare-pick.compact { width: 48px; padding-inline: 5px; }
.compare-pick[aria-pressed=true] { background: var(--primary-soft); color: var(--primary); border-color: currentColor; }
</style>
