<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<!-- NKN anonymous statistics: address, explanation, decision, counts. -->
<script setup lang="ts">
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'
import { RefreshCw } from 'lucide-vue-next'
import CopyText from './CopyText.vue'
import { api } from '../api/client'
import type { UsageStatus } from '../api/types'
import { useApp } from '../stores/app'
import { dateTime, num } from '../utils/format'

const props = withDefaults(defineProps<{ compact?: boolean }>(), { compact: false })
const emit = defineEmits<{ decided: [enabled: boolean] }>()
const { t, locale } = useI18n()
const app = useApp()
const u = computed(() => app.usage)

async function set(enabled: boolean) {
  try {
    app.usage = await api.put<UsageStatus>('/api/v1/usage-stats', { enabled })
    emit('decided', enabled)
  } catch (e) {
    app.fail(e)
  }
}
void props
</script>

<template>
  <div v-if="u" class="stack">
    <p class="muted" style="margin: 0">{{ t('usage.desc') }}</p>
    <div class="notice small">{{ t('usage.sends') }}</div>
    <div class="field">
      <label>{{ t('usage.address') }}</label>
      <CopyText :text="u.address" mono />
    </div>
    <div class="topics">
      <div v-for="tp in u.topics" :key="tp.key" class="tp">
        <span class="small muted">{{ tp.key === 'day' ? t('top.usage24h') : tp.key === 'month' ? t('top.usage30d') : t('top.usage90d') }}</span>
        <b class="num">{{ num(tp.key === 'day' ? u.counts?.day ?? null : tp.key === 'month' ? u.counts?.month ?? null : u.counts?.quarter ?? null) }}</b>
        <code class="small faint">{{ tp.topic }}</code>
        <span class="small faint">{{ tp.expiry_days }}d · {{ num(tp.duration_blocks) }} blocks</span>
      </div>
    </div>
    <dl v-if="!compact" class="kv small">
      <dt>{{ t('common.status') }}</dt><dd>{{ u.enabled === true ? t('common.enabled') : u.enabled === false ? t('common.disabled') : t('usage.notDecided') }}</dd>
      <dt>{{ t('usage.lastSigned') }}</dt><dd>{{ dateTime(u.last_signed_at, locale) }}</dd>
      <dt>{{ t('usage.nextSign') }}</dt><dd>{{ dateTime(u.next_sign_at, locale) }}</dd>
      <dt>{{ t('usage.updated') }}</dt><dd>{{ dateTime(u.counts_updated_at, locale) }}</dd>
      <template v-if="u.last_error || u.counts_error"><dt>{{ t('usage.error') }}</dt><dd style="color: var(--danger)">{{ u.last_error || u.counts_error }}</dd></template>
    </dl>
    <p class="small faint" style="margin: 0">{{ t('usage.note') }}</p>
    <div class="row wrap">
      <button class="btn" :class="{ primary: u.enabled !== true }" :disabled="u.enabled === true" @click="set(true)">{{ t('usage.enable') }}</button>
      <button class="btn" :disabled="u.enabled === false" @click="set(false)">{{ t('usage.disable') }}</button>
      <span class="spacer" />
      <button v-if="u.enabled && !compact" class="btn sm" @click="app.refreshUsage().catch(app.fail)"><RefreshCw :size="14" />{{ t('usage.refresh') }}</button>
    </div>
  </div>
</template>

<style scoped>
.topics { display: grid; grid-template-columns: repeat(3, 1fr); gap: 10px; }
.tp { border: 1px solid var(--border); border-radius: 10px; padding: 10px; display: flex; flex-direction: column; gap: 2px; background: var(--card-2); min-width: 0; }
.tp b { font-size: 22px; }
@media (max-width: 640px) { .topics { grid-template-columns: minmax(0, 1fr); } }
</style>
