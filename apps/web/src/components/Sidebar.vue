<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'
import { ArrowLeftRight, BarChart3, BookUser, Users, Dna, Box, Database, Download, Folder, Heart, Home, ListChecks, Settings, ShieldCheck } from 'lucide-vue-next'
import Logo from './Logo.vue'
import { useApp } from '../stores/app'
import { useLive } from '../stores/live'
import { bytes } from '../utils/format'

const props = defineProps<{ volumeTotal?: number | null; volumeAvailable?: number | null; open?: boolean }>()
defineEmits<{ navigate: [] }>()
const { t } = useI18n()
const app = useApp()
const live = useLive()

const activeJobs = computed(
  () => Object.values(live.jobs).filter((j) => ['queued', 'running', 'verifying', 'cancel_requested', 'cancelling'].includes(j.state)).length,
)
const items = computed(() => [
  { to: '/', icon: Home, label: t('nav.dashboard') },
  { to: '/files', icon: Folder, label: t('nav.files') },
  { to: '/convert', icon: ArrowLeftRight, label: t('nav.convert') },
  { to: '/references', icon: Database, label: t('nav.references') },
  { to: '/downloads', icon: Download, label: t('nav.downloads'), badge: live.downloads?.active || 0, soft: true },
  { to: '/jobs', icon: ListChecks, label: t('nav.jobs'), badge: activeJobs.value },
  { to: '/explorer', icon: BarChart3, label: t('nav.explorer') },
  { to: '/profiles', icon: BookUser, label: t('nav.profiles') },
  { to: '/kinship', icon: Users, label: t('nav.kinship') },
  { to: '/traits', icon: Dna, label: t('nav.traits') },
  { to: '/tools', icon: Box, label: t('nav.tools') },
  { to: '/settings', icon: Settings, label: t('nav.settings') },
])
const used = computed(() => (props.volumeTotal && props.volumeAvailable !== null && props.volumeAvailable !== undefined ? props.volumeTotal - props.volumeAvailable : null))
const pct = computed(() => (used.value !== null && props.volumeTotal ? used.value / props.volumeTotal : 0))
</script>

<template>
  <nav class="sidebar" :class="{ open }">
    <div class="brand">
      <Logo :size="40" />
      <div>
        <div class="bn">GenomeDock</div>
        <div class="bt">{{ t('app.tagline') }}</div>
        <div class="bv">v{{ app.about?.version ?? '' }}</div>
      </div>
    </div>
    <router-link v-for="i in items" :key="i.to" :to="i.to" class="nav" @click="$emit('navigate')">
      <component :is="i.icon" :size="19" />
      <span class="ellipsis">{{ i.label }}</span>
      <span v-if="i.badge" class="badge" :class="{ soft: i.soft }">{{ i.badge }}</span>
    </router-link>
    <router-link to="/sponsor" class="nav sponsor" @click="$emit('navigate')">
      <Heart :size="19" class="heart" />
      <span class="ellipsis">{{ t('nav.sponsor') }}</span>
      <span class="two">{{ t('sponsor.askAmount') }}</span>
    </router-link>
    <div class="spacer" />
    <div class="storage">
      <div class="small muted">{{ t('dash.volume') }}</div>
      <div class="progress" :title="t('dash.volume')"><div :style="{ width: (pct * 100).toFixed(1) + '%' }" /></div>
      <div class="row small num">
        <span>{{ bytes(used) }} / {{ bytes(volumeTotal) }}</span><span class="spacer" /><span>{{ (pct * 100).toFixed(0) }}%</span>
      </div>
      <div class="local small"><ShieldCheck :size="14" /> {{ t('app.localOnly') }}</div>
    </div>
  </nav>
</template>

<style scoped>
.sidebar { width: 240px; flex: none; background: var(--card); border-right: 1px solid var(--border); display: flex; flex-direction: column; gap: 4px; padding: 18px 14px; height: 100vh; position: sticky; top: 0; overflow-y: auto; }
.brand { display: flex; gap: 10px; align-items: center; padding: 0 6px 16px; }
.bn { font-size: 20px; font-weight: 750; color: var(--deep); line-height: 1.1; }
.bt { font-size: 12.5px; color: var(--text); }
.bv { font-size: 11px; color: var(--text-3); }
.nav { display: flex; align-items: center; gap: 12px; padding: 10px 12px; border-radius: 10px; color: var(--text); font-weight: 550; font-size: 15px; }
.nav:hover { background: var(--primary-soft); text-decoration: none; }
.nav.router-link-exact-active, .nav.router-link-active:not([href="/"]) { background: var(--primary-soft); color: var(--primary); }
.nav .tag { margin-left: auto; height: 18px; font-size: 10.5px; padding: 0 5px; }
.badge { margin-left: auto; min-width: 20px; height: 20px; border-radius: 99px; background: var(--primary); color: var(--primary-ink); font-size: 12px; display: inline-flex; align-items: center; justify-content: center; padding: 0 6px; font-weight: 650; }
.badge.soft { background: var(--success-soft); color: var(--success); }
.nav.sponsor { margin-top: 6px; color: #d9467f; background: linear-gradient(90deg, rgba(255, 111, 174, .12), rgba(155, 123, 255, .12)); border: 1px solid rgba(255, 111, 174, .28); }
.nav.sponsor:hover, .nav.sponsor.router-link-active { background: linear-gradient(90deg, rgba(255, 111, 174, .22), rgba(155, 123, 255, .22)); color: #d9467f; }
.nav.sponsor .heart { animation: beat 1.8s ease-in-out infinite; }
.nav.sponsor .two { margin-left: auto; font-size: 12px; font-weight: 750; color: #b8791a; background: rgba(255, 209, 102, .25); border-radius: 99px; padding: 0 7px; }
@keyframes beat { 0%, 60%, 100% { transform: scale(1); } 20% { transform: scale(1.22); } 40% { transform: scale(.95); } }
@media (prefers-reduced-motion: reduce) { .nav.sponsor .heart { animation: none; } }
.spacer { flex: 1; min-height: 12px; }
.storage { display: flex; flex-direction: column; gap: 6px; padding: 10px 8px 0; }
.local { display: flex; align-items: center; gap: 6px; color: var(--success); margin-top: 6px; }
@media (max-width: 1023px) {
  .sidebar { position: fixed; left: 0; top: 0; z-index: 60; transform: translateX(-100%); transition: transform .2s; box-shadow: var(--shadow-lg); }
  .sidebar.open { transform: none; }
}
</style>
