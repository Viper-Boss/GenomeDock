<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRouter } from 'vue-router'
import { CircleHelp, Languages, LogOut, Menu, Moon, Search, Sparkles, Sun, SunMoon } from 'lucide-vue-next'
import { useApp } from '../stores/app'
import { api } from '../api/client'
import UsageBadge from './UsageBadge.vue'
import CommandPalette from './CommandPalette.vue'
import { openExternal } from '../utils/desktop'

defineProps<{ expanded: boolean; preparing?: boolean }>()
defineEmits<{ menu: []; assistant: [] }>()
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
const user = computed(() =>
  app.auth?.mode === 'server' ? app.auth?.username || 'admin' : t('top.thisDevice'),
)
const signingOut = ref(false)
async function logout() {
  if (signingOut.value) return
  signingOut.value = true
  try {
    await api.post('/api/v1/auth/logout')
    await router.replace('/login')
  } catch {
    app.toast(
      locale.value === 'en'
        ? 'Could not confirm sign-out. Reconnect and try again.'
        : '退出状态未确认，请连接服务后重试。',
      'err',
    )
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
    <button
      type="button"
      class="ai-switch"
      data-test="assistant-open"
      :title="locale === 'en' ? 'AI autopilot' : 'AI 全自动接管模式'"
      :aria-label="locale === 'en' ? 'AI autopilot' : 'AI 全自动接管模式'"
      :disabled="preparing"
      @click="$emit('assistant')"
    >
      <Sparkles :size="17" aria-hidden="true" />
      <span class="long-ai">{{ locale === 'en' ? 'AI autopilot' : 'AI 接管模式' }}</span>
      <span class="short-ai">AI</span>
    </button>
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
.ai-switch {
  position: relative;
  display: inline-flex;
  flex: none;
  align-items: center;
  justify-content: center;
  gap: 7px;
  border: 1px solid transparent;
  border-radius: 13px;
  padding: 0 14px;
  height: 38px;
  font: inherit;
  font-size: 13px;
  font-weight: 650;
  color: var(--primary-hover);
  background:
    linear-gradient(115deg, var(--primary-soft), var(--violet-soft)) padding-box,
    linear-gradient(128deg, #68cdff, #9675f8 70%, #bd9dff) border-box;
  cursor: pointer;
  box-shadow: 0 3px 12px #6a6ee819;
  transition:
    transform 0.2s,
    box-shadow 0.2s;
}
.ai-switch svg {
  color: var(--violet);
}
.ai-switch:hover {
  transform: translateY(-2px);
  box-shadow: 0 5px 16px #5b69dd33;
}
.ai-switch:disabled {
  cursor: progress;
}
.short-ai {
  display: none;
}
@media (max-width: 1240px) {
  .topbar {
    padding-inline: 14px;
  }
  .search {
    flex: 1 1 240px;
  }
}
@media (max-width: 1060px) {
  .long-ai {
    display: none;
  }
  .short-ai {
    display: inline;
  }
  .ai-switch {
    padding: 0 9px;
  }
}
@media (max-width: 720px) {
  .topbar {
    padding-inline: 8px;
  }
  .search {
    flex: 0 0 36px;
  }
}
@media (max-width: 404px) {
  .short-ai,
  .user .avatar {
    display: none;
  }
  .ai-switch {
    padding: 0 7px;
  }
  .topbar {
    gap: 3px;
    padding-inline: 5px;
  }
  .topbar > button.icon-only {
    width: 32px;
  }
  .topbar .search {
    flex-basis: 32px;
    padding: 0 7px;
  }
}
@media (prefers-reduced-motion: reduce) {
  .ai-switch:hover {
    transform: none;
  }
}
</style>
