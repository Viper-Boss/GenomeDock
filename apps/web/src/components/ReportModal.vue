<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<!-- Sandboxed viewer for single-file HTML QC/annotation reports (fastp, SnpEff). -->
<script setup lang="ts">
import { onMounted, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { Download, X } from 'lucide-vue-next'
import { staticReport } from '../staticReport'
import { api } from '../api/client'
import { useApp } from '../stores/app'

const props = defineProps<{ reportId: string; title: string }>()
const emit = defineEmits<{ (e: 'close'): void }>()
const { t } = useI18n()
const app = useApp()
const html = ref('')
const loading = ref(true)

onMounted(async () => {
  try {
    html.value = staticReport(await api.getText(`/api/v1/reports/${props.reportId}/content`))
  } catch (e) {
    app.fail(e)
    emit('close')
  } finally {
    loading.value = false
  }
})

function downloadHtml() {
  if (!html.value) return
  const blob = new Blob([html.value], { type: 'text/html;charset=utf-8' })
  const url = URL.createObjectURL(blob)
  const a = document.createElement('a')
  a.href = url
  a.download = `${props.title.replace(/[^a-zA-Z0-9._-]+/g, '_')}.html`
  a.click()
  URL.revokeObjectURL(url)
}
</script>

<template>
  <div class="overlay" @click.self="emit('close')">
    <div class="card sheet">
      <div class="row head">
        <b>{{ title }}</b>
        <span class="tag ok small">{{ t('tools.sandboxed') }}</span>
        <span class="spacer" />
        <button class="btn sm" :disabled="!html" @click="downloadHtml"><Download :size="14" />{{ t('tools.downloadReport') }}</button>
        <button class="btn icon-only sm" :aria-label="t('common.close')" @click="emit('close')"><X :size="16" /></button>
      </div>
      <div v-if="loading" class="skeleton" style="flex: 1; margin: 16px" />
      <iframe
        v-else
        class="frame"
        :srcdoc="html"
        sandbox=""
        referrerpolicy="no-referrer"
        :title="title"
      />
    </div>
  </div>
</template>

<style scoped>
.overlay { position: fixed; inset: 0; background: rgba(0, 0, 0, 0.55); display: flex; align-items: center; justify-content: center; z-index: 90; padding: 20px; }
.sheet { width: min(1200px, 100%); height: min(860px, 92vh); padding: 0; display: flex; flex-direction: column; overflow: hidden; }
.head { padding: 12px 16px; border-bottom: 1px solid var(--border); gap: 10px; }
.frame { flex: 1; width: 100%; border: 0; background: #fff; }
</style>
