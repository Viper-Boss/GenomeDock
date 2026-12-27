<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<!-- NKN anonymous statistics: address, explanation, decision, counts. -->
<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { RefreshCw } from 'lucide-vue-next'
import CopyText from './CopyText.vue'
import { api } from '../api/client'
import type { UsageStatus } from '../api/types'
import { useApp } from '../stores/app'
import { dateTime, num } from '../utils/format'

const props = defineProps<{ compact?: boolean; choice?: boolean; disabled?: boolean }>()
const emit = defineEmits<{ decided: [enabled: boolean]; pending: [active: boolean]; uncertain: [failed: boolean] }>()
const { t, locale } = useI18n()
const app = useApp()
const u = computed(() => app.usage)

const nodesText = ref('')
const busy = ref(false)
const offlineError = ref(false)
watch(() => u.value?.custom_nodes, (n) => { nodesText.value = (n ?? []).join('\n') }, { immediate: true })

const chain = computed(() => {
  const s = u.value
  if (!s) return null
  if (s.pending_since) return { cls: 'warn', text: t('usage.chainPending') }
  const h = s.chain_height, e = s.own_expires_at
  if (e != null && h != null && e > h) return { cls: 'ok', text: t('usage.chainActive', { days: ((e - h) * 20 / 86400).toFixed(1) }) }
  if (e != null) return { cls: 'bad', text: t('usage.chainNone') }
  return { cls: '', text: t('usage.chainUnknown') }
})
const errorText = computed(() => {
  const e = u.value?.last_error || u.value?.counts_error
  return e?.startsWith('check-in was sent but did not reach') ? t('usage.notConfirmed') : e
})

async function run(fn: () => Promise<UsageStatus>) {
  if (busy.value || props.disabled) return
  busy.value = true
  try {
    app.usage = await fn()
  } catch (e) {
    app.fail(e)
  } finally {
    busy.value = false
  }
}
const saveNodes = () => run(() => api.put<UsageStatus>('/api/v1/usage-stats', { rpc_nodes: nodesText.value.split('\n').map((l) => l.trim()).filter(Boolean) }))
const discover = () => run(() => api.post<UsageStatus>('/api/v1/usage-stats/discover'))
const refresh = () => run(() => api.post<UsageStatus>('/api/v1/usage-stats/refresh'))

async function offline(enabled?: boolean) {
  if (busy.value || props.disabled) return
  offlineError.value = false
  busy.value = true
  emit('pending', true)
  try {
    const result = enabled === undefined
      ? await api.get<UsageStatus>('/api/v1/usage-stats')
      : await api.put<UsageStatus>('/api/v1/settings/offline', { enabled })
    if (typeof result?.offline !== 'boolean' || (enabled !== undefined && result.offline !== enabled)) throw Error('Invalid offline status')
    app.usage = result
    emit('decided', false)
    emit('uncertain', false)
  } catch (e) {
    if (props.compact) {
      offlineError.value = true
      emit('uncertain', true)
    } else app.fail(e)
  } finally {
    busy.value = false
    emit('pending', false)
  }
}

async function set(enabled: boolean) {
  await run(async () => {
    const result = await api.put<UsageStatus>('/api/v1/usage-stats', { enabled })
    emit('decided', enabled)
    return result
  })
}
</script>

<template>
  <div v-if="u" class="stack">
    <div class="card stack">
      <label class="row">
        <input type="checkbox" :checked="u.offline" :disabled="busy || disabled || offlineError" @change="offline(!u.offline); ($event.target as HTMLInputElement).checked = !!u.offline"/>
        <strong>{{ locale === 'en' ? 'Fully offline · Preview' : '完全离线模式 · 预览' }}</strong>
      </label>
      <small class="muted">{{ locale === 'en' ? 'Stops downloads and NKN, blocks model APIs (including Ollama), installs and remote checks. Resume downloads manually after leaving. NKN stays disabled. Applies to the entire service, not a system firewall.' : '对整个服务生效。停止下载与 NKN，阻止模型接口（包括 Ollama）、安装和远程查询。退出后需手动恢复下载、另行开启统计。此开关不能代替系统防火墙。' }}</small>
      <div v-if="offlineError" class="notice err row wrap" role="alert">
        {{ locale === 'en' ? 'Could not confirm offline mode. Check the current setting before continuing.' : '未能确认离线状态，请重新读取设置后继续。' }}
        <button class="btn sm" @click="offline()">{{ locale === 'en' ? 'Check setting' : '重新读取' }}</button>
      </div>
      <small v-else role="status">{{ busy ? t('common.loading') : u.offline ? (locale==='en'?'Offline':'已离线') : (locale==='en'?'Network permitted':'允许联网') }}</small>
    </div>
    <template v-if="!u.offline && !offlineError">
    <p class="muted" style="margin: 0">{{ t('usage.desc') }}</p>
    <div class="notice small">{{ t('usage.sends') }}</div>
    <div class="field">
      <label>{{ t('usage.address') }}</label>
      <CopyText :text="u.address" mono />
    </div>
    <div v-if="!compact" class="topics">
      <div v-for="tp in u.topics" :key="tp.key" class="tp">
        <span class="small muted">{{ tp.key === 'day' ? t('top.usage24h') : tp.key === 'month' ? t('top.usage30d') : t('top.usage90d') }}</span>
        <b class="num">{{ num(tp.key === 'day' ? u.counts?.day ?? null : tp.key === 'month' ? u.counts?.month ?? null : u.counts?.quarter ?? null) }}</b>
        <code class="small faint">{{ tp.topic }}</code>
        <span class="small faint">{{ tp.expiry_days }}d · {{ num(tp.duration_blocks) }} blocks</span>
      </div>
    </div>
    <dl v-if="!compact" class="kv small">
      <dt>{{ t('common.status') }}</dt><dd>{{ u.decided && u.enabled === true ? t('common.enabled') : u.enabled === false ? t('common.disabled') : t('usage.notDecided') }}</dd>
      <dt>{{ t('usage.lastSigned') }}</dt><dd>{{ dateTime(u.last_signed_at, locale) }}</dd>
      <dt>{{ t('usage.nextSign') }}</dt><dd>{{ dateTime(u.next_sign_at, locale) }}</dd>
      <template v-if="u.enabled && chain"><dt>{{ t('usage.chain') }}</dt><dd :class="chain.cls">{{ chain.text }}</dd></template>
      <dt>{{ t('usage.updated') }}</dt><dd>{{ dateTime(u.counts_updated_at, locale) }}</dd>
      <template v-if="u.enabled"><dt>{{ t('usage.node') }}</dt><dd class="mono">{{ u.rpc_node || '—' }}</dd></template>
      <template v-if="errorText"><dt>{{ t('usage.error') }}</dt><dd class="bad">{{ errorText }}</dd></template>
    </dl>
    <label v-if="compact" class="row opt-in">
      <input type="checkbox" :checked="choice" :disabled="busy || disabled" @change="emit('decided', ($event.target as HTMLInputElement).checked)" />
      <strong>{{ locale === 'en' ? 'Enable NKN statistics when I finish setup' : '完成向导时开启 NKN 匿名统计' }}</strong>
    </label>
    <p v-if="!compact" class="small faint" style="margin: 0">{{ t('usage.note') }}</p>
    <div v-if="!compact" class="row wrap">
      <button class="btn" :class="{ primary: u.enabled !== true }" :disabled="busy || (u.enabled === true && u.decided)" @click="set(true)">{{ t('usage.enable') }}</button>
      <button class="btn" :disabled="busy || u.enabled === false" @click="set(false)">{{ t('usage.disable') }}</button>
      <span class="spacer" />
      <button v-if="u.decided && u.enabled && !compact" class="btn sm" :disabled="busy" @click="refresh"><RefreshCw :size="14" :class="{ spin: busy }" />{{ t('usage.refresh') }}</button>
    </div>
    <div v-if="u.decided && u.enabled && !compact" class="stack nodes">
      <b>{{ t('usage.nodes') }}</b>
      <p v-if="u.nodes_from_env" class="small muted" style="margin: 0">{{ t('usage.nodesEnv') }}</p>
      <template v-else>
        <p class="small muted" style="margin: 0">{{ t('usage.nodesDesc') }}</p>
        <p class="small faint" style="margin: 0">{{ t('usage.discovered', { n: u.discovered_nodes }) }}<template v-if="u.nodes_updated_at"> · {{ dateTime(u.nodes_updated_at, locale) }}</template></p>
      </template>
      <textarea v-model="nodesText" class="input mono" rows="3" :placeholder="t('usage.nodesPh')" />
      <div class="row wrap">
        <button class="btn sm" :disabled="busy" @click="saveNodes">{{ t('usage.saveNodes') }}</button>
        <button v-if="!u.nodes_from_env" class="btn sm" :disabled="busy" @click="discover">{{ t('usage.discover') }}</button>
      </div>
    </div>
    </template>
  </div>
</template>

<style scoped>
.topics { display: grid; grid-template-columns: repeat(3, 1fr); gap: 10px; }
.opt-in { padding-block: 6px; cursor: pointer; }
input[type=checkbox] { flex: none; width: 17px; height: 17px; accent-color: var(--primary); }
.tp { border: 1px solid var(--border); border-radius: 10px; padding: 10px; display: flex; flex-direction: column; gap: 2px; background: var(--card-2); min-width: 0; }
.tp b { font-size: 22px; }
.ok { color: var(--success); }
.warn { color: var(--warning); }
.bad { color: var(--danger); }
.mono { font-family: var(--mono, ui-monospace, monospace); word-break: break-all; }
.nodes { border-top: 1px solid var(--border); padding-top: 12px; }
.spin { animation: spin 1s linear infinite; }
@keyframes spin { to { transform: rotate(360deg); } }
@media (max-width: 640px) { .topics { grid-template-columns: minmax(0, 1fr); } }
</style>
