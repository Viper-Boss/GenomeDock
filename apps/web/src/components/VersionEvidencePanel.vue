<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { useI18n } from 'vue-i18n'
import type { VersionEvidence } from '../api/types'
defineProps<{ items: VersionEvidence[] }>()
const { locale } = useI18n()
</script>
<template>
  <div v-if="items.length" class="versions small">
    <b>{{ locale === 'en' ? 'Offline reference library' : '离线参考版本库' }}</b>
    <details v-for="e in items" :key="e.release">
      <summary>
        {{ e.release }}
        <span class="tag" :class="e.exact ? 'ok' : 'gray'">M5 {{ e.matched }} / {{ e.total }}</span>
        {{ e.exact ? (locale === 'en' ? 'Full dictionary match' : '字典完全匹配') : (locale === 'en' ? 'Unconfirmed' : '未确认') }}
      </summary>
      <p>{{ locale === 'en' ? 'Conflicts' : '冲突' }} {{ e.conflicts }} · {{ locale === 'en' ? 'Unknown' : '缺少证据' }} {{ e.unknown }}</p>
      <p class="muted">{{ e.source }}</p>
    </details>
    <span class="muted">{{ locale === 'en' ? 'Decoding still requires a verified local FASTA.' : '解码仍须校验本地 FASTA。' }}</span>
  </div>
</template>
<style scoped>
.versions { overflow-wrap: anywhere; margin: 12px 0; }
summary { cursor: pointer; padding: 6px 0; }
</style>
