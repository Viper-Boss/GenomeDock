<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { computed, ref, watch, nextTick, onBeforeUnmount } from 'vue'
import { useRoute } from 'vue-router'
import { useI18n } from 'vue-i18n'
import { WifiOff } from 'lucide-vue-next'
import Sidebar from './components/Sidebar.vue'
import Topbar from './components/Topbar.vue'
import ResourceMonitor from './components/ResourceMonitor.vue'
import Toasts from './components/Toasts.vue'
import Logo from './components/Logo.vue'
import { isTauri } from './utils/desktop'
import { useLive } from './stores/live'
import { useApp } from './stores/app'
import { api } from './api/client'
import type { Dashboard } from './api/types'

const route = useRoute()
const { t, locale } = useI18n()
const native = isTauri()
const live = useLive()
const app = useApp()
const bare = computed(() => !!route.meta.bare)
const menu = ref(false)
const desktop = window.matchMedia('(min-width: 1024px)')
function closeMenu() {
  menu.value = false
}
desktop.addEventListener('change', closeMenu)
onBeforeUnmount(() => desktop.removeEventListener('change', closeMenu))
watch(() => route.fullPath, closeMenu)
watch(menu, async (opened) => {
  await nextTick()
  document
    .querySelector<HTMLElement>(opened ? '#workspace-nav .router-link-active' : '.topbar .burger')
    ?.focus()
})
const vol = ref<{ total: number | null; avail: number | null }>({ total: null, avail: null })

async function loadVolume() {
  const session = app.auth
  if (!session?.authenticated || !route.matched.length || bare.value) {
    vol.value = { total: null, avail: null }
    return
  }
  try {
    const d = await api.get<Dashboard>('/api/v1/dashboard')
    if (app.auth !== session) return
    vol.value = { total: d.volume_total, avail: d.volume_available }
  } catch {
    /* ignore */
  }
}
watch(() => [route.path, route.matched.length, live.filesTick, app.auth?.authenticated], loadVolume, { immediate: true })
</script>

<template>
  <Toasts />
  <router-view v-if="bare && (route.meta.public || app.auth?.authenticated)" />
  <div v-else-if="native && !route.matched.length" class="starting" role="status">
    <Logo :size="32" />
    {{ locale === 'en' ? 'Connecting to GenomeDock on this computer…' : '正在连接本机 GenomeDock 服务…' }}
  </div>
  <div v-else-if="app.auth?.authenticated && route.matched.length" class="shell" @keydown.esc="menu = false">
    <Sidebar :volume-total="vol.total" :volume-available="vol.avail" :open="menu" @navigate="menu = false" />
    <div v-if="menu" class="scrim" @click="menu = false" />
    <main class="main" :inert="menu">
      <Topbar :expanded="menu" @menu="menu = !menu" />
      <div v-if="!live.connected" class="offline notice warn"><WifiOff :size="16" /> {{ t('common.offline') }}</div>
      <router-view />
    </main>
    <ResourceMonitor />
  </div>
</template>

<style scoped>
.starting {
  display: flex;
  min-height: 100vh;
  padding: 24px;
  align-items: center;
  justify-content: center;
  gap: 12px;
  color: var(--text-2);
}
.shell {
  display: flex;
  min-height: 100vh;
}
.main {
  flex: 1;
  min-width: 0;
  display: flex;
  flex-direction: column;
}
.offline {
  margin: 0 24px;
}
.scrim {
  position: fixed;
  inset: 0;
  background: rgba(0, 0, 0, 0.35);
  z-index: 55;
}
</style>
