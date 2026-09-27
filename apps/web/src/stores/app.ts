// SPDX-License-Identifier: AGPL-3.0-only
import { defineStore } from 'pinia'
import { ref } from 'vue'
import { api, errorText } from '../api/client'
import type { About, GeneralSettings, UsageStatus } from '../api/types'
import { i18n, setLocale } from '../i18n'

export type Theme = 'light' | 'dark' | 'system'

export interface Toast {
  id: number
  kind: 'ok' | 'err' | 'info'
  text: string
}

function applyTheme(t: Theme) {
  const root = document.documentElement
  if (t === 'system') root.removeAttribute('data-theme')
  else root.setAttribute('data-theme', t)
  try {
    localStorage.setItem('gd.theme', t)
  } catch {
    /* ignore */
  }
}

export function initialTheme(): Theme {
  try {
    const t = localStorage.getItem('gd.theme')
    if (t === 'light' || t === 'dark' || t === 'system') return t
  } catch {
    /* ignore */
  }
  return 'system'
}

export const useApp = defineStore('app', () => {
  const about = ref<About | null>(null)
  const auth = ref<{ mode: string; setup_required: boolean; authenticated: boolean; username?: string | null } | null>(null)
  const theme = ref<Theme>(initialTheme())
  const usage = ref<UsageStatus | null>(null)
  const onboardingDone = ref(true)
  const toasts = ref<Toast[]>([])
  let toastSeq = 0

  applyTheme(theme.value)

  function toast(text: string, kind: Toast['kind'] = 'info') {
    const id = ++toastSeq
    toasts.value.push({ id, kind, text })
    setTimeout(() => (toasts.value = toasts.value.filter((t) => t.id !== id)), kind === 'err' ? 8000 : 4000)
  }

  function fail(e: unknown) {
    toast(errorText(e, i18n.global.locale.value), 'err')
  }

  async function loadAuth() {
    auth.value = await api.get('/api/v1/auth/status')
    return auth.value
  }

  async function loadAfterLogin() {
    const [a, g, u, o] = await Promise.all([
      api.get<About>('/api/v1/about'),
      api.get<GeneralSettings>('/api/v1/settings/general'),
      api.get<UsageStatus>('/api/v1/usage-stats'),
      api.get<{ completed: boolean }>('/api/v1/onboarding'),
    ])
    about.value = a
    usage.value = u
    onboardingDone.value = o.completed
    // server-side preferences win once logged in
    setLocale(g.language)
    theme.value = g.theme
    applyTheme(g.theme)
  }

  async function savePrefs() {
    await api.put('/api/v1/settings/general', { language: i18n.global.locale.value, theme: theme.value })
  }

  async function setTheme(t: Theme) {
    theme.value = t
    applyTheme(t)
    if (auth.value?.authenticated) await savePrefs().catch(() => {})
  }

  async function toggleLang() {
    setLocale(i18n.global.locale.value === 'zh-CN' ? 'en' : 'zh-CN')
    if (auth.value?.authenticated) await savePrefs().catch(() => {})
  }

  async function refreshUsage() {
    usage.value = await api.post('/api/v1/usage-stats/refresh')
  }

  return { about, auth, theme, usage, onboardingDone, toasts, toast, fail, loadAuth, loadAfterLogin, setTheme, toggleLang, refreshUsage }
})
