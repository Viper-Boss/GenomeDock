<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onDeactivated, ref, useId, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { FileDown } from 'lucide-vue-next'
import type { Job } from '../api/types'
import { api } from '../api/client'
import { extractedReceiptText } from './extractedReceipt'
import { useRecordDownload } from './recordDownload'

const props = defineProps<{ job: Job }>()
const { locale } = useI18n()
const l = (zh: string, en: string) => (locale.value === 'en' ? en : zh)
const record = computed(() => extractedReceiptText(props.job))
const prompt = useId()
const trigger = ref<HTMLButtonElement>()
const cancel = ref<HTMLButtonElement>()
const asking = ref(false)
const busy = ref(false)
const failed = ref(false)
const { requested, notice, download } = useRecordDownload('GenomeDock-extracted.json')
let request: AbortController | undefined
function reset() {
  request?.abort()
  request = undefined
  asking.value = busy.value = failed.value = false
  requested.value = false
}
watch([() => props.job.id, record], reset, { flush: 'sync' })
onDeactivated(reset)
onBeforeUnmount(reset)
function close() {
  reset()
  void nextTick(() => trigger.value?.focus())
}
function open() {
  if (!record.value || asking.value) return
  asking.value = true
  requested.value = false
  failed.value = false
  void nextTick(() => cancel.value?.focus())
}
async function save() {
  const id = props.job.id
  const text = record.value
  if (!text || !asking.value || busy.value) return
  busy.value = true
  request = new AbortController()
  const { signal } = request
  try {
    const fresh = await api.get<Job>('/api/v1/jobs/' + encodeURIComponent(id), signal)
    if (signal.aborted) return
    if (trigger.value?.closest('details')?.open === false) return reset()
    if (fresh.id !== id || extractedReceiptText(fresh) !== text) throw new Error()
    download(text)
    close()
    requested.value = true
  } catch {
    if (!signal.aborted) {
      close()
      failed.value = true
    }
  }
}
</script>

<template>
  <div v-if="record" class="receipt" @keydown.esc="close">
    <button
      type="button"
      id="extracted-export"
      class="btn sm"
      ref="trigger"
      :aria-expanded="asking"
      :disabled="asking"
      @click="open"
    >
      <FileDown :size="15" aria-hidden="true" />{{ l('导出解包核验记录', 'Export extracted file record') }}
    </button>
    <div v-if="asking" class="notice warn" role="group" :aria-labelledby="prompt">
      <p>
        {{
          l(
            '换机时请另存 SHA256SUMS.txt。用它核对 ZIP 后，再用 GenomeDock-extracted.json 核对手动解出的文件。',
            'Save SHA256SUMS.txt separately. On the new device, check the ZIP against that list first, then use GenomeDock-extracted.json to check the files you extracted.',
          )
        }}
      </p>
      <p :id="prompt">
        {{
          l(
            '记录来自本次归档任务，不会重读 ZIP。不含原名、路径或文件内容，摘要仍可能识别文件。请与备份分开，私下保管可信副本。',
            'The record comes from this task without rechecking the ZIP. It contains no original names, paths or file contents. Hashes may identify your files. Keep a trusted copy private and separate from your backup.',
          )
        }}
      </p>
      <p v-if="job.kind === 'instrument_zip'">
        {{
          l(
            '只核对已归档的仪器文件，请保留原目录。',
            'Only archived instrument files are covered. Keep the original folder.',
          )
        }}
      </p>
      <div class="row wrap">
        <button id="extracted-export-cancel" class="btn sm" type="button" ref="cancel" @click="close">
          {{ l('取消', 'Cancel') }}
        </button>
        <button
          id="extracted-export-confirm"
          class="btn primary sm"
          type="button"
          :aria-describedby="prompt"
          :disabled="busy"
          @click="save"
        >
          {{ busy ? l('正在核对任务…', 'Checking task…') : l('确认下载记录', 'Download record') }}
        </button>
      </div>
    </div>
    <p role="status" v-if="requested" class="small muted" id="extracted-export-requested">{{ notice }}</p>
    <p v-if="failed" role="alert" class="notice err">
      {{
        l(
          '未导出记录，请检查原任务和访问权限后重试。',
          'No record exported. Check the original task and access permissions before retrying.',
        )
      }}
    </p>
  </div>
</template>

<style scoped>
.receipt,
.notice {
  display: grid;
  grid-template-columns: minmax(0, 1fr);
  gap: 9px;
  justify-items: start;
  overflow-wrap: anywhere;
}
.receipt {
  margin-top: 8px;
}
.btn {
  white-space: normal;
  max-width: 100%;
  height: auto;
  min-height: 34px;
}
p {
  margin: 0;
}
</style>
