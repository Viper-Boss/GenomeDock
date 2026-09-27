<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<!-- Progress: exact / estimated percentage, or "stage + bytes written + time". -->
<script setup lang="ts">
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'
import type { Job } from '../api/types'
import { bytes, elapsed } from '../utils/format'
const props = defineProps<{ job: Job }>()
const { t } = useI18n()
const active = computed(() => ['running', 'verifying'].includes(props.job.state))
const pct = computed(() => (props.job.state === 'completed' ? 1 : props.job.progress_value))
</script>
<template>
  <div class="jp">
    <div class="progress" :class="{ indeterminate: active && pct === null }">
      <div :style="{ width: ((pct ?? 0) * 100).toFixed(1) + '%' }" :class="{ done: job.state === 'completed' }" />
    </div>
    <div class="small muted row">
      <template v-if="pct !== null">
        <span class="num">{{ (pct * 100).toFixed(1) }}%</span>
        <span v-if="job.progress_kind === 'estimated' && job.state !== 'completed'" class="faint">({{ t('common.estimate') }})</span>
      </template>
      <template v-else-if="active">
        <span>{{ t('jobs.processing', { bytes: bytes(job.bytes_written ?? 0), time: elapsed(job.started_at) }) }}</span>
      </template>
      <span v-else class="faint">{{ t('common.unsupportedProgress') }}</span>
    </div>
  </div>
</template>
<style scoped>
.jp { display: flex; flex-direction: column; gap: 4px; min-width: 140px; }
.done { background: var(--success) !important; }
</style>
