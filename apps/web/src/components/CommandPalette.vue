<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { computed, onMounted, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRouter } from 'vue-router'
import { api } from '../api/client'
import { useFileSearch } from '../api/fileSearch'
import { isFileCheck, taskName } from '../views/jobHistory'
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
  { label: t('kinds.instrument_zip'), to: '/convert?kind=instrument_zip', keywords: '测序仪 原始信号 目录 归档 打包 zip bcl cbcl pod5 fast5 blow5 slow5 raw instrument' },
  { label: t('kinds.reads_pack'), to: '/convert?kind=reads_pack', keywords: '原始测序仪数据打包 双端 短读段 压缩 reads zip cram fastq fq gz archive' },
  {
    label: locale.value === 'en' ? 'Verify from list' : '用清单复查',
    to: '/convert?kind=pack_verify',
    keywords: '换机恢复 换机复查 SHA256SUMS 备份校验 清单复查 参考原件 checksum list verify backup portable',
  },
  { label: t('kinds.cram_to_bam'), to: '/convert?kind=cram_to_bam' },
  { label: t('kinds.to_fastq'), to: '/convert?kind=to_fastq' },
  { label: t('nav.references'), to: '/references' },
  { label: t('refs.importLocal'), to: '/references?import=1' },
  { label: t('nav.downloads'), to: '/downloads' },
  { label: t('nav.jobs'), to: '/jobs' },
  {
    label: locale.value === 'en' ? 'Archives & checks' : '归档与复查',
    to: '/jobs?group=archive',
    keywords: '归档与复查 备份复查 归档历史 校验清单 archive history archives & checks backup check verification',
  },
  { label: t('nav.explorer'), to: '/explorer', keywords: 'qc 质控 genome browser 基因浏览器' },
  { label: locale.value === 'en' ? '3D chromosomes' : '3D 染色体', to: '/studio', keywords: '基因组影室 chromosome studio' },
  { label: locale.value === 'en' ? 'DNA art' : 'DNA 艺术画', to: '/studio?tab=art', keywords: '壁纸 wallpaper poster 星云' },
  { label: t('nav.profiles'), to: '/profiles', keywords: 'gene sample 基因 变异 收藏 笔记' },
  { label: t('nav.kinship'), to: '/kinship', keywords: 'kinship parent gd110 亲子鉴定 亲权 cpi' },
  { label: t('nav.traits'), to: '/traits', keywords: 'traits eyes 身高 血型 瞳色 遗传 pgs height' },
  { label: locale.value === 'en' ? 'VCF workbench' : 'VCF 工作台', to: '/vcf', keywords: 'liftover 归一化' },
  { label: t('nav.personal') + ' · ' + t('nav.delivery'), to: '/personal', keywords: '验收 交付 完整性 sha256 delivery checksum' },
  { label: t('nav.gaps'), to: '/personal?tab=coverage', keywords: '覆盖 盲区 深度 低覆盖 missing coverage gaps depth BED' },
  { label: t('nav.watch'), to: '/personal?tab=watch', keywords: '收藏 复查 批量 变化 clinvar favorites watchlist review' },
  { label: t('nav.annual'), to: '/personal?tab=annual', keywords: '年度 回顾 月份 趋势 本地 报告 年报 annual year activity' },
  { label: t('nav.locus'), to: '/personal?tab=locus', keywords: '位点 证据 基因型 locus genotype depth' },
  { label: t('nav.changes'), to: '/personal?tab=changes', keywords: 'clinvar evidence 版本 变化 快照 snapshots' },
  { label: t('kinds.bam_to_cram'), to: '/convert?kind=bam_to_cram' },
  { label: t('nav.tools'), to: '/tools' },
  { label: t('nav.settings'), to: '/settings' },
  { label: t('nav.sponsor'), to: '/sponsor' },
  { label: t('usage.title'), to: '/settings?tab=privacy' },
])
const beginSearch = useFileSearch(q)
const fileState = ref<'idle' | 'pending' | 'failed' | 'invalid'>('idle')
watch(q, (v, _, cleanup) => {
  idx.value = 0
  files.value = []
  fileState.value = v.trim() ? 'pending' : 'idle'
  if (!v.trim()) return
  const timer = window.setTimeout(async () => {
    const { list, signal } = beginSearch()
    try {
      const r = await list({ page_size: 8 })
      if (!signal.aborted) {
        files.value = r.items
        fileState.value = 'idle'
      }
    } catch (e) {
      if (!signal.aborted) fileState.value = (e as { status?: number })?.status === 422 ? 'invalid' : 'failed'
    }
  }, 180)
  cleanup(() => {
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
        .filter((j) => typeof j.id === 'string' && /^[a-zA-Z0-9_-]{1,128}$/.test(j.id))
        .map((j) => {
          // Old check titles may include a file name. Never display or search them.
          const check = isFileCheck(j)
          const label = check ? taskName(j, locale.value === 'en') : j.title
          const short = check ? '#' + j.id.slice(0, 8) : ''
          const keywords = check ? (j.kind === 'quickcheck' ? 'quickcheck 快速检查 快检' : 'sha256') : ''
          return { label, short, keywords, to: '/jobs?id=' + encodeURIComponent(j.id), icon: ListChecks }
        })
        .filter((item) => (item.label + ' ' + item.short + ' ' + item.keywords).toLowerCase().includes(s))
        .slice(0, 5)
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
        autocomplete="off"
        spellcheck="false"
        v-model="q"
        class="input"
        :placeholder="t('palette.placeholder')"
        @keydown="key"
      />
      <ul id="search-list" role="listbox" :aria-busy="fileState === 'pending'">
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
          <span v-if="'short' in r && r.short" class="mono small task-id">{{ r.short }}</span>
        </li>
      </ul>
      <div class="muted small" role="status">
        <template v-if="fileState === 'invalid'">{{ locale === 'en' ? 'Check or shorten your file search.' : '请检查或缩短文件搜索词。' }}</template>
        <template v-else-if="fileState === 'failed'">{{ locale === 'en' ? 'File search unavailable. Pages and tasks are still available.' : '暂时无法搜索文件，仍可查找页面和任务。' }}</template>
        <template v-else-if="!results.length && fileState === 'idle'">{{ t('palette.noResult') }}</template>
      </div>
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
.task-id {
  margin-left: auto;
  flex: none;
}
.backdrop {
  backdrop-filter: blur(4px);
}
</style>
