<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRouter } from 'vue-router'
import { CircleHelp, Languages, LogOut, Menu, Moon, Search, Sun, SunMoon } from 'lucide-vue-next'
import { useApp } from '../stores/app'
import { api } from '../api/client'
import UsageBadge from './UsageBadge.vue'
import CommandPalette from './CommandPalette.vue'
import { openExternal } from '../utils/desktop'

defineProps<{ expanded: boolean }>()
defineEmits<{ menu: [] }>()
const { t, locale } = useI18n()
const app = useApp()
const router = useRouter()
const palette = ref(false)
const search = ref<HTMLButtonElement>()
function closeSearch() {
  palette.value = false
  search.value?.focus()
}

function onKey(e: KeyboardEvent) {
  if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'k') {
    e.preventDefault()
    if (!document.querySelector('.main[inert]')) palette.value = true
  }
}
onMounted(() => document.addEventListener('keydown', onKey))
onBeforeUnmount(() => document.removeEventListener('keydown', onKey))

const themeIcon = computed(() => (app.theme === 'light' ? Sun : app.theme === 'dark' ? Moon : SunMoon))
function cycleTheme() {
  const next = app.theme === 'system' ? 'light' : app.theme === 'light' ? 'dark' : 'system'
  app.setTheme(next)
}
const user = computed(() => (app.auth?.mode === 'server' ? app.auth?.username || 'admin' : t('top.thisDevice')))
const signingOut = ref(false)
async function logout() {
  if (signingOut.value) return
  signingOut.value = true
  try {
    await api.post('/api/v1/auth/logout')
    await router.replace('/login')
  } catch {
    app.toast(locale.value === 'en' ? 'Could not confirm sign-out. Reconnect and try again.' : '退出状态未确认，请连接服务后重试。', 'err')
  } finally {
    signingOut.value = false
  }
}
</script>

<template>
  <header class="topbar">
    <button
      class="btn ghost icon-only burger"
      :aria-label="locale === 'en' ? 'Menu' : '菜单'"
      :aria-expanded="expanded"
      aria-controls="workspace-nav"
      @click="$emit('menu')"
    >
      <Menu :size="20" />
    </button>
    <button ref="search" class="search" :aria-label="t('top.search')" @click="palette = true">
      <Search :size="16" /><span class="ellipsis">{{ t('top.search') }}</span
      ><kbd>Ctrl K</kbd>
    </button>
    <span class="spacer" />
    <UsageBadge />
    <button class="btn ghost icon-only" :title="t('top.theme')" @click="cycleTheme">
      <component :is="themeIcon" :size="19" />
    </button>
    <button class="btn ghost icon-only" :title="t('top.lang')" @click="app.toggleLang()">
      <Languages :size="19" />
    </button>
    <button
      class="btn ghost icon-only hide-sm"
      :title="t('top.help')"
      @click="openExternal('https://github.com/Viper-Boss/GenomeDock/blob/main/docs/USER_GUIDE.md')"
    >
      <CircleHelp :size="19" />
    </button>
    <div class="user">
      <span class="avatar">{{ user.slice(0, 1).toUpperCase() }}</span>
      <span class="hide-sm ellipsis">{{ user }}</span>
      <button
        v-if="app.auth?.mode === 'server'"
        class="btn ghost sm icon-only"
        :title="t('top.logout')"
        :disabled="signingOut"
        @click="logout"
      >
        <LogOut :size="16" />
      </button>
    </div>
    <Teleport to="body"><CommandPalette v-if="palette" @close="closeSearch" /></Teleport>
  </header>
</template>

<style scoped>
.topbar {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 12px 24px;
  position: sticky;
  top: 0;
  z-index: 30;
  background: var(--card);
  border-bottom: 1px solid var(--border);
  min-height: 65px;
}
.search {
  display: flex;
  align-items: center;
  gap: 8px;
  height: 38px;
  width: min(440px, 45vw);
  padding: 0 10px;
  border-radius: 10px;
  border: 1px solid var(--border);
  background: var(--card-2);
  color: var(--text-2);
  min-width: 0;
  cursor: text;
  font: inherit;
}
.search span {
  flex: 1;
  text-align: left;
}
kbd {
  font-family: var(--mono);
  font-size: 11px;
  border: 1px solid var(--border);
  border-radius: 5px;
  padding: 1px 5px;
  color: var(--text-2);
  background: var(--card-2);
}
.user {
  display: flex;
  align-items: center;
  gap: 8px;
  margin-left: 6px;
  max-width: 180px;
}
.avatar {
  width: 32px;
  height: 32px;
  border-radius: 50%;
  background: var(--primary);
  color: var(--primary-ink);
  display: flex;
  align-items: center;
  justify-content: center;
  font-weight: 700;
  flex: none;
}
.burger {
  display: none;
}
@media (max-width: 1023px) {
  .burger {
    display: inline-flex;
  }
}
@media (max-width: 720px) {
  .hide-sm {
    display: none;
  }
  .topbar {
    padding: 10px 16px;
  }
  .search {
    width: auto;
    flex: 0 0 38px;
  }
  .search span,
  .search kbd {
    display: none;
  }
}
.user {
  min-width: 0;
}
.topbar > button.icon-only,
.avatar {
  flex-shrink: 0;
}
@media (max-width: 960px) {
  .search {
    flex: 1;
  }
  .spacer {
    display: none;
  }
  .user {
    max-width: 120px;
  }
}
@media (max-width: 720px) {
  .topbar {
    gap: 5px;
    padding-inline: 10px;
    min-height: 58px;
  }
  .user {
    margin: 0;
  }
  .search {
    flex: 0 0 38px;
  }
  .spacer {
    display: block;
  }
}
</style>
