<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<!-- Choose files or a folder. Desktop: native OS dialog. NAS/browser: a
     server-side browser restricted to the authorised folders. -->
<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onDeactivated, onMounted, ref, useId, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { ArrowUp, File, Folder, FolderOpen, ScanSearch } from 'lucide-vue-next'
import Modal from './Modal.vue'
import { localPaths, type LocalIssue } from './localPaths'
import { api } from '../api/client'
import type { DirEntry, DirListing } from '../api/types'
import { isTauri, pickDirectory, pickFiles } from '../utils/desktop'
import { bytes } from '../utils/format'

const props = withDefaults(
  defineProps<{
    mode?: 'files' | 'dir'
    multiple?: boolean
    filterExt?: string[]
    title?: string
    maxFiles?: number
    allowedSuffixes?: string[]
    allowLocalPaths?: boolean
  }>(),
  {
    mode: 'files',
    multiple: true,
    allowLocalPaths: false,
  },
)
const emit = defineEmits<{ pick: [paths: string[]]; close: [] }>()
const { t, locale } = useI18n()
const listing = ref<DirListing | null>(null)
const selected = ref<Set<string>>(new Set())
const manual = ref('')
const single = computed(() => props.mode === 'files' && !props.multiple)
const en = computed(() => locale.value === 'en')
const limit = computed(() => {
  const n = props.maxFiles
  return props.mode === 'files' && props.multiple && n && Number.isSafeInteger(n) && n > 0 ? n : null
})
// Native file filters only handle final extensions. Apply any stricter
// suffixes to returned paths as well as browse, discovery and manual input.
const suffixes = computed(() =>
  props.mode === 'files'
    ? (props.allowedSuffixes ?? []).filter(Boolean).map((s) => '.' + s.replace(/^\./, '').toLowerCase())
    : [],
)
function allowed(path: string) {
  const value = path.toLowerCase()
  return !suffixes.value.length || suffixes.value.some((s) => value.endsWith(s))
}
type Problem = LocalIssue | 'native'
function problem(paths: string[]): Problem | null {
  if (limit.value && paths.length > limit.value) return 'limit'
  if (suffixes.value.length && paths.some((p) => !allowed(p))) return 'suffix'
  return null
}
function message(issue: Problem, maximum = limit.value, extensions = suffixes.value) {
  if (issue === 'path')
    return en.value
      ? 'Use complete local paths, one per line. Check for blank lines, invalid characters or network paths.'
      : '请逐行填写完整的本机路径，检查空行、无效字符或网络路径。'
  if (issue === 'duplicate')
    return en.value ? 'Remove duplicate paths before continuing.' : '存在重复路径，请先去重。'
  if (issue === 'limit')
    return en.value
      ? 'Too many files. Select at most ' + maximum + (maximum === 1 ? ' file.' : ' files.')
      : '文件数量超限，每次最多选择 ' + maximum + ' 个文件。'
  if (issue === 'suffix')
    return en.value
      ? 'Select only files ending in ' + extensions.join(', ') + '.'
      : '可选文件后缀为 ' + extensions.join('、') + '。'
  return en.value
    ? 'Could not open the file picker. Try again or cancel.'
    : '无法打开选择窗口，请重试或取消。'
}
const group = useId()
// A ZIP is selectable through browse, but discovery only returns registrable genome files.
const canDiscover = computed(
  () => props.mode === 'files' && !(props.filterExt?.length === 1 && props.filterExt[0] === 'zip'),
)
watch(
  manual,
  (value) => {
    if (single.value && value.trim()) selected.value = new Set()
  },
  { flush: 'sync' },
)
const files = computed(() => {
  const path = manual.value.trim()
  if (!path) return [...selected.value]
  return single.value ? [path] : [...selected.value, path]
})
const issue = computed(() => problem(files.value))
const discoveryWarning = ref(false)
const tooManyFound = computed(
  () => discoveryWarning.value && !!limit.value && (found.value?.length ?? 0) > limit.value,
)
const list = ref<HTMLElement>()
const manualInput = ref<HTMLInputElement>()
async function clear(event: MouseEvent) {
  manual.value = ''
  selected.value = new Set()
  discoveryWarning.value = false
  // The clear button disappears. Keep keyboard focus in the picker.
  await nextTick()
  const first = list.value?.querySelector<HTMLElement>('input, .entry[aria-disabled="false"]')
  if (first) first.focus()
  else if (!event.detail) manualInput.value?.focus()
}
const error = ref('')
const loading = ref(false)
const found = ref<DirEntry[] | null>(null)
const native = isTauri()
const nativeIssue = ref<Problem | null>(null)
const nativeLimit = ref<number | null>(null)
const local = computed(() => native && props.allowLocalPaths)
const windows = native && (navigator.platform ? /^Win/i.test(navigator.platform) : /Windows NT/i.test(navigator.userAgent))
const localMax = computed(() =>
  props.mode === 'dir' || single.value ? 1 : Math.min(limit.value ?? 500, 500),
)
const localExtensions = computed(() =>
  suffixes.value.length ? suffixes.value : (props.filterExt ?? []).map((x) => '.' + x.toLowerCase()),
)
const localInput = ref('')
const systemButton = ref<HTMLButtonElement>()
const closed = ref(false)
const parse = (input: string | string[]) =>
  localPaths(input, windows, localMax.value, localExtensions.value, props.mode === 'dir')
const typed = computed(() => (localInput.value ? parse(localInput.value) : null))
const localIssue = computed(() => nativeIssue.value || typed.value?.issue)
function confirmLocal() {
  const result = typed.value
  if (!local.value || closed.value || loading.value || !result?.paths.length || localIssue.value) return
  emit('pick', result.paths)
  close()
}
let active: AbortController | undefined
onBeforeUnmount(() => {
  closed.value = true
  localInput.value = ''
  active?.abort()
})
onDeactivated(() => {
  if (local.value) close()
})
watch(
  local,
  (enabled, previous) => {
    if (previous && !enabled) close()
  },
  { flush: 'sync' },
)
function close() {
  if (closed.value) return
  closed.value = true
  localInput.value = ''
  active?.abort()
  emit('close')
}

async function browse(task: (signal: AbortSignal) => Promise<void>) {
  active?.abort()
  const controller = new AbortController()
  active = controller
  loading.value = true
  error.value = ''
  found.value = null
  discoveryWarning.value = false
  try {
    await task(controller.signal)
  } catch {
    if (!controller.signal.aborted)
      error.value =
        locale.value === 'en'
          ? 'Cannot read this folder. Check the mount and directory permissions.'
          : '无法读取目录，请检查挂载状态和目录权限。'
  } finally {
    if (!controller.signal.aborted) loading.value = false
  }
}

function load(path?: string | null) {
  if (single.value) selected.value = new Set()
  return browse(async (signal) => {
    const value = await api.post<DirListing>('/api/v1/fs/browse', { path }, signal)
    if (!signal.aborted) listing.value = value
  })
}

async function chooseNative() {
  if (closed.value || loading.value) return
  nativeIssue.value = null
  localInput.value = ''
  loading.value = true
  try {
    let paths: string[]
    if (props.mode === 'dir') {
      const d = await pickDirectory()
      paths = d ? [d] : []
    } else {
      const exts = props.filterExt
      paths = await pickFiles(
        props.multiple,
        exts?.length ? [{ name: 'Genome', extensions: exts }] : undefined,
      )
    }
    if (closed.value || (local.value && !paths.length)) return
    nativeIssue.value = local.value ? parse(paths).issue ?? null : problem(paths)
    nativeLimit.value = limit.value
    if (nativeIssue.value) return
    emit('pick', paths)
    close()
  } catch {
    if (!closed.value) nativeIssue.value = 'native'
  } finally {
    loading.value = false
    if (local.value && !closed.value) await nextTick(() => systemButton.value?.focus())
  }
}
onMounted(() => {
  if (!native) return load(null)
  if (!local.value) return chooseNative()
})

function matches(e: DirEntry) {
  if (!allowed(e.name)) return false
  if (!props.filterExt?.length) return true
  const n = e.name.toLowerCase()
  return props.filterExt.some((x) => n.endsWith('.' + x))
}
const entries = computed(() =>
  (listing.value?.entries ?? []).filter((e) => e.is_dir || props.mode === 'files'),
)
// Discovery recurses. Keep the filename visible and distinguish namesakes by
// their folder relative to the location already displayed in the toolbar.
function subfolder(e: DirEntry) {
  const root = listing.value?.path || ''
  // Discovery can resolve aliases. Keep the actual destination visible in
  // that case, instead of trying to trim off an unrelated filename.
  if (!e.path.endsWith('/' + e.name) && !e.path.endsWith('\\' + e.name)) return e.path
  const parent = e.path.slice(0, -e.name.length).replace(/[\\/]$/, '')
  const base = root.replace(/[\\/]$/, '')
  if (parent === base) return ''
  if (base && (parent.startsWith(base + '/') || parent.startsWith(base + '\\')))
    return parent.slice(base.length + 1)
  return parent
}

function click(e: DirEntry) {
  if (e.is_dir) return load(e.path)
  if (!matches(e)) return
  discoveryWarning.value = false
  if (single.value) {
    manual.value = ''
    selected.value = new Set([e.path])
    return
  }
  const s = new Set(selected.value)
  if (s.has(e.path)) s.delete(e.path)
  else s.add(e.path)
  selected.value = s
}
function discover() {
  const path = listing.value?.path
  if (!path) return
  if (single.value) selected.value = new Set()
  return browse(async (signal) => {
    const value = await api.post<DirEntry[]>('/api/v1/fs/discover', { path, max_depth: 4 }, signal)
    if (signal.aborted) return
    found.value = value.filter((e) => matches(e) && allowed(e.path))
    if (props.multiple) {
      const paths = new Set(found.value.map((f) => f.path))
      discoveryWarning.value = !!limit.value && paths.size > limit.value
      selected.value = tooManyFound.value ? new Set() : paths
    }
  })
}
function confirm() {
  if (closed.value || loading.value) return
  if (props.mode === 'dir') {
    const p = manual.value.trim() || listing.value?.path
    if (p) emit('pick', [p])
  } else {
    if (issue.value || !files.value.length || (single.value && files.value.length !== 1)) return
    emit('pick', files.value)
  }
  close()
}
function confirmTyped(event: KeyboardEvent) {
  if ((!limit.value && !suffixes.value.length) || event.isComposing || event.repeat) return
  event.preventDefault()
  confirm()
}
</script>

<template>
  <Modal
    v-if="local && !closed"
    :title="title || (mode === 'dir' ? t('picker.titleDir') : t('picker.title'))"
    :width="510"
    @close="close"
  >
    <div class="stack local-picker" data-test="local-path-picker">
      <button
        ref="systemButton"
        autofocus
        type="button"
        class="btn primary"
        data-test="local-path-open"
        :disabled="loading"
        @click="chooseNative"
      >
        <FolderOpen :size="17" aria-hidden="true" />
        {{ loading ? (en ? 'Waiting for selection…' : '等待系统选择…') : (en ? 'Open system picker' : '打开系统选择器') }}
      </button>
      <div class="field">
        <label :for="group">{{ en ? 'Or paste local paths' : '或粘贴本机路径' }}</label>
        <textarea
          :id="group"
          v-model="localInput"
          data-test="local-path-input"
          class="input"
          dir="ltr"
          autocomplete="off"
          autocorrect="off"
          autocapitalize="off"
          spellcheck="false"
          :rows="localMax === 1 ? 2 : 4"
          :disabled="loading"
          :aria-invalid="!!typed?.issue"
          :aria-describedby="group + '-hint' + (localIssue ? ' ' + group + '-error' : '')"
          @input="nativeIssue = null"
        />
        <span :id="group + '-hint'" class="small muted">
          {{
            localMax === 1
              ? (en ? 'One absolute path.' : '请输入一条绝对路径。')
              : (en ? 'One absolute path per line, up to ' + localMax + '.' : '每行一条绝对路径，最多 ' + localMax + ' 条。')
          }}
          {{ windows ? (en ? 'Include the drive letter. Outer double quotes are OK.' : '请带盘符，支持外层双引号。') : '' }}
          {{ en ? 'Opening the picker clears this text.' : '打开系统选择器会清空此处文字。' }}
        </span>
      </div>
      <div
        v-if="localIssue"
        :id="group + '-error'"
        role="alert"
        class="notice warn"
        data-test="local-path-error"
        :data-picker-limit="localIssue === 'limit' ? '' : undefined"
      >
        {{ message(localIssue, localMax, localExtensions) }}
      </div>
    </div>
    <template #footer>
      <div class="picker-footer">
        <span class="small muted count" role="status">
          {{ typed?.paths.length ? t('picker.selected', { n: typed.paths.length }) : '' }}
        </span>
        <span class="spacer" />
        <button type="button" class="btn" data-test="local-path-cancel" @click="close">
          {{ t('common.cancel') }}
        </button>
        <button
          type="button"
          class="btn"
          data-test="local-path-confirm"
          :disabled="loading || !typed?.paths.length || !!localIssue"
          @click="confirmLocal"
        >
          {{ en ? 'Use pasted paths' : '确认使用路径' }}
        </button>
      </div>
    </template>
  </Modal>
  <Modal
    v-else-if="native && !closed && nativeIssue"
    :title="title || (mode === 'dir' ? t('picker.titleDir') : t('picker.title'))"
    @close="close"
  >
    <div class="notice warn" role="alert" :data-picker-limit="nativeIssue === 'limit' ? '' : undefined">
      {{ message(nativeIssue, nativeLimit) }}
    </div>
    <template #footer>
      <button type="button" class="btn" @click="close">{{ t('common.cancel') }}</button>
      <button type="button" class="btn primary" data-picker-retry @click="chooseNative">
        {{ en ? 'Choose again' : '重新选择' }}
      </button>
    </template>
  </Modal>
  <Modal
    v-else-if="!native"
    :title="title || (mode === 'dir' ? t('picker.titleDir') : t('picker.title'))"
    :width="720"
    @close="close"
  >
    <div class="stack">
      <div class="row navigation">
        <button class="btn sm" :disabled="!listing?.path" @click="load(listing?.parent ?? null)">
          <ArrowUp :size="15" />{{ t('picker.up') }}
        </button>
        <code>{{ listing?.path ?? t('picker.roots') }}</code>
        <span class="spacer" />
        <button v-if="found" class="btn sm" @click="load(listing?.path)">
          {{ locale === 'en' ? 'Back to folder' : '返回当前目录' }}
        </button>
        <button v-else-if="canDiscover && listing?.path" class="btn sm" @click="discover">
          <ScanSearch :size="15" />{{ t('picker.discover') }}
        </button>
      </div>
      <div v-if="error" class="notice err" role="alert">{{ error }}</div>
      <div ref="list" class="list">
        <div v-if="loading" class="skeleton" style="height: 120px" />
        <template v-else-if="found">
          <div class="small muted" style="padding: 6px 10px">
            {{ t('picker.found', { n: found.length }) }}
          </div>
          <label v-for="(e, i) in found" :key="i + ':' + e.path" class="entry discovered">
            <input
              :type="single ? 'radio' : 'checkbox'"
              :name="single ? group : undefined"
              :checked="selected.has(e.path)"
              @change="click(e)"
            />
            <File :size="16" />
            <span class="identity">
              <bdi>{{ e.name }}</bdi>
              <bdi v-if="subfolder(e)" class="small muted">{{ subfolder(e) }}</bdi>
            </span>
            <span class="small muted num">{{ bytes(e.size) }}</span>
          </label>
        </template>
        <template v-else>
          <div v-if="!entries.length" class="empty small">{{ t('picker.empty') }}</div>
          <div
            v-for="e in entries"
            :key="e.path"
            role="button"
            tabindex="0"
            :aria-disabled="!e.is_dir && !matches(e)"
            :aria-pressed="e.is_dir ? undefined : selected.has(e.path)"
            class="entry"
            :class="{ sel: selected.has(e.path), dim: !e.is_dir && !matches(e) }"
            @keydown.enter.prevent="click(e)"
            @keydown.space.prevent="click(e)"
            @click="click(e)"
          >
            <Folder v-if="e.is_dir" :size="16" class="fi" /><File v-else :size="16" />
            <bdi class="identity">{{ e.name }}</bdi>
            <span v-if="e.format_hint" class="tag gray">{{ e.format_hint }}</span>
            <span class="small muted num">{{ e.is_dir ? '' : bytes(e.size) }}</span>
          </div>
          <div v-if="listing?.truncated" class="small muted">{{ t('picker.truncated') }}</div>
        </template>
      </div>
      <div class="field">
        <label for="picker-path">{{ t('picker.manual') }}</label>
        <input
          ref="manualInput"
          id="picker-path"
          v-model="manual"
          autocomplete="off"
          spellcheck="false"
          class="input"
          :placeholder="
            suffixes.length ? '/vol1/1000/genome/sample' + suffixes[0] : '/vol1/1000/genome/sample.cram'
          "
          @keydown.enter="confirmTyped"
        />
      </div>
    </div>
    <template #footer>
      <div class="picker-footer">
        <div
          v-if="issue || tooManyFound"
          class="notice warn"
          role="alert"
          :data-picker-limit="issue === 'limit' || tooManyFound ? '' : undefined"
        >
          <span v-if="issue">{{ message(issue) }}</span>
          <span v-else>{{
            en
              ? 'Too many matches. Manually select up to ' + limit + (limit === 1 ? ' file.' : ' files.')
              : '匹配文件过多，未自动勾选。请手动选择，最多 ' + limit + ' 个文件。'
          }}</span>
        </div>
        <span v-if="mode === 'files'" class="small muted count" role="status"
          >{{ t('picker.selected', { n: files.length })
          }}<template v-if="limit"> / {{ limit }}</template></span
        >
        <button
          v-if="(limit || suffixes.length) && (files.length || tooManyFound)"
          type="button"
          class="btn sm"
          data-picker-clear
          :disabled="loading"
          @click="clear"
        >
          {{ en ? 'Clear' : '清空' }}
        </button>
        <span class="spacer" />
        <button type="button" class="btn" @click="close">{{ t('common.cancel') }}</button>
        <button
          type="button"
          class="btn primary"
          :disabled="
            loading || !!issue || (mode === 'files' ? !files.length : !listing?.path && !manual.trim())
          "
          @click="confirm"
        >
          {{ t('picker.select') }}
        </button>
      </div>
    </template>
  </Modal>
</template>

<style scoped>
.local-picker {
  overflow-wrap: anywhere;
}
.local-picker textarea {
  width: 100%;
  font-family: ui-monospace, monospace;
  line-height: 1.5;
  max-height: 32vh;
}
.navigation code,
.identity {
  min-width: 0;
  overflow-wrap: anywhere;
  white-space: pre-wrap;
}
.navigation .btn {
  flex-shrink: 0;
}
.identity {
  flex: 1;
}
.identity bdi {
  display: block;
}
.entry .num {
  white-space: nowrap;
}
.entry:focus-visible,
.discovered:focus-within {
  outline: 2px solid var(--primary);
  outline-offset: -2px;
}
.list {
  border: 1px solid var(--border);
  border-radius: 10px;
  max-height: 44vh;
  overflow: auto;
  min-height: 120px;
}
.entry {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 8px 10px;
  cursor: pointer;
  border-bottom: 1px solid var(--border);
}
.entry:hover {
  background: var(--card-2);
}
.entry.sel {
  background: var(--primary-soft);
}
.entry.dim {
  opacity: 0.5;
  cursor: default;
}
.fi {
  color: var(--warning);
}
.picker-footer {
  width: 100%;
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 8px;
}
.picker-footer .notice {
  width: 100%;
  overflow-wrap: anywhere;
}
@media (max-width: 520px) {
  .navigation,
  .entry {
    flex-wrap: wrap;
  }
  .navigation code {
    order: 1;
    width: 100%;
    font-size: 12px;
  }
  .entry .identity {
    flex-basis: calc(100% - 56px);
  }
  .entry .num {
    margin-left: auto;
  }
  .count {
    width: 100%;
  }
}
</style>
