<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<!-- Job state = colour + icon + text (never colour alone). -->
<script setup lang="ts">
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'
import { CircleAlert, CircleCheck, CircleDashed, CircleSlash, Loader2 } from 'lucide-vue-next'
import type { JobState } from '../api/types'
const props = defineProps<{ state: JobState }>()
const { t } = useI18n()
const look = computed(() => {
  switch (props.state) {
    case 'completed': return { cls: 'ok', icon: CircleCheck }
    case 'failed': case 'interrupted': return { cls: 'err', icon: CircleAlert }
    case 'cancelled': return { cls: 'gray', icon: CircleSlash }
    case 'running': case 'verifying': case 'cancel_requested': case 'cancelling': return { cls: '', icon: Loader2, spin: true }
    default: return { cls: 'warn', icon: CircleDashed }
  }
})
</script>
<template>
  <span class="tag" :class="look.cls"><component :is="look.icon" :size="13" :class="{ spin: look.spin }" />{{ t('jobs.state.' + state) }}</span>
</template>
<style scoped>
.spin { animation: spin 1s linear infinite; }
@keyframes spin { to { transform: rotate(360deg); } }
</style>
