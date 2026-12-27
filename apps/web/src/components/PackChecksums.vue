<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, ref, useId, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { Download } from 'lucide-vue-next'
import type { Job } from '../api/types'
import { api } from '../api/client'
import { receipt, sumsText } from './packChecksums'

const props = defineProps<{ job: Job }>()
const { locale } = useI18n()
const en = computed(() => locale.value === 'en')
const source = computed(() => receipt(props.job))
const prompt = useId()
const trigger = ref<HTMLButtonElement>()
const cancel = ref<HTMLButtonElement>()
const asking = ref(false)
const failed = ref(false)
const busy = ref(false)
let controller: AbortController | undefined
function dismiss() {
  controller?.abort()
  controller = undefined
  asking.value = false
  busy.value = false
  failed.value = false
}
function back() {
  dismiss()
  void nextTick(() => trigger.value?.focus())
}
function ask() {
  if (!source.value || asking.value) return
  asking.value = true
  failed.value = false
  void nextTick(() => cancel.value?.focus())
}
watch(
  [() => source.value?.id, () => source.value?.kind, () => source.value?.output, () => source.value?.index],
  dismiss,
  { flush: 'sync' },
)
onBeforeUnmount(dismiss)
async function save() {
  const expected = source.value
  if (!expected || !asking.value || busy.value) return
  controller = new AbortController()
  const { signal } = controller
  busy.value = true
  try {
    const path = '/api/v1/jobs/' + encodeURIComponent(expected.id)
    const current = receipt(await api.get<Job>(path, signal))
    if (signal.aborted) return
    if (
      !current ||
      current.id !== expected.id ||
      current.kind !== expected.kind ||
      current.output !== expected.output ||
      current.index !== expected.index
    )
      throw new Error()
    // Do not reuse a previously revealed output path. Request current access last.
    const output = await api.post<{ path: string }>(path + '/archive-path', {}, signal)
    if (signal.aborted || trigger.value?.closest('details')?.open === false) return
    const text = sumsText(current, output.path)
    if (!text) throw new Error()
    const link = document.createElement('a')
    link.download = 'SHA256SUMS.txt'
    const url = URL.createObjectURL(new Blob([text], { type: 'text/plain;charset=utf-8' }))
    try {
      link.href = url
      link.click()
    } finally {
      setTimeout(() => URL.revokeObjectURL(url), 1000)
    }
    back()
  } catch {
    if (!signal.aborted) {
      back()
      failed.value = true
    }
  }
}
</script>
<template>
  <div v-if="source" class="export" @keydown.esc="back">
    <button
      id="pack-export"
      type="button"
      class="btn sm"
      ref="trigger"
      :aria-expanded="asking"
      :disabled="asking"
      @click="ask"
    >
      <Download :size="14" aria-hidden="true" />{{ en ? 'Export checksum list' : '导出校验清单' }}
    </button>
    <div v-if="asking" class="notice warn small" role="group" :aria-labelledby="prompt">
      <p :id="prompt">
        {{
          en
            ? 'SHA256SUMS.txt contains output file names and SHA-256 hashes that may identify your files. Keep it private. These values come from the original task, without rechecking the files.'
            : 'SHA256SUMS.txt 含输出文件名和 SHA-256，可能关联到个人，请妥善保管。清单取自原任务记录，不会重新核验文件。'
        }}
      </p>
      <p>
        {{ source.index ? 'CRAM + CRAI' : 'ZIP' }} ·
        {{ en ? 'No folders, inputs or reference.' : '不含目录、输入文件和参考信息。' }}
      </p>
      <div class="row wrap">
        <button type="button" id="pack-export-cancel" ref="cancel" class="btn sm" @click="back">
          {{ en ? 'Cancel' : '取消' }}
        </button>
        <button
          type="button"
          id="pack-export-confirm"
          class="btn sm primary"
          :disabled="busy"
          :aria-describedby="prompt"
          @click="save"
        >
          {{ busy ? (en ? 'Checking access…' : '检查权限中…') : en ? 'Download list' : '确认下载清单' }}
        </button>
      </div>
    </div>
    <p role="alert" v-if="failed" class="notice err small">
      {{
        en
          ? 'No list exported. Check task status, permissions and file name safety, then try again.'
          : '未导出，请核对任务状态、目录权限和文件名是否安全后重试。'
      }}
    </p>
  </div>
</template>
<style scoped>
.export,
.notice {
  display: grid;
  gap: 9px;
  justify-items: start;
  line-height: 1.6;
}
.export {
  margin-top: 12px;
}
p {
  margin: 0;
}
</style>
