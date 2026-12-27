<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'
import {
  Orbit,
  ArrowLeftRight,
  FileCode2,
  BarChart3,
  BookUser,
  Users,
  Dna,
  Box,
  Database,
  Download,
  Folder,
  Heart,
  Home,
  ListChecks,
  Settings,
  ClipboardCheck,
  ShieldCheck,
} from 'lucide-vue-next'
import Logo from './Logo.vue'
import { useApp } from '../stores/app'
import { useLive } from '../stores/live'
import { bytes } from '../utils/format'

const props = defineProps<{ volumeTotal?: number | null; volumeAvailable?: number | null; open?: boolean }>()
defineEmits<{ navigate: [] }>()
const { t, locale } = useI18n()
const app = useApp()
const live = useLive()

const activeJobs = computed(
  () =>
    Object.values(live.jobs).filter((j) =>
      ['queued', 'running', 'verifying', 'cancel_requested', 'cancelling'].includes(j.state),
    ).length,
)
const sections = computed(() => [
  {
    title: locale.value === 'en' ? 'Workspace' : '工作空间',
    items: [
      { to: '/', icon: Home, label: t('nav.dashboard') },
      { to: '/files', icon: Folder, label: t('nav.files') },
      { to: '/convert', icon: ArrowLeftRight, label: t('nav.convert') },
      { to: '/references', icon: Database, label: t('nav.references') },
      { to: '/downloads', icon: Download, label: t('nav.downloads'), badge: live.downloads?.active || 0, soft: true },
      { to: '/jobs', icon: ListChecks, label: t('nav.jobs'), badge: activeJobs.value },
    ],
  },
  {
    title: locale.value === 'en' ? 'Analysis' : '分析与探索',
    items: [
      { to: '/explorer', icon: BarChart3, label: t('nav.explorer') },
      { to: '/studio', icon: Orbit, label: locale.value === 'en' ? 'Genome studio' : '基因组影室' },
      { to: '/profiles', icon: BookUser, label: t('nav.profiles') },
      { to: '/vcf', icon: FileCode2, label: locale.value === 'en' ? 'VCF workbench' : 'VCF 工作台' },
      { to: '/kinship', icon: Users, label: t('nav.kinship') },
      { to: '/personal', icon: ClipboardCheck, label: t('nav.personal') },
      { to: '/traits', icon: Dna, label: t('nav.traits') },
      { to: '/tools', icon: Box, label: t('nav.tools') },
    ],
  },
  {
    title: locale.value === 'en' ? 'System' : '系统',
    items: [{ to: '/settings', icon: Settings, label: t('nav.settings') }],
  },
])
const used = computed(() =>
  props.volumeTotal && props.volumeAvailable !== null && props.volumeAvailable !== undefined
    ? props.volumeTotal - props.volumeAvailable
    : null,
)
const pct = computed(() => (used.value !== null && props.volumeTotal ? used.value / props.volumeTotal : 0))
</script>

<template>
  <nav id="workspace-nav" :aria-label="locale === 'en' ? 'Navigation' : '主导航'" class="sidebar" :class="{ open }">
    <div class="brand">
      <Logo :size="36" />
      <div>
        <div class="bn">GenomeDock</div>

        <div class="bv">v{{ app.about?.version ?? '—' }}</div>
      </div>
    </div>
    <div class="menu-list">
      <section v-for="section in sections" :key="section.title">
        <h2>{{ section.title }}</h2>
        <router-link v-for="i in section.items" :key="i.to" :to="i.to" class="nav" @click="$emit('navigate')">
          <component :is="i.icon" :size="19" />
          <span class="ellipsis">{{ i.label }}</span>
          <span v-if="'badge' in i && i.badge" class="badge" :class="{ soft: 'soft' in i && i.soft }">{{
            i.badge
          }}</span>
        </router-link>
      </section>
      <router-link to="/sponsor" class="nav sponsor" @click="$emit('navigate')">
        <Heart :size="19" class="heart" />
        <span class="ellipsis">{{ t('nav.sponsor') }}</span>
        <span class="two">{{ t('sponsor.askAmount') }}</span>
      </router-link>
    </div>
    <div class="storage" v-if="used !== null">
      <div class="small muted">{{ locale === 'en' ? 'App data volume · used' : '应用数据所在盘 · 已用' }}</div>
      <div class="progress"><div :style="{ width: (pct * 100).toFixed(1) + '%' }" /></div>
      <div class="row small num">
        <span>{{ bytes(used) }} / {{ bytes(volumeTotal) }}</span
        ><span class="spacer" /><span>{{ (pct * 100).toFixed(0) }}%</span>
      </div>
      <div class="local small"><ShieldCheck :size="14" /> {{ t('app.localOnly') }}</div>
    </div>
  </nav>
</template>

<style scoped>
.sidebar {
  width: 232px;
  flex: none;
  background: var(--card);
  border-right: 1px solid var(--border);
  display: flex;
  flex-direction: column;
  gap: 0;
  padding: 0;
  height: 100vh;
  position: sticky;
  top: 0;
  overflow-y: auto;
}
.brand {
  display: flex;
  gap: 10px;
  align-items: center;
  padding: 0 20px;
  min-height: 65px;
  border-bottom: 1px solid var(--border);
}
.bn {
  font-size: 20px;
  font-weight: 750;
  color: var(--deep);
  line-height: 1.1;
}
.bt {
  font-size: 12.5px;
  color: var(--text);
}
.bv {
  font-size: 11px;
  color: var(--text-3);
}
.nav {
  display: flex;
  align-items: center;
  gap: 12px;
  padding: 8px 12px;
  border-radius: 10px;
  color: var(--text);
  font-weight: 500;
  font-size: 14px;
}
.nav:hover {
  background: var(--primary-soft);
  text-decoration: none;
}
.nav.router-link-exact-active,
.nav.router-link-active:not([href='/']) {
  background: var(--primary-soft);
  color: var(--primary);
}
.nav .tag {
  margin-left: auto;
  height: 18px;
  font-size: 10.5px;
  padding: 0 5px;
}
.badge {
  margin-left: auto;
  min-width: 20px;
  height: 20px;
  border-radius: 99px;
  background: var(--primary);
  color: var(--primary-ink);
  font-size: 12px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  padding: 0 6px;
  font-weight: 650;
}
.badge.soft {
  background: var(--success-soft);
  color: var(--success);
}
.nav.sponsor {
  margin-top: 6px;
  color: #d9467f;
  background: linear-gradient(90deg, rgba(255, 111, 174, 0.12), rgba(155, 123, 255, 0.12));
  border: 1px solid rgba(255, 111, 174, 0.28);
}
.nav.sponsor:hover,
.nav.sponsor.router-link-active {
  background: linear-gradient(90deg, rgba(255, 111, 174, 0.22), rgba(155, 123, 255, 0.22));
  color: #d9467f;
}
.nav.sponsor .heart {
  animation: beat 1.8s ease-in-out infinite;
}
.nav.sponsor .two {
  margin-left: auto;
  font-size: 12px;
  font-weight: 750;
  color: #b8791a;
  background: rgba(255, 209, 102, 0.25);
  border-radius: 99px;
  padding: 0 7px;
}
@keyframes beat {
  0%,
  60%,
  100% {
    transform: scale(1);
  }
  20% {
    transform: scale(1.22);
  }
  40% {
    transform: scale(0.95);
  }
}
@media (prefers-reduced-motion: reduce) {
  .nav.sponsor .heart {
    animation: none;
  }
}

.storage {
  display: flex;
  flex-direction: column;
  gap: 6px;
  padding: 14px 20px 16px;
  border-top: 1px solid var(--border);
}
.local {
  display: flex;
  align-items: center;
  gap: 6px;
  color: var(--success);
  margin-top: 6px;
}
@media (max-width: 1023px) {
  .sidebar {
    position: fixed;
    left: 0;
    top: 0;
    z-index: 60;
    transform: translateX(-100%);
    transition: transform 0.2s;
    box-shadow: var(--shadow-lg);
  }
  .sidebar.open {
    transform: none;
  }
}
.brand > div {
  display: flex;
  flex-direction: column;
  gap: 1px;
}
.brand svg {
  flex: none;
}
.bv {
  line-height: 1.1;
}
.bn {
  color: var(--text);
  letter-spacing: -0.65px;
  font-size: 19px;
}
.menu-list {
  padding: 0 13px 16px;
  flex: 1;
}
.menu-list h2 {
  margin: 16px 12px 6px;
  color: var(--text-3);
  font-weight: 550;
  font-size: 11.5px;
  letter-spacing: 0.08em;
}
.nav:not(.router-link-active, .sponsor) {
  color: var(--text-2);
}
.nav.router-link-exact-active {
  font-weight: 650;
}
.nav svg {
  flex-shrink: 0;
}
.storage .progress {
  height: 5px;
}
@media (min-width: 1024px) and (max-height: 885px) {
  .nav {
    padding-block: 6px;
  }
  .menu-list h2 {
    margin-block: 10px 4px;
  }
  .storage {
    padding-block: 10px;
  }
  .menu-list {
    padding-bottom: 10px;
  }
}
@media (min-width: 1024px) and (max-height: 750px) {
  .menu-list h2 {
    margin-block: 7px 2px;
  }
  .nav {
    padding-block: 5px;
  }
  .storage {
    gap: 3px;
  }
}
@media (max-width: 1023px) {
  .sidebar:not(.open) {
    visibility: hidden;
  }
  .sidebar {
    height: 100dvh;
  }
}
</style>
