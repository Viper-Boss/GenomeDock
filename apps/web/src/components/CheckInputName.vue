<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { computed, onBeforeUnmount, onDeactivated, onMounted, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { Eye, EyeOff } from 'lucide-vue-next'
import { api } from '../api/client'
import type { FileDetail, Job } from '../api/types'
import { useApp } from '../stores/app'
import { useLive } from '../stores/live'

const props = defineProps<{ job: Job }>()
const app = useApp()
const live = useLive()
const { locale } = useI18n()
const en = computed(() => locale.value === 'en')
const name = ref('')
const busy = ref(false)
const failed = ref(false)
const inputId = computed(() => {
  const { input_file_id: id, params } = props.job
  if (
    !app.auth?.authenticated ||
    typeof id !== 'string' ||
    !/^[a-zA-Z0-9][a-zA-Z0-9_-]{0,127}$/.test(id) ||
    id in Object.prototype
  )
    return null
  if (params?.request && (params.request.file_id !== id || params.request.kind !== props.job.kind)) return null
  return id
})
let pending: AbortController | undefined
function hide() {
  pending?.abort()
  pending = undefined
  busy.value = failed.value = false
  name.value = ''
}
function visibility() {
  if (document.hidden) hide()
}
onMounted(() => document.addEventListener('visibilitychange', visibility))
onBeforeUnmount(() => {
  document.removeEventListener('visibilitychange', visibility)
  hide()
})
onDeactivated(hide)
watch([inputId, () => props.job.id, () => app.auth, () => live.filesTick, () => live.connected], hide, {
  flush: 'sync',
})

async function toggle() {
  if (busy.value || name.value) return hide()
  const id = inputId.value
  if (!id) return
  busy.value = true
  failed.value = false
  const owner = new AbortController()
  pending = owner
  try {
    // File details include private paths and sample metadata. Retain only a checked basename.
    const { file } = await api.get<FileDetail>('/api/v1/files/' + encodeURIComponent(id), owner.signal)
    if (owner.signal.aborted || id !== inputId.value) return
    const value = file.display_name
    if (
      file.id !== id ||
      file.exists !== true ||
      typeof value !== 'string' ||
      !value.trim() ||
      value === '.' ||
      value === '..' ||
      /[\\/:\p{Cc}\p{Cf}\p{Zl}\p{Zp}\uFFFD]/u.test(value) ||
      typeof file.path !== 'string' ||
      !/^(?:[a-z]:[\\/]|\/|\\\\)/i.test(file.path) ||
      file.path.slice(Math.max(file.path.lastIndexOf('/'), file.path.lastIndexOf('\\')) + 1) !== value
    ) {
      failed.value = true
      return
    }
    name.value = value
  } catch {
    if (!owner.signal.aborted) failed.value = true
  } finally {
    if (pending === owner) {
      pending = undefined
      busy.value = false
    }
  }
}
</script>

<template>
  <div v-if="inputId" class="row wrap" @keydown.esc.prevent="hide">
    <button
      id="check-input-toggle"
      type="button"
      class="btn sm"
      :aria-expanded="!!name"
      @click="toggle"
    >
      <EyeOff v-if="name || busy" :size="14" aria-hidden="true" />
      <Eye v-else :size="14" aria-hidden="true" />
      <template v-if="busy">{{ en ? 'Cancel lookup' : '取消查询' }}</template>
      <template v-else-if="name">{{ en ? 'Hide file name' : '隐藏文件名' }}</template>
      <template v-else>{{ en ? 'Show input file name' : '查看输入文件名' }}</template>
    </button>
    <span role="status" class="small" :aria-busy="busy">
      <bdi v-if="name" id="check-input-name">{{ name }}</bdi>
      <span v-else-if="failed" class="warn">
        {{ en ? 'File name unavailable. Check registration and access.' : '无法查看文件名，请检查登记和访问权限。' }}
      </span>
    </span>
  </div>
</template>

<style scoped>
[role='status'] {
  min-width: 0;
  overflow-wrap: anywhere;
}
</style>
