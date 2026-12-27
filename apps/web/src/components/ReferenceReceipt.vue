<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onDeactivated, ref, useId, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { FileDown } from 'lucide-vue-next'
import type { Job } from '../api/types'
import { api } from '../api/client'
import { referenceReceiptText } from './referenceReceipt'
import { useRecordDownload } from './recordDownload'

const props = defineProps<{ job: Job }>()
const { locale } = useI18n()
const en = computed(() => locale.value === 'en')
const preview = computed(() => referenceReceiptText(props.job))
const prompt = useId()
const trigger = ref<HTMLButtonElement>()
const cancel = ref<HTMLButtonElement>()
const asking = ref(false)
const busy = ref(false)
const failed = ref(false)
const { requested, notice, download } = useRecordDownload('GenomeDock-reference.json')
let controller: AbortController | undefined

function dismiss() {
  controller?.abort()
  controller = undefined
  asking.value = false
  busy.value = false
  failed.value = false
  requested.value = false
}
function back() {
  dismiss()
  void nextTick(() => trigger.value?.focus())
}
function ask() {
  if (!preview.value || asking.value) return
  asking.value = true
  requested.value = false
  failed.value = false
  void nextTick(() => cancel.value?.focus())
}
watch([() => props.job.id, preview], dismiss, { flush: 'sync' })
onBeforeUnmount(dismiss)
onDeactivated(dismiss)

async function save() {
  const id = props.job.id
  const expected = preview.value
  if (!expected || !asking.value || busy.value) return
  controller = new AbortController()
  const { signal } = controller
  busy.value = true
  try {
    const fresh = await api.get<Job>('/api/v1/jobs/' + encodeURIComponent(id), signal)
    if (signal.aborted) return
    if (trigger.value?.closest('details')?.open === false) return dismiss()
    const text = referenceReceiptText(fresh)
    if (fresh.id !== id || !text || text !== expected) throw new Error()
    download(text)
    back()
    requested.value = true
  } catch {
    if (!signal.aborted) {
      back()
      failed.value = true
    }
  }
}
</script>
<template>
  <div v-if="preview" class="receipt" @keydown.esc="back">
    <button
      id="reference-export"
      type="button"
      class="btn sm"
      ref="trigger"
      :aria-expanded="asking"
      :disabled="asking"
      @click="ask"
    >
      <FileDown :size="15" aria-hidden="true" />
      {{ en ? 'Export reference record' : '导出参考恢复记录' }}
    </button>
    <div v-if="asking" class="notice warn" role="group" :aria-labelledby="prompt">
      <p>
        {{
          en
            ? 'After moving to another device, use GenomeDock-reference.json to check the uncompressed FASTA. Keep a separate copy of that file.'
            : '换机后，可用 GenomeDock-reference.json 核对解压后的 FASTA。请另行备份这份 FASTA。'
        }}
      </p>
      <p :id="prompt">
        {{
          en
            ? 'The record includes reference details and SHA-256 hashes that may identify your files. Keep it private. It contains no files, names or paths. Export uses the original task without rechecking the files.'
            : '记录含参考摘要和可识别文件的 SHA-256，请私下保管。记录不含文件本身、文件名或路径。导出取自原任务，不会重新核验文件。'
        }}
      </p>
      <div class="row wrap">
        <button id="reference-export-cancel" ref="cancel" type="button" class="btn sm" @click="back">
          {{ en ? 'Cancel' : '取消' }}
        </button>
        <button
          id="reference-export-confirm"
          type="button"
          class="btn primary sm"
          :aria-describedby="prompt"
          :disabled="busy"
          @click="save"
        >
          {{ busy ? (en ? 'Checking task…' : '正在核对任务…') : en ? 'Download record' : '确认下载记录' }}
        </button>
      </div>
    </div>
    <p role="status" v-if="requested" class="small muted" id="reference-export-requested">{{ notice }}</p>
    <p v-if="failed" role="alert" class="notice err">
      {{
        en
          ? 'No record exported. Check task status and permissions, then try again.'
          : '未导出恢复记录，请检查任务状态和访问权限后重试。'
      }}
    </p>
  </div>
</template>
<style scoped>
.receipt,
.notice {
  display: grid;
  grid-template-columns: minmax(0, 1fr);
  justify-items: start;
  gap: 9px;
}
.receipt {
  overflow-wrap: anywhere;
  margin-top: 8px;
}
.receipt button {
  white-space: normal;
  max-width: 100%;
}
p {
  margin: 0;
}
</style>
