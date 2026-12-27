<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { computed, ref, watch, provide, nextTick, onBeforeUnmount, shallowRef, type Component } from 'vue'
import { useRoute } from 'vue-router'
import { useI18n } from 'vue-i18n'
import { WifiOff } from 'lucide-vue-next'
import FlipStage from './components/assistant/FlipStage.vue'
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
watch(() => [route.path, route.matched.length, live.filesTick, app.auth?.authenticated], loadVolume, {
  immediate: true,
})
const desk = ref<HTMLDivElement>()
const assistant = shallowRef<Component>()
const turning = ref<'enter' | 'leave' | ''>('')
const chat = ref<{ openSettings: () => void }>()
let configure = false
provide('genomedock.openAssistantSettings', () => flip(true, true))
const active = ref(false)
const preparing = ref(false)
const language = computed(() => locale.value === 'en')
let y = 0
let seq = 0
let timer: number | undefined
let locked = false
let previousOverflow = ''
let motion: MediaQueryList | undefined

function releasePage(restore: boolean) {
  if (!locked) return
  document.documentElement.style.overflow = previousOverflow
  locked = false
  if (restore) window.scrollTo({ top: y, behavior: 'instant' })
}
function stopStage() {
  window.clearTimeout(timer)
  motion?.removeEventListener('change', finishFlip)
  seq++
  turning.value = ''
  active.value = false
  preparing.value = false
  assistant.value = undefined
  releasePage(false)
}
watch([() => app.auth, () => route.fullPath], stopStage, { flush: 'sync' })
onBeforeUnmount(stopStage)

function finishFlip() {
  if (!turning.value) return
  const expected = seq
  window.clearTimeout(timer)
  motion?.removeEventListener('change', finishFlip)
  turning.value = ''
  if (!active.value) assistant.value = undefined
  void nextTick(() => {
    if (expected !== seq) return
    if (!active.value) releasePage(true)
    document
      .querySelector<HTMLElement>(
        active.value
          ? '#assistant-heading'
          : configure
            ? '[data-test=assistant-configure]'
            : '[data-test=assistant-open]',
      )
      ?.focus({ preventScroll: true })
    if (active.value && configure) chat.value?.openSettings()
  })
}
async function flip(enter: boolean, setup = false) {
  if (turning.value || preparing.value || active.value === enter || !app.auth?.authenticated) return
  const id = ++seq
  if (enter) {
    configure = setup
    preparing.value = true
    try {
      const { default: workspace } = await import('./views/AssistantView.vue')
      if (id !== seq) return
      assistant.value = workspace
    } catch {
      if (id === seq)
        app.toast(
          language.value ? 'Could not open the assistant. Please retry.' : '对话界面加载失败，请重试。',
          'err',
        )
      return
    } finally {
      if (id === seq) preparing.value = false
    }
    y = window.scrollY
    previousOverflow = document.documentElement.style.overflow
    document.documentElement.style.overflow = 'hidden'
    locked = true
    menu.value = false
    ;(document.activeElement as HTMLElement | null)?.blur()
  }
  motion = window.matchMedia('(prefers-reduced-motion: reduce)')
  turning.value = enter ? 'enter' : 'leave'
  active.value = enter
  await nextTick()
  if (id !== seq) return
  if (desk.value) desk.value.scrollTop = y
  if (motion.matches) finishFlip()
  else {
    motion.addEventListener('change', finishFlip)
    // A hidden WebView may suppress animationend.
    timer = window.setTimeout(finishFlip, 1120)
  }
}
</script>

<template>
  <Toasts />
  <router-view v-if="bare && (route.meta.public || app.auth?.authenticated)" />
  <div v-else-if="native && !route.matched.length" class="starting" role="status">
    <Logo :size="32" />
    {{ locale === 'en' ? 'Connecting to GenomeDock on this computer…' : '正在连接本机 GenomeDock 服务…' }}
  </div>
  <template v-else-if="app.auth?.authenticated && route.matched.length">
    <FlipStage v-if="turning" :reverse="turning === 'leave'" />
    <div
      ref="desk"
      class="manual-surface"
      :class="[turning, { parked: active && !turning }]"
      :inert="active || !!turning"
      @animationend.self="finishFlip"
    >
      <div class="shell" @keydown.esc="menu = false">
        <Sidebar
          :volume-total="vol.total"
          :volume-available="vol.avail"
          :open="menu"
          @navigate="menu = false"
        />
        <div v-if="menu" class="scrim" @click="menu = false" />
        <main class="main" :inert="menu || active || !!turning">
          <Topbar :expanded="menu" :preparing="preparing" @menu="menu = !menu" @assistant="flip(true)" />
          <div v-if="!live.connected" class="offline notice warn">
            <WifiOff :size="16" /> {{ t('common.offline') }}
          </div>
          <router-view />
        </main>
        <ResourceMonitor />
      </div>
    </div>
    <div v-if="assistant" class="assistant-surface" :class="turning" :inert="!!turning">
      <component ref="chat" :is="assistant" :active="active" @exit="flip(false)" />
    </div>
  </template>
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

/* Both sides stay mounted during a turn. The manual scrollport is parked at
   its original offset so a scrolled dashboard never flashes its header. */
.manual-surface:is(.parked, .enter, .leave),
.assistant-surface {
  position: fixed;
  inset: 0;
  background: var(--bg);
  z-index: 80;
}
.manual-surface:is(.parked, .enter, .leave) {
  overflow: hidden;
}
.manual-surface.parked {
  visibility: hidden;
  pointer-events: none;
}
.assistant-surface {
  z-index: 81;
  overflow: hidden;
}
.manual-surface:is(.enter, .leave),
.assistant-surface:is(.enter, .leave) {
  will-change: transform;
  backface-visibility: hidden;
  -webkit-backface-visibility: hidden;
  transform-origin: center center;
  animation: manual-turn 940ms linear both;
  border: 1px solid #89c9fb77;
  box-shadow:
    0 26px 120px #020621aa,
    0 0 38px #5d7cff44;
}
.assistant-surface:is(.enter, .leave) {
  animation-name: assistant-turn;
}
.manual-surface.leave,
.assistant-surface.leave {
  animation-direction: reverse;
}
.manual-surface:is(.enter, .leave)::after,
.assistant-surface:is(.enter, .leave)::after {
  position: absolute;
  inset: 0;
  content: '';
  pointer-events: none;
  background: linear-gradient(
    105deg,
    transparent 35%,
    #72e7ff44 47%,
    #e1ffff66,
    #868aff44 56%,
    transparent 65%
  );
  background-size: 310% 100%;
  animation: glass 940ms linear both;
}
.leave::after {
  animation-direction: reverse !important;
}
@keyframes glass {
  from,
  to {
    opacity: 0;
  }
  0% {
    background-position: 105% 0;
  }
  35%,
  65% {
    opacity: 0.9;
  }
  100% {
    background-position: -5% 0;
  }
}
@keyframes manual-turn {
  0% {
    transform: perspective(175vw) scale(1) rotateY(0);
    border-radius: 0;
    animation-timing-function: ease-in;
  }
  21% {
    transform: perspective(175vw) scale(0.91) rotateY(-11deg) rotateX(2deg);
    border-radius: 24px;
    animation-timing-function: cubic-bezier(0.45, 0, 0.78, 0.4);
  }
  50% {
    transform: perspective(175vw) scale(0.67) rotateY(-90deg) rotateX(0deg);
    border-radius: 36px;
  }
  100% {
    transform: perspective(175vw) scale(1) rotateY(-180deg);
    border-radius: 0;
  }
}
@keyframes assistant-turn {
  0% {
    transform: perspective(175vw) scale(1) rotateY(180deg);
    border-radius: 0;
  }
  50% {
    transform: perspective(175vw) scale(0.67) rotateY(90deg) rotateX(0deg);
    border-radius: 36px;
    animation-timing-function: cubic-bezier(0.22, 0.6, 0.55, 1);
  }
  79% {
    transform: perspective(175vw) scale(0.91) rotateY(11deg) rotateX(-2deg);
    border-radius: 24px;
    animation-timing-function: ease-out;
  }
  100% {
    transform: perspective(175vw) scale(1) rotateY(0deg);
    border-radius: 0;
  }
}
@media (prefers-reduced-motion: reduce) {
  .manual-surface:is(.enter, .leave),
  .assistant-surface:is(.enter, .leave),
  .manual-surface:is(.enter, .leave)::after,
  .assistant-surface:is(.enter, .leave)::after {
    animation: none;
    box-shadow: none;
    border: none;
  }
}
</style>
