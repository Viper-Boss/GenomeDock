<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { computed, onMounted, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRouter } from 'vue-router'
import { api } from '../api/client'
import type { FileRecord } from '../api/types'

const emit = defineEmits<{ close: [] }>()
const { t } = useI18n()
const router = useRouter()
const q = ref('')
const idx = ref(0)
const input = ref<HTMLInputElement>()
const files = ref<FileRecord[]>([])

const pages = computed(() => [
  { label: t('nav.dashboard'), to: '/' },
  { label: t('nav.files'), to: '/files' },
  { label: t('files.import'), to: '/files?import=1' },
  { label: t('nav.convert'), to: '/convert' },
  { label: t('kinds.cram_to_bam'), to: '/convert?kind=cram_to_bam' },
  { label: t('kinds.to_fastq'), to: '/convert?kind=to_fastq' },
  { label: t('nav.references'), to: '/references' },
  { label: t('refs.importLocal'), to: '/references?import=1' },
  { label: t('nav.downloads'), to: '/downloads' },
  { label: t('nav.jobs'), to: '/jobs' },
  { label: t('nav.tools'), to: '/tools' },
  { label: t('nav.settings'), to: '/settings' },
  { label: t('nav.sponsor'), to: '/sponsor' },
  { label: t('usage.title'), to: '/settings?tab=privacy' },
])
let timer: number | undefined
watch(q, (v) => {
  idx.value = 0
  window.clearTimeout(timer)
  if (!v.trim()) {
    files.value = []
    return
  }
  timer = window.setTimeout(async () => {
    try {
      const r = await api.get<{ items: FileRecord[] }>(`/api/v1/files?page_size=8&search=${encodeURIComponent(v.trim())}`)
      files.value = r.items
    } catch {
      files.value = []
    }
  }, 180)
})
const results = computed(() => {
  const s = q.value.trim().toLowerCase()
  const p = pages.value.filter((x) => !s || x.label.toLowerCase().includes(s))
  return [...p, ...files.value.map((f) => ({ label: `📄 ${f.display_name}`, to: `/files?open=${f.id}` }))]
})
function go(i: number) {
  const r = results.value[i]
  if (!r) return
  router.push(r.to)
  emit('close')
}
function key(e: KeyboardEvent) {
  if (e.key === 'ArrowDown') idx.value = Math.min(idx.value + 1, results.value.length - 1)
  else if (e.key === 'ArrowUp') idx.value = Math.max(idx.value - 1, 0)
  else if (e.key === 'Enter') go(idx.value)
  else if (e.key === 'Escape') emit('close')
  else return
  e.preventDefault()
}
onMounted(() => input.value?.focus())
</script>

<template>
  <div class="backdrop" @mousedown.self="emit('close')">
    <div class="pal card" role="dialog" :aria-label="t('palette.title')">
      <input ref="input" v-model="q" class="input" :placeholder="t('palette.placeholder')" @keydown="key" />
      <ul>
        <li v-for="(r, i) in results" :key="r.to + i" :class="{ active: i === idx }" @mouseenter="idx = i" @click="go(i)">{{ r.label }}</li>
        <li v-if="!results.length" class="muted">{{ t('palette.noResult') }}</li>
      </ul>
    </div>
  </div>
</template>

<style scoped>
.backdrop { position: fixed; inset: 0; background: rgba(10, 20, 40, .35); z-index: 90; display: flex; justify-content: center; padding-top: 12vh; }
.pal { width: min(560px, calc(100vw - 32px)); padding: 10px; height: fit-content; box-shadow: var(--shadow-lg); }
.pal .input { width: 100%; height: 42px; font-size: 15px; }
ul { list-style: none; margin: 8px 0 0; padding: 0; max-height: 50vh; overflow: auto; }
li { padding: 9px 10px; border-radius: 8px; cursor: pointer; }
li.active { background: var(--primary-soft); color: var(--primary); }
</style>
