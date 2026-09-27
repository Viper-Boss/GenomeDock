<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRouter } from 'vue-router'
import { Languages } from 'lucide-vue-next'
import Logo from '../components/Logo.vue'
import { api, errorText } from '../api/client'
import { useApp } from '../stores/app'
import { markLoggedIn } from '../router'

const { t, locale } = useI18n()
const router = useRouter()
const app = useApp()
const username = ref('admin')
const password = ref('')
const password2 = ref('')
const error = ref('')
const busy = ref(false)
const setup = computed(() => app.auth?.setup_required)

onMounted(async () => {
  try {
    const a = await app.loadAuth()
    if (a?.authenticated) router.replace('/')
  } catch (e) {
    error.value = errorText(e, locale.value)
  }
})

async function submit() {
  error.value = ''
  if (setup.value && password.value !== password2.value) {
    error.value = t('auth.mismatch')
    return
  }
  busy.value = true
  try {
    await api.post(setup.value ? '/api/v1/auth/setup' : '/api/v1/auth/login', { username: username.value.trim(), password: password.value })
    await app.loadAuth()
    markLoggedIn()
    router.replace('/')
  } catch (e) {
    error.value = errorText(e, locale.value)
  } finally {
    busy.value = false
  }
}
</script>

<template>
  <div class="wrap">
    <form class="card box stack" @submit.prevent="submit">
      <div class="row"><Logo :size="44" /><div><b style="font-size: 20px">GenomeDock</b><div class="small muted">{{ t('app.tagline') }}</div></div>
        <span class="spacer" /><button type="button" class="btn ghost icon-only" @click="app.toggleLang()"><Languages :size="18" /></button></div>
      <h2>{{ setup ? t('auth.setup') : t('auth.login') }}</h2>
      <p v-if="setup" class="muted small" style="margin: 0">{{ t('auth.setupDesc') }}</p>
      <div class="field"><label>{{ t('auth.username') }}</label><input v-model="username" class="input" autocomplete="username" required /></div>
      <div class="field"><label>{{ t('auth.password') }}</label><input v-model="password" type="password" class="input" :autocomplete="setup ? 'new-password' : 'current-password'" required /></div>
      <div v-if="setup" class="field"><label>{{ t('auth.password2') }}</label><input v-model="password2" type="password" class="input" autocomplete="new-password" required /></div>
      <div v-if="error" class="notice err small">{{ error }}</div>
      <button class="btn primary block" :disabled="busy">{{ setup ? t('auth.setup') : t('auth.login') }}</button>
      <p class="small faint" style="margin: 0">{{ t('app.localOnly') }}</p>
    </form>
  </div>
</template>

<style scoped>
.wrap { min-height: 100vh; display: flex; align-items: center; justify-content: center; padding: 16px; }
.box { width: min(420px, 100%); padding: 28px; }
h2 { font-size: 20px; }
</style>
