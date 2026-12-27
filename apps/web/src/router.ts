// SPDX-License-Identifier: AGPL-3.0-only
import { createRouter, createWebHistory } from 'vue-router'
import { invalidateSession, onUnauthorized, requiresSignIn, resetDesktopConnection } from './api/client'
import { isTauri } from './utils/desktop'
import { useApp } from './stores/app'
import { useLive } from './stores/live'

export const router = createRouter({
  history: createWebHistory(),
  routes: [
    { path: '/', component: () => import('./views/DashboardView.vue') },
    { path: '/files', component: () => import('./views/FilesView.vue') },
    { path: '/convert', component: () => import('./views/ConvertView.vue') },
    { path: '/references', component: () => import('./views/ReferencesView.vue') },
    { path: '/downloads', component: () => import('./views/DownloadsView.vue') },
    { path: '/personal', component: () => import('./views/PersonalView.vue') },
    { path: '/jobs', component: () => import('./views/JobsView.vue') },
    { path: '/profiles', component: () => import('./views/ProfilesView.vue') },
    { path: '/kinship', component: () => import('./views/KinshipView.vue') },
    { path: '/traits', component: () => import('./views/TraitsView.vue') },
    { path: '/studio', component: () => import('./views/StudioView.vue') },
    { path: '/explorer', component: () => import('./views/ExplorerView.vue') },
    { path: '/vcf', component: () => import('./views/VcfWorkbenchView.vue') },
    { path: '/tools', component: () => import('./views/ToolsView.vue') },
    { path: '/settings', component: () => import('./views/SettingsView.vue') },
    { path: '/sponsor', component: () => import('./views/SponsorView.vue') },
    { path: '/local-service', component: () => import('./views/LocalServiceView.vue'), meta: { bare: true, public: true } },
    { path: '/login', component: () => import('./views/LoginView.vue'), meta: { bare: true, public: true } },
    { path: '/welcome', component: () => import('./views/OnboardingView.vue'), meta: { bare: true } },
    { path: '/:pathMatch(.*)*', redirect: '/' },
  ],
})

let loaded = false
let revision = 0
function endSession() {
  revision++
  loaded = false
  invalidateSession()
  useLive().stopAll()
  useApp().clearSession()
  if (isTauri()) resetDesktopConnection()
}

function accessPage() {
  return isTauri() ? '/local-service' : '/login'
}

function accessFailed() {
  // On a second failed retry Vue Router can stay on the same public page
  // without running its guard. Invalidate the partial desktop session now.
  if (isTauri()) endSession()
  return accessPage()
}

onUnauthorized(() => {
  endSession()
  const target = accessPage()
  if (router.currentRoute.value.path !== target) void router.replace(target)
})

router.beforeEach(async (to) => {
  const app = useApp()
  if (to.meta.public) {
    if (to.path !== accessPage()) return accessPage()
    endSession()
    return true
  }
  if (requiresSignIn()) return accessPage()
  const current = revision
  try {
    const a = app.auth ?? (await app.loadAuth())
    if (current !== revision) return false
    if (!a?.authenticated || (isTauri() && a.mode !== 'desktop')) return accessFailed()
    if (!loaded) {
      await app.loadAfterLogin()
      if (current !== revision) return false
      if (!app.auth?.authenticated) return accessFailed()
      useLive().start()
      loaded = true
    }
  } catch {
    if (current !== revision) return false
    // An incomplete desktop startup must not skip the privacy setup wizard.
    if (isTauri() || !app.auth?.authenticated) return accessFailed()
    // Permit the current authenticated workspace to show its offline state.
    useLive().start()
    return true
  }
  if (!app.onboardingDone && to.path !== '/welcome') return '/welcome'
  return true
})

export function markLoggedIn() {
  loaded = false
}
