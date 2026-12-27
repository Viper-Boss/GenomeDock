<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<!-- Choose files or a folder. Desktop: native OS dialog. NAS/browser: a
     server-side browser restricted to the authorised folders. -->
<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { ArrowUp, File, Folder, ScanSearch } from 'lucide-vue-next'
import Modal from './Modal.vue'
import { api } from '../api/client'
import type { DirEntry, DirListing } from '../api/types'
import { isTauri, pickDirectory, pickFiles } from '../utils/desktop'
import { bytes } from '../utils/format'

const props = withDefaults(defineProps<{ mode?: 'files' | 'dir'; multiple?: boolean; filterExt?: string[]; title?: string }>(), {
  mode: 'files',
  multiple: true,
})
const emit = defineEmits<{ pick: [paths: string[]]; close: [] }>()
const { t, locale } = useI18n()
const listing = ref<DirListing | null>(null)
const selected = ref<Set<string>>(new Set())
const manual = ref('')
const error = ref('')
const loading = ref(false)
const found = ref<DirEntry[] | null>(null)
const native = isTauri()
let active: AbortController | undefined
onBeforeUnmount(() => active?.abort())

async function browse(task: (signal: AbortSignal) => Promise<void>) {
  active?.abort()
  const controller = new AbortController()
  active = controller
  loading.value = true
  error.value = ''
  found.value = null
  try {
    await task(controller.signal)
  } catch {
    if (!controller.signal.aborted) error.value = locale.value === 'en'
      ? 'Cannot read this folder. Check the mount and directory permissions.'
      : '无法读取目录，请检查挂载状态和目录权限。'
  } finally {
    if (!controller.signal.aborted) loading.value = false
  }
}

function load(path?: string | null) {
  return browse(async signal => {
    const value = await api.post<DirListing>('/api/v1/fs/browse', { path }, signal)
    if (!signal.aborted) listing.value = value
  })
}

onMounted(async () => {
  if (native) {
    try {
      if (props.mode === 'dir') {
        const d = await pickDirectory()
        emit('pick', d ? [d] : [])
      } else {
        const exts = props.filterExt
        emit('pick', await pickFiles(props.multiple, exts?.length ? [{ name: 'Genome', extensions: exts }] : undefined))
      }
    } finally {
      emit('close')
    }
    return
  }
  load(null)
})

function matches(e: DirEntry) {
  if (!props.filterExt?.length) return true
  const n = e.name.toLowerCase()
  return props.filterExt.some((x) => n.endsWith('.' + x))
}
const entries = computed(() => (listing.value?.entries ?? []).filter((e) => e.is_dir || props.mode === 'files'))

function click(e: DirEntry) {
  if (e.is_dir) return load(e.path)
  if (!matches(e)) return
  const s = new Set(props.multiple ? selected.value : [])
  if (s.has(e.path)) s.delete(e.path)
  else s.add(e.path)
  selected.value = s
}
function discover() {
  const path = listing.value?.path
  if (!path) return
  return browse(async signal => {
    const value = await api.post<DirEntry[]>('/api/v1/fs/discover', { path, max_depth: 4 }, signal)
    if (signal.aborted) return
    found.value = value
    selected.value = new Set(value.filter(matches).map((f) => f.path))
  })
}
function confirm() {
  if (props.mode === 'dir') {
    const p = manual.value.trim() || listing.value?.path
    if (p) emit('pick', [p])
  } else {
    const list = [...selected.value]
    if (manual.value.trim()) list.push(manual.value.trim())
    emit('pick', list)
  }
  emit('close')
}
</script>

<template>
  <Modal v-if="!native" :title="title || (mode === 'dir' ? t('picker.titleDir') : t('picker.title'))" :width="720" @close="emit('close')">
    <div class="stack">
      <div class="row">
        <button class="btn sm" :disabled="!listing?.path" @click="load(listing?.parent ?? null)"><ArrowUp :size="15" />{{ t('picker.up') }}</button>
        <code class="ellipsis">{{ listing?.path ?? t('picker.roots') }}</code>
        <span class="spacer" />
        <button v-if="mode === 'files' && listing?.path" class="btn sm" @click="discover"><ScanSearch :size="15" />{{ t('picker.discover') }}</button>
      </div>
      <div v-if="error" class="notice err" role="alert">{{ error }}</div>
      <div class="list">
        <div v-if="loading" class="skeleton" style="height: 120px" />
        <template v-else-if="found">
          <div class="small muted" style="padding: 6px 10px">{{ t('picker.found', { n: found.length }) }}</div>
          <label v-for="e in found" :key="e.path" class="entry">
            <input type="checkbox" :checked="selected.has(e.path)" @change="click(e)" />
            <File :size="16" /><span class="ellipsis">{{ e.path }}</span><span class="spacer" /><span class="small muted num">{{ bytes(e.size) }}</span>
          </label>
        </template>
        <template v-else>
          <div v-if="!entries.length" class="empty small">{{ t('picker.empty') }}</div>
          <div v-for="e in entries" :key="e.path" role="button" tabindex="0" :aria-disabled="!e.is_dir && !matches(e)" :aria-pressed="e.is_dir ? undefined : selected.has(e.path)" class="entry" :class="{ sel: selected.has(e.path), dim: !e.is_dir && !matches(e) }" @keydown.enter.prevent="click(e)" @keydown.space.prevent="click(e)" @click="click(e)">
            <Folder v-if="e.is_dir" :size="16" class="fi" /><File v-else :size="16" />
            <span class="ellipsis">{{ e.name }}</span><span class="spacer" />
            <span v-if="e.format_hint" class="tag gray">{{ e.format_hint }}</span>
            <span class="small muted num">{{ e.is_dir ? '' : bytes(e.size) }}</span>
          </div>
          <div v-if="listing?.truncated" class="small muted">{{ t('picker.truncated') }}</div>
        </template>
      </div>
      <div class="field">
        <label for="picker-path">{{ t('picker.manual') }}</label>
        <input id="picker-path" v-model="manual" autocomplete="off" spellcheck="false" class="input" placeholder="/vol1/1000/genome/sample.cram" />
      </div>
    </div>
    <template #footer>
      <span v-if="mode === 'files'" class="small muted">{{ t('picker.selected', { n: selected.size }) }}</span>
      <span class="spacer" />
      <button class="btn" @click="emit('close')">{{ t('common.cancel') }}</button>
      <button class="btn primary" :disabled="loading || (mode === 'files' ? !selected.size && !manual.trim() : !listing?.path && !manual.trim())" @click="confirm">{{ t('picker.select') }}</button>
    </template>
  </Modal>
</template>

<style scoped>
.list { border: 1px solid var(--border); border-radius: 10px; max-height: 44vh; overflow: auto; min-height: 120px; }
.entry { display: flex; align-items: center; gap: 8px; padding: 8px 10px; cursor: pointer; border-bottom: 1px solid var(--border); }
.entry:hover { background: var(--card-2); }
.entry.sel { background: var(--primary-soft); }
.entry.dim { opacity: .5; cursor: default; }
.fi { color: var(--warning); }
</style>
