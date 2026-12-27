// SPDX-License-Identifier: AGPL-3.0-only
import { createRouter, createWebHistory } from 'vue-router'
import { invalidateSession, onUnauthorized, requiresSignIn } from './api/client'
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
    { path: '/explorer', component: () => import('./views/ExplorerView.vue') },
    { path: '/vcf', component: () => import('./views/VcfWorkbenchView.vue') },
    { path: '/tools', component: () => import('./views/ToolsView.vue') },
    { path: '/settings', component: () => import('./views/SettingsView.vue') },
    { path: '/sponsor', component: () => import('./views/SponsorView.vue') },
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
}
onUnauthorized(() => {
  endSession()
  if (router.currentRoute.value.path !== '/login') void router.replace('/login')
})

router.beforeEach(async (to) => {
  const app = useApp()
  if (to.meta.public) {
    endSession()
    return true
  }
  if (requiresSignIn()) return '/login'
  const current = revision
  try {
    const a = app.auth ?? (await app.loadAuth())
    if (current !== revision) return false
    if (!a?.authenticated) return '/login'
    if (!loaded) {
      await app.loadAfterLogin()
      if (current !== revision) return false
      if (!app.auth?.authenticated) return '/login'
      useLive().start()
      loaded = true
    }
  } catch {
    if (current !== revision) return false
    if (!app.auth?.authenticated) return '/login'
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
