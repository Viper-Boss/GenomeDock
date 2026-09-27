<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { useI18n } from 'vue-i18n'
import { Map } from 'lucide-vue-next'
const { t } = useI18n()
</script>
<template>
  <div class="page">
    <div class="page-head"><div><h1>{{ t('explorer.title') }} <span class="tag gray">{{ t('nav.soon') }}</span></h1><p>{{ t('explorer.subtitle') }}</p></div></div>
    <section class="card">
      <div class="card-title"><Map :size="18" class="icon" />{{ t('explorer.roadmap') }}</div>
      <ol class="rm">
        <li>{{ t('explorer.r1') }}</li><li>{{ t('explorer.r2') }}</li><li>{{ t('explorer.r3') }}</li><li>{{ t('explorer.r4') }}</li><li>{{ t('explorer.r5') }}</li>
      </ol>
    </section>
  </div>
</template>
<style scoped>
.rm { margin: 0; padding-left: 20px; display: flex; flex-direction: column; gap: 8px; color: var(--text-2); }
</style>
