<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { computed, onBeforeUnmount, onDeactivated, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { useApp } from '../../stores/app'
import ReadPack from '../ReadPack.vue'
import InstrumentPack from '../InstrumentPack.vue'
import ActionCheck from './actionCheck.vue'
import { actionId, type ActionKind } from './action'

const props = withDefaults(
  defineProps<{
    kind: ActionKind
    fileIds?: string[]
    referenceId?: string
    active?: boolean
  }>(),
  { active: true },
)
const emit = defineEmits<{
  busy: [value: boolean]
  submitted: [id: string]
  context: [fileIds: string[], referenceId?: string]
}>()
const { locale } = useI18n()
const app = useApp()
const finished = ref(false)
const enabled = computed(() => props.active && !finished.value && !!app.auth?.authenticated)
const ids = computed(() => props.fileIds ?? [])
const reference = computed(() => (actionId(props.referenceId) ? props.referenceId : undefined))
const key = computed(() => JSON.stringify([props.kind, ids.value, reference.value]))
let submitting = false
function busy(value: boolean) {
  if (submitting === value || (value && !enabled.value)) return
  submitting = value
  emit('busy', value)
}
watch(key, () => busy(false), { flush: 'sync' })

// Retire an old turn permanently. A later login or keep-alive activation
// must not resurrect a checked box or accept a delayed receipt.
function retire() {
  finished.value = true
  busy(false)
}
onDeactivated(retire)
onBeforeUnmount(retire)
watch(() => app.auth, retire, { flush: 'sync' })
watch(
  () => props.active,
  (active) => {
    if (!active) retire()
  },
  { flush: 'sync' },
)
function submitted(id: string) {
  if (!enabled.value || !actionId(id)) return
  retire()
  emit('submitted', id)
}
function context(files: string[], refId?: string) {
  if (!enabled.value || !files.every(actionId) || (refId !== undefined && !actionId(refId))) return
  emit('context', files, refId)
}
</script>

<template>
  <section v-if="enabled" class="assistant-action" data-test="assistant-action">
    <ActionCheck
      v-if="kind === 'sha256' || kind === 'quickcheck'"
      :key="key"
      :kind="kind"
      :file-ids="ids"
      @busy="busy"
      @submitted="submitted"
      @context="context"
    />
    <ReadPack
      v-else-if="kind === 'reads_cram' || kind === 'reads_zip'"
      :key="key"
      :embedded="kind"
      :initial-file="ids.length > 2 ? '' : ids[0]"
      :initial-mate="ids[1]"
      :initial-reference="reference"
      @busy="busy"
      @submitted="submitted"
      @context="context"
    />
    <InstrumentPack
      v-else-if="kind === 'instrument_zip'"
      :key="key"
      embedded
      :initial-reference="reference"
      @busy="busy"
      @submitted="submitted"
      @context="context"
    />
    <p v-else class="notice warn small" role="alert">
      {{ locale === 'en' ? 'This action is unavailable.' : '当前操作不可用。' }}
    </p>
  </section>
</template>

<style scoped>
.assistant-action {
  width: 100%;
  min-width: 0;
  overflow-wrap: anywhere;
  container-type: inline-size;
}
.assistant-action :deep(.pack-grid),
.assistant-action :deep(.body-grid),
.assistant-action :deep(.instrument),
.assistant-action :deep(.packing) {
  grid-template-columns: minmax(0, 1fr);
  gap: 10px;
}
.assistant-action :deep(.card) {
  min-width: 0;
  padding: 14px;
  gap: 11px;
  box-shadow: none;
}
.assistant-action :deep(.stack),
.assistant-action :deep(.field),
.assistant-action :deep(.row > *),
.assistant-action :deep(select),
.assistant-action :deep(.input) {
  min-width: 0;
  max-width: 100%;
}
.assistant-action :deep(.btn:not(.icon-only)) {
  white-space: normal;
  height: auto;
  min-height: 34px;
}
@container (max-width: 490px) {
  .assistant-action :deep(.layout),
  .assistant-action :deep(.reasons),
  .assistant-action :deep(.read-files.two) {
    grid-template-columns: minmax(0, 1fr);
  }
  .assistant-action :deep(.intro > .badge),
  .assistant-action :deep(.intro > .arrow) {
    display: none;
  }
  .assistant-action :deep(.card) {
    padding: 11px;
  }
}
</style>
