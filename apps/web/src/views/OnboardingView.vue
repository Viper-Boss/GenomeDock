<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<!-- First-run wizard: privacy promise → folders → engines → anonymous stats. -->
<script setup lang="ts">
import { onMounted, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRouter } from 'vue-router'
import { Languages, ShieldCheck } from 'lucide-vue-next'
import WorkspaceHelix from '../components/WorkspaceHelix.vue'
import Logo from '../components/Logo.vue'
import UsagePanel from '../components/UsagePanel.vue'
import { api } from '../api/client'
import { useApp } from '../stores/app'
import { bytes } from '../utils/format'

const { t, locale } = useI18n()
const router = useRouter()
const app = useApp()
const step = ref(0)
const info = ref<any>(null)
const decided = ref(false)

onMounted(async () => {
  try {
    info.value = await api.get('/api/v1/onboarding')
    decided.value = !!app.usage?.decided && app.usage.enabled === true
  } catch (e) {
    app.fail(e)
  }
})

async function finish() {
  try {
    await api.post('/api/v1/onboarding', { usage_stats_enabled: app.usage?.offline ? false : decided.value, language: locale.value, theme: app.theme })
    app.onboardingDone = true
    router.replace('/')
  } catch (e) {
    app.fail(e)
  }
}
</script>

<template>
  <div class="wrap">
    <div class="card box stack">
      <div class="cover"><WorkspaceHelix/></div>
      <div class="row"><Logo :size="44" /><div><b style="font-size: 20px">{{ t('onboard.welcome') }}</b><div class="small muted">{{ t('app.slogan') }}</div></div>
        <span class="spacer" /><button class="btn ghost icon-only" :aria-label="t('top.lang')" @click="app.toggleLang()" ><Languages :size="18" /></button></div>
      <div class="dots"><span v-for="i in 4" :key="i" :class="{ on: step >= i - 1 }" /></div>

      <template v-if="step === 0">
        <h3><ShieldCheck :size="18" /> {{ t('onboard.privacyTitle') }}</h3>
        <ul class="list"><li>{{ t('onboard.p1') }}</li><li>{{ t('onboard.p2') }}</li><li>{{ t('onboard.p3') }}</li></ul>
        <div class="notice warn small">{{ t('settings.disclaimer') }}</div>
      </template>

      <template v-else-if="step === 1 && info">
        <h3>{{ t('onboard.dirsTitle') }}</h3>
        <dl class="kv">
          <dt>{{ t('settings.dataDir') }}</dt><dd class="mono">{{ info.data_dir }}</dd>
          <dt>{{ t('settings.publicDir') }}</dt><dd class="mono">{{ info.public_dir }}</dd>
          <template v-if="info.mode === 'server'"><dt>{{ t('settings.roots') }}</dt><dd class="mono">{{ info.allowed_roots.join(', ') || '—' }}</dd></template>
          <dt>{{ t('dash.volume') }}</dt><dd class="num">{{ bytes(info.volume_available) }} / {{ bytes(info.volume_total) }}</dd>
        </dl>
      </template>

      <template v-else-if="step === 2 && info">
        <h3>{{ t('onboard.enginesTitle') }}</h3>
        <div v-for="k in ['bcftools', 'samtools', 'bgzip', 'tabix', 'aria2c']" :key="k" class="row eng">
          <b>{{ k }}</b><span class="muted small">{{ info.engines[k].version ?? '' }}</span><span class="spacer" />
          <span class="tag" :class="info.engines[k].ok ? 'ok' : 'err'">{{ info.engines[k].ok ? t('onboard.ready') : t('onboard.missing') }}</span>
        </div>
      </template>

      <template v-else-if="step === 3">
        <h3>{{ t('onboard.statsTitle') }}</h3>
        <p class="small muted" style="margin: 0">{{ t('onboard.statsAsk') }}</p>
        <UsagePanel compact @decided="(v) => (decided = v)" />
      </template>

      <div class="row">
        <button v-if="step > 0" class="btn" @click="step--">{{ t('common.back') }}</button>
        <span class="spacer" />
        <button v-if="step < 3" class="btn primary" @click="step++">{{ t('common.next') }}</button>
        <button v-else class="btn primary" @click="finish">{{ t('onboard.finish') }}</button>
      </div>
    </div>
  </div>
</template>

<style scoped>
.wrap { min-height: 100vh; display: flex; align-items: center; justify-content: center; padding: 16px; }
.box { width: min(640px, 100%); padding: 28px; }
h3 { display: flex; align-items: center; gap: 6px; font-size: 17px; }
.list { margin: 0; padding-left: 20px; display: flex; flex-direction: column; gap: 6px; }
.dots { display: flex; gap: 6px; }
.dots span { flex: 1; height: 4px; border-radius: 99px; background: var(--border); }
.dots span.on { background: var(--primary); }
.eng { padding: 8px 0; border-bottom: 1px solid var(--border); }
.wrap {background:radial-gradient(ellipse at top,var(--primary-soft),transparent 75%),var(--bg)}
.box {box-shadow:var(--shadow-lg);border-radius:20px;gap:16px}
.cover {position:relative;isolation:isolate;overflow:hidden;height:105px;margin:-28px -28px 6px;border-radius:20px 20px 0 0;background:linear-gradient(110deg,#101f45,#11376b 55%,#1c2765)}
.cover :deep(canvas){right:0;width:100%;mask-image:none}
.box .btn.primary,.box .input {min-height:42px}
@media(max-width:540px){.box{padding:20px}.cover{margin:-20px -20px 0;height:84px}.box .row{flex-wrap:wrap}.eng{overflow-wrap:anywhere}.box dl.kv{grid-template-columns:minmax(0,1fr)}}
</style>
