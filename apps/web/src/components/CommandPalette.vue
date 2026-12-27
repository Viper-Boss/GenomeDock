<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { computed, onMounted, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRouter } from 'vue-router'
import { api } from '../api/client'
import { Search, FileText, ArrowUpRight, ListChecks } from 'lucide-vue-next'
import type { FileRecord, Job } from '../api/types'

const emit = defineEmits<{ close: [] }>()
const { t, locale } = useI18n()
const router = useRouter()
const q = ref('')
const idx = ref(0)
const input = ref<HTMLInputElement>()
const jobs = ref<Job[]>([])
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
  { label: t('nav.explorer'), to: '/explorer', keywords: 'qc 质控 genome browser 基因浏览器' },
  { label: t('nav.profiles'), to: '/profiles', keywords: 'gene sample 基因 变异 收藏 笔记' },
  { label: t('nav.kinship'), to: '/kinship', keywords: 'kinship parent gd110 亲子鉴定 亲权 cpi' },
  { label: t('nav.traits'), to: '/traits', keywords: 'traits eyes 身高 血型 瞳色 遗传 pgs height' },
  { label: locale.value === 'en' ? 'VCF workbench' : 'VCF 工作台', to: '/vcf', keywords: 'liftover 归一化' },
  { label: t('nav.personal') + ' · ' + t('nav.delivery'), to: '/personal', keywords: '验收 交付 完整性 sha256 delivery checksum' },
  { label: t('nav.locus'), to: '/personal?tab=locus', keywords: '位点 证据 基因型 locus genotype depth' },
  { label: t('nav.changes'), to: '/personal?tab=changes', keywords: 'clinvar evidence 版本 变化 快照 snapshots' },
  { label: t('kinds.bam_to_cram'), to: '/convert?kind=bam_to_cram' },
  { label: t('nav.tools'), to: '/tools' },
  { label: t('nav.settings'), to: '/settings' },
  { label: t('nav.sponsor'), to: '/sponsor' },
  { label: t('usage.title'), to: '/settings?tab=privacy' },
])
watch(q, (v, _, cleanup) => {
  idx.value = 0
  files.value = []
  if (!v.trim()) return
  let current = true
  const timer = window.setTimeout(async () => {
    try {
      const r = await api.get<{ items: FileRecord[] }>(
        `/api/v1/files?page_size=8&search=${encodeURIComponent(v.trim())}`,
      )
      if (current) files.value = r.items
    } catch {
      /* Page navigation remains available offline. */
    }
  }, 180)
  cleanup(() => {
    current = false
    window.clearTimeout(timer)
  })
})
const results = computed(() => {
  const s = q.value.trim().toLowerCase()
  const p = pages.value
    .filter((x) => !s || (x.label + ' ' + (x.keywords || '')).toLowerCase().includes(s))
    .map((x) => ({ ...x, icon: ArrowUpRight }))
  const matches = s
    ? jobs.value
        .filter((j) => j.title.toLowerCase().includes(s))
        .slice(0, 5)
        .map((j) => ({ label: j.title, to: '/jobs?id=' + encodeURIComponent(j.id), icon: ListChecks }))
    : []
  return [
    ...p,
    ...files.value.map((f) => ({
      label: f.display_name,
      to: '/files?open=' + encodeURIComponent(f.id),
      icon: FileText,
    })),
    ...matches,
  ]
})
watch(idx, () => input.value?.parentElement?.querySelector('.active')?.scrollIntoView?.({ block: 'nearest' }), {
  flush: 'post',
})
function go(i: number) {
  const r = results.value[i]
  if (!r) return
  router.push(r.to)
  emit('close')
}
function key(e: KeyboardEvent) {
  if (e.isComposing) return
  if (e.key === 'Tab') {
    e.preventDefault()
    return
  }
  if (e.key === 'ArrowDown') idx.value = Math.max(0, Math.min(idx.value + 1, results.value.length - 1))
  else if (e.key === 'ArrowUp') idx.value = Math.max(idx.value - 1, 0)
  else if (e.key === 'Enter') go(idx.value)
  else if (e.key === 'Escape') emit('close')
  else return
  e.preventDefault()
}
onMounted(async () => {
  input.value?.focus()
  try {
    jobs.value = (await api.get<{ items: Job[] }>('/api/v1/jobs?group=all&page_size=100')).items
  } catch {
    /* navigation works without jobs */
  }
})
</script>

<template>
  <div class="backdrop" @mousedown.self="emit('close')">
    <div class="pal card" role="dialog" aria-modal="true" :aria-label="t('palette.title')">
      <Search class="magnify muted" :size="18" /><input
        role="combobox"
        aria-controls="search-list"
        aria-expanded="true"
        :aria-label="t('palette.placeholder')"
        :aria-activedescendant="results.length ? 'search-' + idx : undefined"
        ref="input"
        v-model="q"
        class="input"
        :placeholder="t('palette.placeholder')"
        @keydown="key"
      />
      <ul id="search-list" role="listbox">
        <li
          role="option"
          :id="'search-' + i"
          :aria-selected="i === idx"
          v-for="(r, i) in results"
          :key="r.to + i"
          :class="{ active: i === idx }"
          @mouseenter="idx = i"
          @click="go(i)"
        >
          <component :is="r.icon" :size="16" /><span class="ellipsis">{{ r.label }}</span>
        </li>
        <li v-if="!results.length" class="muted">{{ t('palette.noResult') }}</li>
      </ul>
    </div>
  </div>
</template>

<style scoped>
.backdrop {
  position: fixed;
  inset: 0;
  background: rgba(10, 20, 40, 0.35);
  z-index: 90;
  display: flex;
  justify-content: center;
  padding-top: 12vh;
}
.pal {
  width: min(560px, calc(100vw - 32px));
  padding: 10px;
  height: fit-content;
  box-shadow: var(--shadow-lg);
}
.pal .input {
  width: 100%;
  height: 42px;
  font-size: 15px;
}
ul {
  list-style: none;
  margin: 8px 0 0;
  padding: 0;
  max-height: 50vh;
  overflow: auto;
}
li {
  padding: 9px 10px;
  border-radius: 8px;
  cursor: pointer;
}
li.active {
  background: var(--primary-soft);
  color: var(--primary);
}
.pal {
  position: relative;
}
.magnify {
  position: absolute;
  left: 24px;
  top: 22px;
}
.pal .input {
  padding-left: 39px;
}
li {
  display: flex;
  gap: 12px;
  align-items: center;
}
li svg {
  flex: none;
}
.backdrop {
  backdrop-filter: blur(4px);
}
</style>
