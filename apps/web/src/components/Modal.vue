<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { onBeforeUnmount, onMounted } from 'vue'
import { X } from 'lucide-vue-next'
const props = withDefaults(defineProps<{ title: string; width?: number }>(), { width: 560 })
const emit = defineEmits<{ close: [] }>()
function onKey(e: KeyboardEvent) {
  if (e.key === 'Escape') emit('close')
}
onMounted(() => document.addEventListener('keydown', onKey))
onBeforeUnmount(() => document.removeEventListener('keydown', onKey))
void props
</script>
<template>
  <div class="backdrop" @mousedown.self="emit('close')">
    <div class="modal card" role="dialog" aria-modal="true" :style="{ width: `min(${width}px, calc(100vw - 32px))` }">
      <div class="mh"><b>{{ title }}</b><span class="spacer" /><button class="btn ghost sm icon-only" @click="emit('close')"><X :size="16" /></button></div>
      <div class="mb"><slot /></div>
      <div class="mf" v-if="$slots.footer"><slot name="footer" /></div>
    </div>
  </div>
</template>
<style scoped>
.backdrop { position: fixed; inset: 0; background: rgba(10, 20, 40, .45); z-index: 80; display: flex; align-items: flex-start; justify-content: center; padding-top: 8vh; }
.modal { padding: 0; max-height: 84vh; display: flex; flex-direction: column; box-shadow: var(--shadow-lg); }
.mh { display: flex; align-items: center; padding: 14px 16px; border-bottom: 1px solid var(--border); font-size: 16px; }
.mb { padding: 16px; overflow: auto; }
.mf { padding: 12px 16px; border-top: 1px solid var(--border); display: flex; justify-content: flex-end; gap: 8px; }
</style>
