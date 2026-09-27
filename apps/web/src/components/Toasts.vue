<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { useApp } from '../stores/app'
const app = useApp()
</script>
<template>
  <div class="toasts" role="status">
    <div v-for="t in app.toasts" :key="t.id" class="notice" :class="{ err: t.kind === 'err', ok: t.kind === 'ok' }">{{ t.text }}</div>
  </div>
</template>
<style scoped>
.toasts { position: fixed; top: 16px; left: 50%; transform: translateX(-50%); z-index: 100; display: flex; flex-direction: column; gap: 8px; width: min(560px, calc(100vw - 32px)); }
.toasts .notice { box-shadow: var(--shadow-lg); border: 1px solid var(--border); }
</style>
