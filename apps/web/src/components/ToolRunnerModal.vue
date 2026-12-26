<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<!-- Schema-driven parameter form for any registered ToolAdapter plugin. -->
<script setup lang="ts">
import { computed, reactive, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRouter } from 'vue-router'
import { FolderOpen, Play, X } from 'lucide-vue-next'
import PathPicker from './PathPicker.vue'
import { api, requestId } from '../api/client'
import type { FileRecord, Job, ParamSpec, ToolCatalogItem } from '../api/types'
import { useApp } from '../stores/app'
import { bytes } from '../utils/format'

const props = defineProps<{ initialFile?: string; item: ToolCatalogItem; files: FileRecord[] }>()
const emit = defineEmits<{ (e: 'close'): void }>()
const { t, locale } = useI18n()
const router = useRouter()
const app = useApp()

const fileId = ref('')
const secondFileId = ref('')
const outputDir = ref('')
const threads = ref(0)
const picker = ref(false)
const submitting = ref(false)
const params = reactive<Record<string, any>>({})

watch(
  () => props.item.descriptor.id,
  () => {
    for (const k of Object.keys(params)) delete params[k]
    for (const p of props.item.descriptor.params) {
      params[p.key] = p.default
    }
    fileId.value = props.files.find(f => f.id === props.initialFile && f.exists && props.item.descriptor.input_formats.includes(f.format))?.id || ''
    secondFileId.value = ''
  },
  { immediate: true },
)

const isEn = computed(() => locale.value === 'en')
const desc = computed(() => props.item.descriptor)
const eligiblePrimary = computed(() =>
  props.files.filter((f) => f.exists && desc.value.input_formats.includes(f.format)),
)
const eligibleSecond = computed(() => {
  const s = desc.value.second_input
  if (!s) return []
  return props.files.filter((f) => f.exists && s.formats.includes(f.format) && f.id !== fileId.value)
})
const canRun = computed(() => {
  if (!fileId.value || submitting.value) return false
  if (desc.value.second_input?.required && !secondFileId.value) return false
  return true
})
const labelOf = (p: ParamSpec) => (isEn.value ? p.label_en : p.label_zh)
const hintOf = (p: ParamSpec) => (isEn.value ? p.description_en : p.description_zh)

async function submit() {
  if (!canRun.value) return
  submitting.value = true
  try {
    const j = await api.post<Job>(`/api/v1/tools/${desc.value.id}/run`, {
      file_id: fileId.value,
      second_file_id: secondFileId.value || null,
      output_dir: outputDir.value.trim() || null,
      threads: threads.value || null,
      params: { ...params },
      client_request_id: requestId(),
    })
    app.toast(t('convert.started'), 'ok')
    emit('close')
    router.push(`/jobs?id=${j.id}`)
  } catch (e) {
    app.fail(e)
  } finally {
    submitting.value = false
  }
}
</script>

<template>
  <div class="overlay" @click.self="emit('close')">
    <div class="card sheet stack">
      <div class="row">
        <div>
          <b style="font-size: 17px">{{ desc.name }}</b>
          <div class="small muted">{{ isEn ? desc.description_en : desc.description_zh }}</div>
        </div>
        <span class="spacer" />
        <button class="btn icon-only sm" :aria-label="t('common.close')" @click="emit('close')"><X :size="16" /></button>
      </div>

      <div class="field">
        <label>{{ t('convert.input') }} ({{ desc.input_formats.join(', ') }})</label>
        <select v-model="fileId" class="select">
          <option value="">{{ t('convert.chooseFile') }}</option>
          <option v-for="f in eligiblePrimary" :key="f.id" :value="f.id">{{ f.display_name }} · {{ bytes(f.byte_size) }}</option>
        </select>
      </div>

      <div v-if="desc.second_input" class="field">
        <label>{{ isEn ? desc.second_input.label_en : desc.second_input.label_zh }}</label>
        <select v-model="secondFileId" class="select">
          <option value="">{{ desc.second_input.required ? t('convert.chooseFile') : t('common.none') }}</option>
          <option v-for="f in eligibleSecond" :key="f.id" :value="f.id">{{ f.display_name }} · {{ bytes(f.byte_size) }}</option>
        </select>
      </div>

      <div v-if="desc.params.length" class="stack params">
        <div v-for="p in desc.params" :key="p.key" class="field">
          <label v-if="p.kind === 'boolean'" class="row" style="cursor: pointer">
            <input v-model="params[p.key]" type="checkbox" />
            <span>{{ labelOf(p) }}</span>
          </label>
          <template v-else-if="p.kind === 'select'">
            <label>{{ labelOf(p) }}</label>
            <select v-model="params[p.key]" class="select">
              <option v-for="opt in p.options" :key="opt.value" :value="opt.value">{{ isEn ? opt.label_en : opt.label_zh }}</option>
            </select>
          </template>
          <template v-else-if="p.kind === 'integer' || p.kind === 'number'">
            <label>{{ labelOf(p) }}</label>
            <input
              v-model.number="params[p.key]"
              class="input"
              type="number"
              :min="p.min ?? undefined"
              :max="p.max ?? undefined"
              :step="p.kind === 'integer' ? 1 : 'any'"
            />
          </template>
          <template v-else>
            <label>{{ labelOf(p) }}</label>
            <input v-model="params[p.key]" class="input" :placeholder="p.placeholder ?? ''" />
          </template>
          <span v-if="hintOf(p)" class="hint">{{ hintOf(p) }}</span>
        </div>
      </div>

      <div class="grid2">
        <div class="field">
          <label>{{ t('convert.outDir') }}</label>
          <div class="row">
            <input v-model="outputDir" class="input" style="flex: 1" :placeholder="t('convert.outDirDefault')" />
            <button class="btn icon-only" @click="picker = true"><FolderOpen :size="16" /></button>
          </div>
        </div>
        <div class="field">
          <label>{{ t('convert.threads') }}</label>
          <select v-model.number="threads" class="select">
            <option :value="0">{{ t('convert.auto') }}</option>
            <option v-for="n in [1, 2, 4, 8, 12, 16]" :key="n" :value="n">{{ n }}</option>
          </select>
        </div>
      </div>

      <div class="notice small">
        {{ t('tools.output') }}: {{ isEn ? desc.output_summary_en : desc.output_summary_zh }}
      </div>

      <div class="row">
        <button class="btn" @click="emit('close')">{{ t('common.cancel') }}</button>
        <span class="spacer" />
        <button class="btn primary" :disabled="!canRun" @click="submit"><Play :size="15" />{{ t('tools.run') }}</button>
      </div>
    </div>
    <PathPicker v-if="picker" mode="dir" @pick="(p) => (outputDir = p[0] ?? outputDir)" @close="picker = false" />
  </div>
</template>

<style scoped>
.overlay { position: fixed; inset: 0; background: rgba(0, 0, 0, 0.5); display: flex; align-items: center; justify-content: center; z-index: 80; padding: 16px; }
.sheet { width: min(640px, 100%); max-height: 90vh; overflow: auto; }
.params { border-top: 1px solid var(--border); border-bottom: 1px solid var(--border); padding: 12px 0; }
.grid2 { display: grid; grid-template-columns: 1fr 180px; gap: 12px; }
@media (max-width: 640px) { .grid2 { grid-template-columns: 1fr; } }
</style>
