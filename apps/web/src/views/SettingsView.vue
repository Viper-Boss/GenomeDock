<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { computed, inject, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRoute, useRouter } from 'vue-router'
import { FolderOpen, RefreshCw, Sparkles, Settings2, Server, LockKeyhole } from 'lucide-vue-next'
import PathPicker from '../components/PathPicker.vue'
import UsagePanel from '../components/UsagePanel.vue'
import DiagnosticsPanel from '../components/DiagnosticsPanel.vue'
import { api, errorText } from '../api/client'
import type { PerformanceSettings, StorageSettings } from '../api/types'
import { minimapVersion, useAlignmentEngines } from '../utils/alignmentEngines'
import { useApp, type Theme } from '../stores/app'
import { setLocale } from '../i18n'
import { dateTime } from '../utils/format'
import { openExternal } from '../utils/desktop'

const { t, locale } = useI18n()
const route = useRoute()
const router = useRouter()
const app = useApp()
const openAssistant = inject<() => void>('genomedock.openAssistantSettings')
const tabs = computed(() => ['general', 'assistant', 'storage', 'performance', 'engines', 'privacy', 'diagnostics', ...(app.auth?.mode === 'server' ? ['account'] : []), 'about'])
function tabLabel(k: string) {
  if (k === 'assistant') return locale.value === 'en' ? 'AI & API' : 'AI 与 API'
  if (k === 'diagnostics') return locale.value === 'en' ? 'Diagnostics' : '诊断包'
  return t('settings.' + k)
}
const tab = ref((route.query.tab as string) || 'general')
const tabBar = ref<HTMLElement>()
watch([tabBar, tab, tabs, locale], () => {
  const bar = tabBar.value
  const index = tabs.value.indexOf(tab.value)
  if (!bar || index < 0) return
  const active = bar.children[index]
  if (!active) return
  // Reveal a deep-linked tab on narrow screens without scrolling the page.
  const bounds = bar.getBoundingClientRect()
  const item = active.getBoundingClientRect()
  if (item.left < bounds.left) bar.scrollLeft += item.left - bounds.left
  else if (item.right > bounds.right) bar.scrollLeft += item.right - bounds.right
}, { flush: 'post' })
watch(tab, (v) => router.replace({ query: { tab: v } }))
watch(() => route.query.tab, (v) => v && (tab.value = v as string))

const storage = ref<StorageSettings | null>(null)
const perf = ref<PerformanceSettings | null>(null)
const { engines, loading: checkingEngines, failed: engineError, mismatch, status: toolStatus, guidance, reprobe } = useAlignmentEngines(() => tab.value === 'engines')
const onboarding = ref<any>(null)
const sessions = ref<any[]>([])
const pw = ref({ old: '', new1: '', new2: '' })
const pwError = ref('')
const picking = ref<'output' | 'temp' | 'public' | null>(null)

// A direct diagnostics link needs only cached, non-identifying application
// status. Do not fetch paths or account sessions just to prepare an export.
let requestedSettings = false
watch(tab, async (current) => {
  if (current === 'diagnostics' || requestedSettings) return
  requestedSettings = true
  try {
    ;[storage.value, perf.value, onboarding.value] = await Promise.all([
      api.get<StorageSettings>('/api/v1/settings/storage'),
      api.get<PerformanceSettings>('/api/v1/settings/performance'),
      api.get('/api/v1/onboarding'),
    ])
    if (app.auth?.mode === 'server') sessions.value = await api.get('/api/v1/account/sessions')
  } catch (e) {
    app.fail(e)
  }
}, { immediate: true })

async function save(key: string, value: unknown) {
  try {
    await api.put(`/api/v1/settings/${key}`, value)
    app.toast(t('common.saved'), 'ok')
  } catch (e) {
    app.fail(e)
  }
}
async function changePw() {
  pwError.value = ''
  if (pw.value.new1 !== pw.value.new2) {
    pwError.value = t('auth.mismatch')
    return
  }
  try {
    await api.post('/api/v1/account/password', { old_password: pw.value.old, new_password: pw.value.new1 })
    pw.value = { old: '', new1: '', new2: '' }
    app.toast(t('common.saved'), 'ok')
    sessions.value = await api.get('/api/v1/account/sessions')
  } catch (e) {
    pwError.value = errorText(e, locale.value)
  }
}
async function revoke(prefix: string) {
  await api.del(`/api/v1/account/sessions/${prefix}`).catch(app.fail)
  sessions.value = await api.get('/api/v1/account/sessions')
}
const lowWaterGb = computed({
  get: () => (storage.value ? +(storage.value.low_water_bytes / 1024 ** 3).toFixed(1) : 0),
  set: (v: number) => storage.value && (storage.value.low_water_bytes = Math.round(v * 1024 ** 3)),
})
const engineList = computed(() => {
  const e = engines.value
  return e ? [e.bcftools, e.samtools, e.minimap2, e.bgzip, e.tabix, e.aria2c].filter(item => !!item) : []
})
async function setLang(l: 'zh-CN' | 'en') {
  setLocale(l)
  await api.put('/api/v1/settings/general', { language: l, theme: app.theme }).catch(() => {})
}
</script>

<template>
  <div class="page">
    <div class="page-head"><div><h1>{{ t('settings.title') }}</h1></div></div>
    <div ref="tabBar" class="tabs">
      <button v-for="k in tabs" :key="k" type="button" :aria-pressed="tab === k" :class="{ active: tab === k }" @click="tab = k">{{ tabLabel(k) }}</button>
    </div>

    <section v-if="tab === 'general'" class="card stack narrow">
      <div class="field">
        <label>{{ t('settings.language') }}</label>
        <select class="select" :value="locale" @change="setLang(($event.target as HTMLSelectElement).value as any)">
          <option value="zh-CN">简体中文</option><option value="en">English</option>
        </select>
      </div>
      <div class="field">
        <label>{{ t('settings.theme') }}</label>
        <select class="select" :value="app.theme" @change="app.setTheme(($event.target as HTMLSelectElement).value as Theme)">
          <option value="system">{{ t('settings.system') }}</option><option value="light">{{ t('settings.light') }}</option><option value="dark">{{ t('settings.dark') }}</option>
        </select>
      </div>
    </section>

    <section v-else-if="tab === 'assistant'" class="card narrow stack ai-entry" data-test="assistant-entry">
      <div class="row">
        <span class="ai-node"><Sparkles :size="22" aria-hidden="true" /></span>
        <div>
          <h2>{{ locale === 'en' ? 'Use your own API' : '使用自己的 API' }}</h2>
          <p>{{ locale === 'en' ? 'Local commands work without a model.' : '默认使用本地指令，无需模型或密钥。' }}</p>
        </div>
      </div>
      <div class="ai-options">
        <div>
          <Server :size="18" aria-hidden="true" />
          <strong>{{ locale === 'en' ? 'Choose a service' : '选择服务' }}</strong>
          <p>{{ locale === 'en' ? 'Choose OpenAI, DeepSeek or a compatible public HTTPS endpoint. A local Ollama instance can also run on the GenomeDock host.' : '支持 OpenAI、DeepSeek 和自填 HTTPS 兼容接口，也可连接服务主机上的 Ollama。' }}</p>
        </div>
        <div>
          <LockKeyhole :size="18" aria-hidden="true" />
          <strong>{{ locale === 'en' ? 'One chat only' : '仅本次对话有效' }}</strong>
          <p>{{ locale === 'en' ? 'No key is included or saved. Review action labels before sending. The provider may charge for requests.' : '软件不附带密钥，也不保存密钥。发送前可核对操作标签，调用可能计费。' }}</p>
        </div>
      </div>
      <p v-if="app.usage?.offline" class="notice" data-test="assistant-entry-offline">{{ locale === 'en' ? 'Full offline mode is on. All model APIs are disabled. Network access can be changed under Privacy & stats.' : '完全离线模式已开启，所有模型接口均已停用。需要联网时，请到「隐私与统计」手动切换。' }}</p>
      <div class="row wrap">
        <button type="button" class="btn primary" data-test="assistant-configure" :disabled="!openAssistant" @click="openAssistant?.()"><Settings2 :size="16" />{{ locale === 'en' ? 'Open API settings in chat' : '进入对话并配置 API' }}</button>
        <button type="button" class="btn" data-test="assistant-privacy" @click="tab = 'privacy'">{{ t('settings.privacy') }}</button>
      </div>
    </section>

    <section v-else-if="tab === 'storage' && storage" class="card stack narrow">
      <div class="field">
        <label>{{ t('settings.outputDir') }}</label>
        <div class="row"><input v-model="storage.output_dir" class="input" style="flex: 1" :placeholder="t('settings.outputDirHint')" /><button class="btn icon-only" @click="picking = 'output'"><FolderOpen :size="16" /></button></div>
      </div>
      <div class="field">
        <label>{{ t('settings.tempDir') }}</label>
        <div class="row"><input v-model="storage.temp_dir" class="input" style="flex: 1" :placeholder="t('settings.tempDirHint')" /><button class="btn icon-only" @click="picking = 'temp'"><FolderOpen :size="16" /></button></div>
      </div>
      <div v-if="onboarding?.mode === 'desktop'" class="field">
        <label>{{ t('settings.publicDirCustom') }}</label>
        <div class="row"><input v-model="storage.public_dir" class="input" style="flex: 1" :placeholder="t('settings.publicDirHint')" /><button class="btn icon-only" @click="picking = 'public'"><FolderOpen :size="16" /></button></div>
        <span class="hint">{{ t('settings.publicDirRestartNote') }}</span>
      </div>
      <div class="field"><label>{{ t('settings.lowWater') }}</label><input v-model.number="lowWaterGb" type="number" min="0" step="1" class="input" /></div>
      <dl v-if="onboarding" class="kv small">
        <dt>{{ t('settings.dataDir') }}</dt><dd class="mono">{{ onboarding.data_dir }}</dd>
        <dt>{{ t('settings.publicDir') }}</dt><dd class="mono">{{ onboarding.public_dir }}</dd>
        <template v-if="onboarding.mode === 'server'"><dt>{{ t('settings.roots') }}</dt><dd class="mono">{{ onboarding.allowed_roots.join(', ') || '—' }}</dd></template>
      </dl>
      <div class="row"><span class="spacer" /><button class="btn primary" @click="save('storage', storage)">{{ t('common.save') }}</button></div>
      <PathPicker v-if="picking" mode="dir" @pick="(p) => { if (!storage || !p[0]) return; if (picking === 'output') storage.output_dir = p[0]; else if (picking === 'temp') storage.temp_dir = p[0]; else if (picking === 'public') storage.public_dir = p[0] }" @close="picking = null" />
    </section>

    <section v-else-if="tab === 'performance' && perf" class="card stack narrow">
      <div class="field"><label>{{ t('settings.cpuJobs') }}</label><input v-model.number="perf.cpu_jobs" type="number" min="1" max="8" class="input" /></div>
      <div class="field"><label>{{ t('settings.ioJobs') }}</label><input v-model.number="perf.io_jobs" type="number" min="1" max="8" class="input" /></div>
      <div class="field"><label>{{ t('settings.threads') }}</label><input v-model.number="perf.threads" type="number" min="0" max="64" class="input" /></div>
      <div class="notice small">{{ t('settings.restartNote') }}</div>
      <div class="row"><span class="spacer" /><button class="btn primary" @click="save('performance', perf)">{{ t('common.save') }}</button></div>
    </section>

    <section v-else-if="tab === 'engines'" class="card stack">
      <div class="row wrap engine-summary">
        <div>
          <b>{{ locale === 'en' ? 'FASTQ to CRAM and realignment' : 'FASTQ 参考压缩与重新比对' }}</b>
          <div class="small muted">Minimap2 {{ minimapVersion }} + samtools</div>
          <div id="engine-status" :role="engineError ? 'alert' : 'status'">{{ toolStatus }}</div>
        </div>
        <button type="button" class="btn engine-check" :aria-disabled="checkingEngines" aria-describedby="engine-status"
          data-test="settings-reprobe" @click="!checkingEngines && reprobe()">
          <RefreshCw :size="15" aria-hidden="true" />{{ t('settings.reprobe') }}
        </button>
      </div>
      <small v-if="guidance" class="notice">{{ guidance }}</small>
      <div v-if="engines" class="table-wrap engine-table" tabindex="0" role="region" :aria-label="t('settings.engines')">
        <table class="table">
          <thead><tr><th>{{ t('settings.engine') }}</th><th>{{ t('settings.version') }}</th><th>{{ t('settings.sourceKind') }}</th><th>{{ t('common.status') }}</th></tr></thead>
          <tbody>
            <tr v-for="e in engineList" :key="e.name">
              <td><b>{{ e.name }}</b> <span class="small faint">{{ e.detail ?? '' }}</span></td>
              <td class="num">{{ e.version ?? '—' }}</td>
              <td v-if="e.source === 'managed'">{{ locale === 'en' ? 'Managed' : '托管' }}</td>
              <td v-else>{{ t('settings.' + (e.source === 'bundled' ? 'srcBundled' : e.source === 'override' ? 'srcOverride' : 'srcSystem')) }}</td>
              <td>
                <span v-if="e.name === 'minimap2' && mismatch" class="tag warn">{{ locale === 'en' ? 'Version mismatch' : '版本不符' }}</span>
                <span v-else class="tag" :class="e.ok ? 'ok' : 'err'">{{ e.ok ? t('onboard.ready') : t('onboard.missing') }}</span>
              </td>
            </tr>
          </tbody>
        </table>
      </div>
    </section>

    <section v-else-if="tab === 'privacy'" class="card narrow">
      <div class="card-title">{{ t('usage.title') }}</div>
      <UsagePanel />
    </section>

    <DiagnosticsPanel v-else-if="tab === 'diagnostics'" class="narrow" />

    <section v-else-if="tab === 'account'" class="card stack narrow">
      <div class="card-title">{{ t('settings.password') }}</div>
      <div class="field"><label>{{ t('settings.oldPw') }}</label><input v-model="pw.old" type="password" class="input" autocomplete="current-password" /></div>
      <div class="field"><label>{{ t('settings.newPw') }}</label><input v-model="pw.new1" type="password" class="input" autocomplete="new-password" /></div>
      <div class="field"><label>{{ t('auth.password2') }}</label><input v-model="pw.new2" type="password" class="input" autocomplete="new-password" /></div>
      <div v-if="pwError" class="notice err small">{{ pwError }}</div>
      <div class="row"><span class="spacer" /><button class="btn primary" @click="changePw">{{ t('common.save') }}</button></div>
      <div class="card-title" style="margin-top: 12px">{{ t('settings.sessions') }}</div>
      <div v-for="s in sessions" :key="s.id_prefix" class="row small" style="border-bottom: 1px solid var(--border); padding: 6px 0">
        <code>{{ s.id_prefix }}</code><span class="ellipsis muted" style="flex: 1">{{ s.user_agent }}</span><span>{{ dateTime(s.last_seen, locale) }}</span>
        <button class="btn sm" @click="revoke(s.id_prefix)">{{ t('settings.revoke') }}</button>
      </div>
    </section>

    <section v-else-if="tab === 'about'" class="card stack narrow">
      <div class="card-title">GenomeDock {{ app.about?.version }}</div>
      <dl class="kv">
        <dt>License</dt><dd>{{ app.about?.license }}</dd>
        <dt>©</dt><dd>{{ app.about?.copyright }}</dd>
        <dt>{{ t('settings.source') }}</dt><dd><a href="#" @click.prevent="openExternal(app.about?.source_url ?? '')">{{ app.about?.source_url }}</a></dd>
        <dt>Platform</dt><dd>{{ app.about?.platform }} · {{ app.about?.mode }}</dd>
        <dt>DB schema</dt><dd>v{{ app.about?.schema_version }}</dd>
      </dl>
      <p class="small" style="margin: 0">{{ t('settings.license') }}</p>
      <p class="small muted" style="margin: 0">{{ t('settings.thirdParty') }}</p>
      <div class="notice warn small">{{ t('settings.disclaimer') }}</div>
    </section>
  </div>
</template>

<style scoped>
.narrow { max-width: 760px; }
.ai-entry, .ai-entry .row { min-width: 0; }
.ai-entry .row > div { min-width: 0; overflow-wrap: anywhere; }
.ai-node { display: grid; place-items: center; flex: none; width: 45px; height: 45px; border-radius: 15px; background: var(--violet-soft); color: var(--violet); }
.ai-entry h2 { font-size: 18px; margin: 0; }
.ai-entry p { font-size: 14px; color: var(--text-2); line-height: 1.65; margin: 4px 0 0; }
.ai-options { display: grid; gap: 10px; grid-template-columns: repeat(auto-fit, minmax(min(235px, 100%), 1fr)); }
.ai-options > div { padding: 16px; border-radius: 14px; border: 1px solid var(--border); background: var(--card-2); }
.ai-options svg { display: block; color: var(--primary); margin-bottom: 10px; }
.ai-entry .btn { min-height: 36px; height: auto; white-space: normal; padding-block: 7px; }
.engine-summary { justify-content: space-between; }
.engine-check[aria-disabled="true"] { cursor: progress; color: var(--text-2); background: var(--card-2); }
@media (max-width: 540px) {
  .engine-check { width: 100%; }
  .engine-table :is(th, td) { padding-inline: 4px; overflow-wrap: normal; }
  .engine-table :is(th, td):first-child { padding-left: 0; }
  .engine-table :is(th, td):last-child { padding-right: 0; }
  .engine-table .tag { white-space: normal; height: auto; min-height: 22px; padding: 2px 5px; }
}
</style>
