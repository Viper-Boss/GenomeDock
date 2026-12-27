<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'
import type { Job } from '../api/types'
import { bytes } from '../utils/format'

const props = defineProps<{ job: Job }>()
const { locale } = useI18n()
const l = (zh: string, en: string) => (locale.value === 'en' ? en : zh)
const visible = computed(
  () =>
    props.job.kind === 'pack_verify' &&
    props.job.params?.recovered === true &&
    ['failed', 'completed', 'cancelled', 'interrupted'].includes(props.job.state),
)
const source = computed(() => {
  const params = props.job.params
  const id = params?.source_job_id
  return params?.recovered === true &&
    params.portable !== true &&
    ['reads_zip', 'instrument_zip'].includes(params.source_kind) &&
    typeof id === 'string' &&
    /^[a-zA-Z0-9_-]{1,128}$/.test(id) &&
    id !== props.job.id
    ? id
    : ''
})
const fromReceipt = computed(() => props.job.params?.from_receipt === true)
const instrument = computed(() => props.job.params?.source_kind === 'instrument_zip')
const match = computed(() => {
  const { state, result, params, error_code } = props.job
  if (
    state !== 'completed' ||
    error_code ||
    !source.value ||
    result?.verified !== true ||
    result.recovered !== true ||
    result.portable === true ||
    (fromReceipt.value ? result.from_receipt !== true : result.from_receipt !== undefined) ||
    (params.from_receipt !== undefined && !fromReceipt.value) ||
    result.source_job_id !== source.value ||
    result.source_kind !== params.source_kind ||
    !Number.isSafeInteger(result.files) ||
    result.files < 1 ||
    !Number.isSafeInteger(result.bytes) ||
    !Number.isSafeInteger(result.skipped) ||
    result.skipped < 0
  )
    return false
  // Empty instrument files are allowed. FASTQ results count expected reads
  // files only, so there can be no skipped-entry count for that mode.
  return instrument.value
    ? result.files <= 40000 &&
        result.files + result.skipped <= 100000 &&
        Number.isSafeInteger(result.source_skipped) &&
        result.source_skipped >= 0 &&
        result.files + result.source_skipped <= 100000 &&
        result.bytes >= 0 &&
        result.bytes <= 8 * 1024 ** 4
    : result.files <= 2 && result.bytes > 0 && result.skipped === 0
})
const code = computed(() =>
  match.value
    ? 'match'
    : props.job.state === 'failed' && props.job.error_code === 'CHECKSUM_FAILED'
      ? 'mismatch'
      : 'unverified',
)
</script>

<template>
  <section
    v-if="visible"
    id="extract-result"
    class="notice small extracted"
    :class="{ ok: match, err: code === 'mismatch' }"
    :data-code="code"
    role="status"
  >
    <template v-if="match">
      <b>{{
        fromReceipt
          ? l('核对范围内的解包文件与导出的记录一致', 'Checked files match the exported receipt')
          : l('核对范围内的解包文件与归档记录一致', 'Checked files match the archive record')
      }}</b>
      <p v-if="fromReceipt" data-test="receipt-scope">
        {{
          l(
            '已与之前核对通过的 ZIP 记录关联。本次只核对所选目录，未重读 ZIP。请确认记录来自可信来源。',
            'Linked to a previous ZIP check. This job read the selected folder only. The ZIP was not rechecked. Use a receipt you trust.',
          )
        }}
      </p>
      <div class="row wrap">
        <span>{{ l('核对文件', 'Files checked') }} {{ job.result.files.toLocaleString() }}</span>
        <span>{{ bytes(job.result.bytes) }}</span>
      </div>
      <div v-if="instrument" class="row wrap">
        <span
          >{{ l('原归档跳过', 'Skipped at packing') }} {{ job.result.source_skipped.toLocaleString() }}</span
        >
        <span
          >{{ l('解包目录跳过', 'Skipped in this folder') }} {{ job.result.skipped.toLocaleString() }}</span
        >
      </div>
      <p v-if="instrument">
        {{
          l(
            '仅核对可识别的仪器文件，比较相对路径、大小和 SHA-256。跳过的目录只计一项，未核对其内容。不能据此判断整个运行目录已恢复。',
            'Only recognized instrument files were compared by relative path, size and SHA-256. A skipped folder counts once and its contents were not checked. This cannot confirm recovery of the entire run.',
          )
        }}
      </p>
      <p v-else>
        {{
          l(
            '仅核对预期 FASTQ 文件的大小和 SHA-256，目录内其他内容未检查。',
            'Only expected FASTQ files were checked by size and SHA-256. Other folder contents were not checked.',
          )
        }}
      </p>
      <p>
        {{
          l(
            '不能证明备份独立，请保留原件。',
            'A match cannot prove the backup is independent. Keep the originals.',
          )
        }}
      </p>
    </template>
    <b v-else-if="code === 'mismatch'">{{
      l(
        '解包文件与归档记录不一致。请保留原件，核对目录与文件。',
        'Extracted files differ from the record. Keep the originals and check the folder and files.',
      )
    }}</b>
    <b v-else>{{
      l('未能确认解包文件一致，请保留原件。', 'Extracted files have not been verified. Keep the originals.')
    }}</b>
    <div v-if="source">
      <router-link id="extract-source" class="btn sm" :to="{ path: '/jobs', query: { id: source } }">{{
        fromReceipt
          ? l('查看此前的 ZIP 核验', 'Open prior ZIP check')
          : l('查看原归档任务', 'Open original job')
      }}</router-link>
    </div>
  </section>
</template>

<style scoped>
.extracted {
  display: grid;
  grid-template-columns: minmax(0, 1fr);
  gap: 8px;
  line-height: 1.6;
  overflow-wrap: anywhere;
}
p {
  margin: 0;
}
.row span {
  font-variant-numeric: tabular-nums;
}
</style>
