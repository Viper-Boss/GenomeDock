<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { Check, Copy } from 'lucide-vue-next'
const props = defineProps<{ text: string; mono?: boolean }>()
const { t } = useI18n()
const done = ref(false)
async function copy() {
  try {
    await navigator.clipboard.writeText(props.text)
  } catch {
    const ta = document.createElement('textarea')
    ta.value = props.text
    document.body.appendChild(ta)
    ta.select()
    document.execCommand('copy')
    ta.remove()
  }
  done.value = true
  setTimeout(() => (done.value = false), 1500)
}
</script>
<template>
  <div class="ct">
    <span :class="{ mono }" class="txt">{{ text }}</span>
    <button class="btn ghost sm icon-only" :title="done ? t('common.copied') : t('common.copy')" @click="copy">
      <Check v-if="done" :size="15" /><Copy v-else :size="15" />
    </button>
  </div>
</template>
<style scoped>
.ct { display: flex; align-items: center; gap: 6px; background: var(--card-2); border: 1px solid var(--border); border-radius: 8px; padding: 4px 4px 4px 10px; min-width: 0; }
.txt { flex: 1; overflow-wrap: anywhere; font-size: 12.5px; }
</style>
