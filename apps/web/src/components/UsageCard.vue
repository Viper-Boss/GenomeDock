<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'
import { useApp } from '../stores/app'
import { dateTime, num } from '../utils/format'
const app = useApp()
const { locale, t } = useI18n()
const u = computed(() => app.usage)
const l = (zh:string,en:string) => locale.value === 'en' ? en : zh
const periods = ['day','month','quarter'] as const
const canShow = computed(() => u.value?.decided && u.value.enabled && !u.value.offline)
const state = computed(() => {
  const v=u.value
  if (!v) return l('状态不可用','Unavailable')
  if (v.offline) return l('完全离线','Offline')
  if (!v.decided) return l('未授权','Awaiting consent')
  if (!v.enabled) return l('统计已关闭','Disabled')
  if (v.counts_error || v.last_error) return l('网络异常，可能显示旧数据','Network issue · Cached data')
  return v.counts_updated_at ? l('上次更新','Last update') : l('暂未取得统计','No counts yet')
})
</script>
<template>
  <section class="card stack usage">
    <div class="row"><b>{{ l('NKN 使用统计','NKN usage') }}</b><span class="spacer"/><router-link class="small" to="/settings?tab=privacy">{{ l('隐私设置','Privacy') }} →</router-link></div>
    <div class="periods">
      <div v-for="(key,i) in periods" :key="key">
        <span class="small muted">{{ t(['top.usage24h','top.usage30d','top.usage90d'][i]!) }}</span>
        <strong class="num">{{ canShow && u?.counts?.[key] != null ? num(u.counts[key]) : '—' }}</strong>
      </div>
    </div>
    <small class="muted">{{ state }} {{ canShow && u?.counts_updated_at ? dateTime(u.counts_updated_at,locale) : '' }}</small>
    <small class="muted">{{ l('按订阅地址计数，不代表实时在线人数。','Subscription addresses, not live users.') }}</small>
  </section>
</template>
<style scoped>
.usage{padding:20px;justify-content:center;background:linear-gradient(140deg,var(--primary-soft),transparent),var(--card)}
.periods{display:grid;grid-template-columns:repeat(3,1fr);gap:8px}
strong{display:block;font-size:23px;margin-top:4px}
</style>
