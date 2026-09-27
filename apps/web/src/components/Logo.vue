<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<template>
  <svg viewBox="0 0 64 64" :width="size" :height="size" aria-hidden="true">
    <rect width="64" height="64" rx="16" fill="var(--primary)" />
    <path d="M22 10c0 12 20 16 20 28S22 42 22 54M42 10c0 12-20 16-20 28s20 4 20 16" fill="none" stroke="#fff" stroke-width="4.5" stroke-linecap="round" />
    <path d="M25 19h14M24 32h16M25 45h14" stroke="#bfd6ff" stroke-width="3.5" stroke-linecap="round" />
  </svg>
</template>
<script setup lang="ts">
withDefaults(defineProps<{ size?: number }>(), { size: 40 })
</script>
