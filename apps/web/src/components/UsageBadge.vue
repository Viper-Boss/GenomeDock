<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<!-- Top-right NKN user counter (24 h / 30 d / 90 d) with details popover. -->
<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { Users } from 'lucide-vue-next'
import { useApp } from '../stores/app'
import { dateTime, num } from '../utils/format'
import CopyText from './CopyText.vue'

const { t, locale } = useI18n()
const app = useApp()
const open = ref(false)
const root = ref<HTMLElement>()
const u = computed(() => app.usage)
const enabled = computed(() => u.value?.enabled === true && u.value.decided && !u.value.offline)
function onDoc(e: MouseEvent) {
  if (root.value && !root.value.contains(e.target as Node)) open.value = false
}
onMounted(() => document.addEventListener('click', onDoc))
onBeforeUnmount(() => document.removeEventListener('click', onDoc))
async function toggle() {
  open.value = !open.value
  if (open.value && enabled.value) app.refreshUsage().catch(() => {})
}
</script>

<template>
  <div class="ub" ref="root">
    <button class="pill" :aria-expanded="open" :aria-label="t('top.usageTip')"  :title="t('top.usageTip')" @click="toggle">
      <Users :size="16" />
      <template v-if="enabled">
        <span><small>{{ t('top.usage24h') }}</small><b class="num">{{ num(u?.counts?.day ?? null) }}</b></span>
        <span><small>{{ t('top.usage30d') }}</small><b class="num">{{ num(u?.counts?.month ?? null) }}</b></span>
        <span><small>{{ t('top.usage90d') }}</small><b class="num">{{ num(u?.counts?.quarter ?? null) }}</b></span>
      </template>
      <small v-else class="muted">{{ t('top.usageOff') }}</small>
    </button>
    <div v-if="open && u" class="pop card">
      <div class="card-title">{{ t('usage.title') }}</div>
      <div class="field">
        <label>{{ t('usage.address') }}</label>
        <CopyText :text="u.address" mono />
      </div>
      <dl class="kv" style="margin-top: 10px">
        <dt>{{ t('top.usage24h') }}</dt><dd class="num">{{ num(u.counts?.day ?? null) }}</dd>
        <dt>{{ t('top.usage30d') }}</dt><dd class="num">{{ num(u.counts?.month ?? null) }}</dd>
        <dt>{{ t('top.usage90d') }}</dt><dd class="num">{{ num(u.counts?.quarter ?? null) }}</dd>
        <dt>{{ t('usage.lastSigned') }}</dt><dd>{{ dateTime(u.last_signed_at, locale) }}</dd>
        <dt>{{ t('usage.updated') }}</dt><dd>{{ dateTime(u.counts_updated_at, locale) }}</dd>
        <template v-if="u.counts_error || u.last_error"><dt>{{ t('usage.error') }}</dt><dd class="small" style="color: var(--danger)">{{ u.last_error || u.counts_error }}</dd></template>
      </dl>
      <p class="small muted">{{ enabled ? t('usage.note') : t('usage.desc') }}</p>
      <router-link to="/settings?tab=privacy" class="small" @click="open = false">{{ t('settings.privacy') }} →</router-link>
    </div>
  </div>
</template>

<style scoped>
.ub { position: relative; }
.pill { display: flex; align-items: center; gap: 12px; height: 36px; padding: 0 12px; border-radius: 99px; border: 1px solid var(--border); background: var(--card); color: var(--text); cursor: pointer; font: inherit; }
.pill:hover { border-color: var(--primary); }
.pill span { display: flex; align-items: baseline; gap: 4px; white-space: nowrap; }
.pill small { font-size: 11px; color: var(--text-2); }
.pill b { font-size: 14px; }
.pop { position: absolute; right: 0; top: 44px; width: 340px; z-index: 50; box-shadow: var(--shadow-lg); }
@media (max-width: 720px) { .pill span:not(:first-of-type) { display: none; } .pop { right: -60px; width: calc(100vw - 32px); } }
@media(max-width:720px){.pop{position:fixed;top:58px;left:12px;right:12px;width:auto}.pill{padding:0 9px;gap:6px}}
@media(max-width:525px){.pill small,.pill span:first-of-type{display:none}}
</style>
