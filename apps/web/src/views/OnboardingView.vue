<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<!-- First-run wizard: privacy promise → folders → engines → anonymous stats. -->
<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, shallowRef, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRouter } from 'vue-router'
import { FileArchive, Languages, ShieldCheck } from 'lucide-vue-next'
import WorkspaceHelix from '../components/WorkspaceHelix.vue'
import Logo from '../components/Logo.vue'
import UsagePanel from '../components/UsagePanel.vue'
import { api } from '../api/client'
import type { EngineSet, UsageStatus } from '../api/types'
import { useApp } from '../stores/app'
import { bytes } from '../utils/format'
import { minimapVersion } from '../utils/alignmentEngines'

interface Setup {
  mode: 'desktop' | 'server'
  data_dir: string
  public_dir: string
  allowed_roots: string[]
  volume_available: number | null
  volume_total: number | null
  engines: EngineSet
}

const { t, locale } = useI18n()
const l = (zh: string, en: string) => (locale.value === 'en' ? en : zh)
const router = useRouter()
const app = useApp()
const step = ref(0)
const title = ref<HTMLElement>()
const info = shallowRef<Setup>()
const loading = ref(false)
const saving = ref(false)
const saved = ref(false)
const navigated = ref(false)
const saveFailed = ref(false)
const switching = ref(false)
const switchFailed = ref(false)
const destination = ref('home')
const decided = ref(false)
const busy = computed(() => switching.value || loading.value || saving.value || navigated.value)
const engineNames = ['samtools', 'minimap2', 'bcftools', 'bgzip', 'tabix', 'aria2c'] as const
const mismatch = computed(() => {
  const mm = info.value?.engines.minimap2
  return mm?.ok && mm.version !== minimapVersion
})
const cramReady = computed(() => {
  const engines = info.value?.engines
  return engines?.samtools?.ok && engines.minimap2?.ok && !mismatch.value
})
const stepTitles = ['privacyTitle', 'dirsTitle', 'enginesTitle', 'statsTitle']
const abort = new AbortController()
const { signal } = abort

watch(() => app.usage?.offline, offline => {
  if (offline !== false) decided.value = false
})

async function load() {
  if (loading.value) return
  loading.value = true
  try {
    const data = await api.get<Setup>('/api/v1/onboarding', signal)
    if (signal.aborted || !data?.engines || !['desktop', 'server'].includes(data.mode)
      || typeof data.data_dir !== 'string' || typeof data.public_dir !== 'string'
      || (data.mode === 'server' && !Array.isArray(data.allowed_roots))
      || !engineNames.some(name => typeof data.engines[name]?.ok === 'boolean')
      || engineNames.some(name => data.engines[name] != null && typeof data.engines[name]?.ok !== 'boolean')) return
    // The router normally loaded the local service status already. A failed
    // bootstrap must not turn an unknown status into implied network consent.
    if (typeof app.usage?.offline !== 'boolean') {
      const usage = await api.get<UsageStatus>('/api/v1/usage-stats', signal)
      if (signal.aborted || typeof usage?.offline !== 'boolean') return
      app.usage = usage
    }
    if (signal.aborted) return
    info.value = data
    decided.value = !app.usage.offline && app.usage.decided === true && app.usage.enabled === true
  } catch {
    info.value = undefined
  } finally {
    loading.value = false
  }
}
onMounted(load)
onBeforeUnmount(() => abort.abort())

function move(by: 1 | -1) {
  if (!info.value || busy.value || saved.value || step.value + by < 0 || step.value + by > 3) return
  step.value += by
  saveFailed.value = false
  void nextTick(() => title.value?.focus())
}

async function finish() {
  if (!info.value || step.value !== 3 || busy.value || !app.usage || switchFailed.value) return
  saving.value = true
  saveFailed.value = false
  try {
    if (!saved.value) {
      const enabled = app.usage.offline === false && decided.value
      const response = await api.post<{ ok: boolean }>('/api/v1/onboarding', {
        usage_stats_enabled: enabled, language: locale.value, theme: app.theme,
      }, signal)
      if (signal.aborted || !app.usage) return
      if (response?.ok !== true) throw Error()
      app.usage = { ...app.usage, enabled: enabled && !app.usage.offline, decided: true }
      app.onboardingDone = true
      saved.value = true
    }
    const target = destination.value === 'home' ? '/' : { path: '/convert', query: { kind: destination.value } }
    if (await router.replace(target)) saveFailed.value = true
    else navigated.value = true
  } catch {
    saveFailed.value = true
  } finally {
    saving.value = false
  }
}
</script>

<template>
  <div class="wrap">
    <div class="card box stack">
      <div class="cover" aria-hidden="true"><WorkspaceHelix/></div>
      <div class="welcome"><Logo :size="44" /><div><h1>{{ t('onboard.welcome') }}</h1><div class="small muted">{{ t('app.slogan') }}</div></div>
        <button class="btn ghost icon-only" :aria-label="t('top.lang')" :disabled="saving || saved" @click="app.toggleLang()"><Languages :size="18" /></button></div>
      <div class="dots" aria-hidden="true"><span v-for="i in 4" :key="i" :class="{ on: step >= i - 1 }" /></div>
      <h2 ref="title" tabindex="-1">
        <ShieldCheck v-if="step === 0" :size="18" aria-hidden="true" />
        {{ t('onboard.' + stepTitles[step]) }}
        <span class="spacer" /><span class="num small muted">{{ step + 1 }} / 4</span>
      </h2>

      <template v-if="step === 0">
        <ul class="list"><li>{{ t('onboard.p1') }}</li><li>{{ t('onboard.p2') }}</li><li>{{ t('onboard.p3') }}</li></ul>
        <div class="notice warn small">{{ t('settings.disclaimer') }}</div>
      </template>

      <template v-else-if="step === 1 && info">
        <dl class="kv">
          <dt>{{ t('settings.dataDir') }}</dt><dd class="mono">{{ info.data_dir }}</dd>
          <dt>{{ t('settings.publicDir') }}</dt><dd class="mono">{{ info.public_dir }}</dd>
          <template v-if="info.mode === 'server'"><dt>{{ t('settings.roots') }}</dt><dd class="mono">{{ info.allowed_roots.join(', ') || '—' }}</dd></template>
          <dt>{{ t('dash.volume') }}</dt><dd class="num">{{ bytes(info.volume_available) }} / {{ bytes(info.volume_total) }}</dd>
        </dl>
      </template>

      <template v-else-if="step === 2 && info">
        <ul class="engines">
          <li v-for="k in engineNames" :key="k" class="eng">
            <b>{{ k === 'minimap2' ? 'Minimap2' : k }}</b>
            <span class="muted small">{{ info.engines[k]?.version ?? '—' }}</span>
            <span v-if="k === 'minimap2' && mismatch" class="tag warn">{{ l('版本不符', 'Wrong version') }}</span>
            <span v-else-if="info.engines[k]?.ok" class="tag ok">{{ t('onboard.ready') }}</span>
            <span v-else class="tag gray">{{ l('不可用', 'Unavailable') }}</span>
          </li>
        </ul>
        <section class="archive" data-test="archive-guide">
          <h3><FileArchive :size="17" aria-hidden="true" />{{ t('nav.convert') }} → {{ l('FASTQ 归档与压缩', 'Pack FASTQ reads') }}</h3>
          <p>{{ l('ZIP 原样保存 FASTQ，无需工具或参考文件。', 'ZIP keeps your FASTQ files unchanged. No tools or reference needed.') }}</p>
          <p v-if="cramReady">{{ l('CRAM 工具已就绪。请在归档页选择已验证的本地 FASTA，或就地导入并验证。', 'CRAM tools are ready. Select a verified local FASTA on the packing page or import and verify one there.') }}</p>
          <p v-else>{{ l(
            `CRAM 需要 Minimap2 ${minimapVersion} 和 samtools。可先用 ZIP，稍后在设置中重新检测工具，再到归档页选择已验证的本地 FASTA。`,
            `CRAM requires Minimap2 ${minimapVersion} and samtools. Use ZIP now, then recheck tools in Settings and select a verified local FASTA on the packing page.`,
          ) }}</p>
        </section>
      </template>

      <template v-else-if="step === 3">
        <p v-if="!switchFailed && !switching && app.usage?.offline" class="notice">{{ l('已离线，NKN 统计已关闭。可直接完成向导，在本机或 NAS 归档。恢复联网后，统计仍需另行开启。', 'Offline. NKN statistics are off. Finish setup to archive on this device or NAS. Statistics stay off when you reconnect.') }}</p>
        <p v-else-if="!switchFailed && !switching && app.usage" class="small muted">{{ t('onboard.statsAsk') }}</p>
        <UsagePanel compact :choice="decided" :disabled="saving || saved" @decided="decided = $event" @pending="switching = $event" @uncertain="switchFailed = $event" />
        <label class="target">
          {{ l('完成后打开', 'Open after setup') }}
          <select v-model="destination" class="select" :disabled="busy || saved">
            <option value="home">{{ t('nav.dashboard') }}</option>
            <option value="reads_pack">{{ l('FASTQ 归档与压缩', 'Pack FASTQ reads') }}</option>
            <option value="instrument_zip">{{ l('仪器目录归档', 'Instrument files') }}</option>
          </select>
        </label>
      </template>

      <div v-if="loading" role="status">{{ l('正在检查本地目录与工具…', 'Checking local folders and tools…') }}</div>
      <div v-else-if="!info || !app.usage" class="notice err row retry" role="alert">
        {{ l('无法确认目录、工具或隐私设置。请检查本地服务后重试。', 'Could not confirm folders, tools or privacy settings. Check the local service and retry.') }}
        <button class="btn" @click="load">{{ t('common.retry') }}</button>
      </div>
      <div v-if="saveFailed" class="notice err" role="alert">
        {{ saved ? l('设置已保存，请重试打开页面。', 'Settings saved. Try opening the page again.') : l('未能确认设置已保存，请重试。', 'Could not confirm settings were saved. Please retry.') }}
      </div>
      <div class="row actions">
        <button v-if="step > 0" class="btn" :disabled="busy || saved || switchFailed" @click="move(-1)">{{ t('common.back') }}</button>
        <span class="spacer" />
        <button v-if="step < 3" class="btn primary" :disabled="busy || !info || !app.usage" @click="move(1)">{{ t('common.next') }}</button>
        <button v-else class="btn primary" :disabled="busy || !app.usage || switchFailed" @click="finish">{{ saving ? t('common.loading') : saveFailed ? t('common.retry') : t('onboard.finish') }}</button>
      </div>
    </div>
  </div>
</template>

<style scoped>
.wrap { min-height: 100vh; display: flex; align-items: center; justify-content: center; padding: 16px; }
.box { width: min(640px, 100%); padding: 28px; overflow-wrap: anywhere; }
.welcome { display: grid; grid-template-columns: auto minmax(0, 1fr) auto; gap: 10px; align-items: center; }
h1 { font-size: 20px; line-height: 1.3; }
h2, h3 { display: flex; align-items: center; gap: 6px; font-size: 17px; }
h2 { scroll-margin-block: 18px; }
h2 .num { flex: none; }
h2:focus-visible { outline: 2px solid var(--primary); outline-offset: 4px; }
h3 { font-size: 14px; color: var(--primary); }
h3 svg { flex: none; }
p { margin: 0; }
.list { margin: 0; padding-left: 20px; display: flex; flex-direction: column; gap: 6px; }
.dots { display: flex; gap: 6px; }
.dots span { flex: 1; height: 4px; border-radius: 99px; background: var(--border); }
.dots span.on { background: var(--primary); }
.engines { margin: 0; padding: 0; list-style: none; }
.eng { display: grid; grid-template-columns: 104px minmax(0, 1fr) auto; gap: 8px; align-items: center; padding: 7px 0; border-bottom: 1px solid var(--border); }
.archive { display: grid; gap: 5px; padding: 14px; background: var(--primary-soft); border-radius: var(--radius-sm); font-size: 13px; }
.target { display: flex; gap: 12px; align-items: center; justify-content: space-between; padding-top: 12px; border-top: 1px solid var(--border); }
.target .select { flex: 1; max-width: 270px; }
.actions, .retry { flex-wrap: wrap; }
.actions .btn { min-height: 42px; height: auto; white-space: normal; }
.wrap {background:radial-gradient(ellipse at top,var(--primary-soft),transparent 75%),var(--bg)}
.box {box-shadow:var(--shadow-lg);border-radius:20px;gap:16px}
.cover {position:relative;isolation:isolate;overflow:hidden;height:105px;margin:-28px -28px 6px;border-radius:20px 20px 0 0;background:linear-gradient(110deg,#101f45,#11376b 55%,#1c2765)}
.cover :deep(canvas){right:0;width:100%;mask-image:none}
.box .btn.primary,.box .input {min-height:42px}
@media(max-width:540px){
  .box { padding: 20px; }
  .cover { margin: -20px -20px 0; height: 84px; }
  h1 { font-size: 17px; }
  .eng { grid-template-columns: minmax(0,1fr) auto; gap: 2px 6px; }
  .eng .tag { grid-column: 2; grid-row: 1 / span 2; }
  .box dl.kv { grid-template-columns: minmax(0,1fr); }
  .target { display: grid; grid-template-columns: minmax(0,1fr); gap: 6px; }
  .target .select { max-width: 100%; }
}
</style>
