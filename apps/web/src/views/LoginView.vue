<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRouter } from 'vue-router'
import { Languages } from 'lucide-vue-next'
import WorkspaceHelix from '../components/WorkspaceHelix.vue'
import Logo from '../components/Logo.vue'
import { api, errorText, requiresSignIn } from '../api/client'
import { useApp } from '../stores/app'
import { markLoggedIn } from '../router'

const { t, locale } = useI18n()
const router = useRouter()
const app = useApp()
const username = ref('admin')
const password = ref('')
const password2 = ref('')
const setupCode = ref('')
const error = ref('')
const busy = ref(false)
const setup = computed(() => app.auth?.setup_required)

onMounted(async () => {
  if (requiresSignIn()) return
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
    const result = await api.post<{ ok: boolean }>(setup.value ? '/api/v1/auth/setup' : '/api/v1/auth/login', {
      username: username.value.trim(), password: password.value,
      ...(setup.value ? { setup_code: setupCode.value.trim() } : {}),
    })
    if (!result?.ok) {
      error.value = t('auth.loginFailed')
      return
    }
    const auth = await app.loadAuth()
    if (!auth?.authenticated) {
      error.value = t('auth.loginFailed')
      return
    }
    markLoggedIn()
    setupCode.value = ''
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
      <div class="cover"><WorkspaceHelix/></div>
      <div class="row"><Logo :size="44" /><div><b style="font-size: 20px">GenomeDock</b><div class="small muted">{{ t('app.tagline') }}</div></div>
        <span class="spacer" /><button type="button" class="btn ghost icon-only" :aria-label="t('top.lang')" @click="app.toggleLang()" ><Languages :size="18" /></button></div>
      <h2>{{ setup ? t('auth.setup') : t('auth.login') }}</h2>
      <p v-if="setup" class="muted small" style="margin: 0">{{ t('auth.setupDesc') }}</p>
      <div v-if="setup" class="field">
        <label for="setup-code">{{ locale === 'en' ? 'One-time setup code' : '一次性设置码' }}</label>
        <input id="setup-code" class="input" type="password" autocomplete="one-time-code" required v-model="setupCode" aria-describedby="code-help" />
        <small id="code-help" class="muted">{{ locale === 'en' ? 'Read .service/setup-code in the server data directory. For Docker use the command below. Restarting the server rotates the code.' : '在服务端数据目录读取 .service/setup-code。Docker 用户可执行下方命令。服务重启后请重新读取。' }}</small>
        <code style="overflow-wrap:anywhere">docker compose exec genomedock cat /data/.service/setup-code</code>
      </div>
      <div class="field"><label for="username">{{ t('auth.username') }}</label><input id="username" v-model="username" class="input" autocomplete="username" required /></div>
      <div class="field"><label for="password">{{ t('auth.password') }}</label><input id="password" v-model="password" type="password" class="input" :autocomplete="setup ? 'new-password' : 'current-password'" required /></div>
      <div v-if="setup" class="field"><label for="password2">{{ t('auth.password2') }}</label><input id="password2" v-model="password2" type="password" class="input" autocomplete="new-password" required /></div>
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
.wrap {background:radial-gradient(ellipse at top,var(--primary-soft),transparent 75%),var(--bg)}
.box {box-shadow:var(--shadow-lg);border-radius:20px;gap:16px}
.cover {position:relative;isolation:isolate;overflow:hidden;height:105px;margin:-28px -28px 6px;border-radius:20px 20px 0 0;background:linear-gradient(110deg,#101f45,#11376b 55%,#1c2765)}
.cover :deep(canvas){right:0;width:100%;mask-image:none}
.box .btn.primary,.box .input {min-height:42px}
@media(max-width:540px){.box{padding:20px}.cover{margin:-20px -20px 0;height:84px}.box .row{flex-wrap:wrap}.eng{overflow-wrap:anywhere}.box dl.kv{grid-template-columns:minmax(0,1fr)}}
</style>
