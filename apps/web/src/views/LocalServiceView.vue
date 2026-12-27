<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { computed, ref, onMounted } from 'vue'
import { useRouter } from 'vue-router'
import { useI18n } from 'vue-i18n'
import { RefreshCw, HardDrive } from 'lucide-vue-next'
import WorkspaceHelix from '../components/WorkspaceHelix.vue'
import Logo from '../components/Logo.vue'

const router = useRouter()
const { locale } = useI18n()
const en = computed(() => locale.value === 'en')
const retrying = ref(false)
const failed = ref(false)
const title = ref<HTMLElement>()
onMounted(() => title.value?.focus())

async function reconnect() {
  if (retrying.value) return
  retrying.value = true
  failed.value = false
  try {
    // Start a new guard from the root. No query string, prior form or action
    // is restored. If the setup is incomplete the guard opens /welcome.
    await router.replace('/')
    failed.value = router.currentRoute.value.path === '/local-service'
  } catch {
    failed.value = true
  } finally {
    retrying.value = false
  }
}
</script>

<template>
  <main class="connection">
    <section class="card sheet" aria-labelledby="local-service-heading">
      <header>
        <WorkspaceHelix />
        <div><Logo :size="36" />GenomeDock</div>
      </header>
      <div class="content">
        <span class="eyebrow">
          <HardDrive :size="16" aria-hidden="true" />{{ en ? 'On this computer' : '本机工作区' }}
        </span>
        <h1 id="local-service-heading" ref="title" tabindex="-1">
          {{ en ? 'Local service unavailable' : '暂时连不上本机服务' }}
        </h1>
        <p>
          {{
            en
              ? 'Startup may take a moment. Wait a few seconds, then reconnect. No account or internet connection is needed.'
              : '启动可能需要一点时间。请稍等几秒再重新连接，无需登录账号或接入互联网。'
          }}
        </p>
        <button
          id="local-service-retry"
          type="button"
          class="btn primary"
          :aria-disabled="retrying"
          :aria-busy="retrying"
          @click="reconnect"
        >
          <RefreshCw :size="17" aria-hidden="true" />
          {{ retrying ? (en ? 'Connecting…' : '正在连接…') : en ? 'Reconnect' : '重新连接' }}
        </button>
        <p class="outcome" role="status">
          <template v-if="failed">{{
            en
              ? 'Still unavailable. If you just submitted a task, check Jobs after reconnecting before submitting it again.'
              : '仍未连接。如果刚提交过任务，请在恢复连接后先查看任务中心，避免重复提交。'
          }}</template>
          <template v-else-if="!retrying">{{
            en
              ? 'Reconnecting only checks the service and opens your workspace. It will not submit tasks again.'
              : '重新连接只检查服务并打开工作区，不会重复提交任务。'
          }}</template>
        </p>
      </div>
    </section>
  </main>
</template>

<style scoped>
.connection {
  min-height: 100vh;
  display: grid;
  place-items: center;
  padding: clamp(12px, 4vw, 40px);
  background: radial-gradient(ellipse at 50% 8%, var(--primary-soft), transparent 68%);
}
.sheet {
  width: min(100%, 494px);
  min-width: 0;
  padding: 0;
  overflow: hidden;
  box-shadow: var(--shadow-lg);
  border-radius: 20px;
  overflow-wrap: anywhere;
}
header {
  position: relative;
  display: flex;
  align-items: center;
  padding-inline: clamp(20px, 5vw, 34px);
  min-height: 120px;
  overflow: hidden;
  background: linear-gradient(115deg, #102546 10%, #154070, #204779);
}
header div {
  position: relative;
  display: flex;
  align-items: center;
  gap: 10px;
  color: white;
  font-size: 21px;
  font-weight: 700;
  text-shadow: 0 1px 8px #0c2049;
}
.content {
  padding: clamp(18px, 5vw, 34px);
}
.eyebrow {
  color: var(--primary);
  display: flex;
  align-items: center;
  gap: 8px;
  font-size: 14px;
  font-weight: 600;
}
h1 {
  font-size: clamp(22px, 4vw, 28px);
  line-height: 1.3;
  margin: 10px 0;
  outline: none;
}
p {
  margin: 0;
  color: var(--text-2);
  line-height: 1.75;
}
button {
  margin-top: 22px;
  width: 100%;
  min-height: 44px;
}
button[aria-busy='true'] {
  cursor: progress;
}
.outcome {
  font-size: 13px;
  min-height: 3.25em;
  margin-top: 12px;
}
</style>
