<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRouter } from 'vue-router'
import type { Job } from '../api/types'
import { bytes } from '../utils/format'
import PortableExtracted from './PortableExtracted.vue'

const props = defineProps<{ job: Job }>()
const router = useRouter()
const { locale } = useI18n()
const en = computed(() => locale.value === 'en')
const portable = computed(() => props.job.params?.portable === true || props.job.result?.portable === true)
const match = computed(() => {
  const { state, result } = props.job
  return (
    props.job.kind === 'pack_verify' &&
    state === 'completed' &&
    !props.job.error_code &&
    props.job.params?.recovered !== true &&
    result?.recovered !== true &&
    result?.verified === true &&
    Number.isSafeInteger(result.bytes) &&
    result.bytes > 0 &&
    Number.isSafeInteger(result.index_bytes) &&
    result.index_bytes >= 0 &&
    Number.isSafeInteger(result.bytes + result.index_bytes) &&
    (!portable.value || (props.job.params?.portable === true && result.portable === true))
  )
})
const status = computed(() => {
  if (match.value) return 'match'
  if (props.job.error_code === 'CHECKSUM_FAILED') return 'mismatch'
  if (props.job.error_code === 'REFERENCE_MISMATCH') return 'reference'
  return 'unverified'
})
const title = computed(() => {
  if (match.value)
    return portable.value
      ? en.value
        ? 'SHA-256 matches your checksum list'
        : 'SHA-256 与所选清单一致'
      : en.value
        ? 'SHA-256 matches the saved archive record'
        : 'SHA-256 与原归档记录一致'
  if (status.value === 'reference')
    return en.value ? 'Reference file mismatch. Keep your other copies.' : '参考文件不匹配，请保留其他副本'
  if (status.value === 'mismatch')
    return en.value ? 'SHA-256 mismatch · keep your other copies' : '校验值不一致，请保留其他副本'
  return en.value ? 'Verification incomplete' : '未完成核验'
})
const origin = computed(() => {
  if (portable.value) return 'SHA256SUMS.txt'
  if (props.job.result?.copy) return en.value ? 'Backup copy' : '备份副本'
  return en.value ? 'Original output' : '原输出'
})
const previous = computed(() => {
  const id = props.job.params?.source_job_id
  return !portable.value && typeof id === 'string' && /^[a-zA-Z0-9_-]{1,128}$/.test(id) ? id : ''
})
</script>

<template>
  <section
    v-if="job.state === 'completed' || job.state === 'failed'"
    id="pack-verified"
    class="notice stack small"
    :class="match ? 'ok' : 'err'"
    :data-code="status"
    role="status"
  >
    <b>{{ title }}</b>
    <span v-if="match">
      {{ origin }} · {{ job.result.index_bytes ? 'CRAM + CRAI' : 'ZIP' }} ·
      {{ bytes(job.result.bytes + job.result.index_bytes) }}
    </span>
    <span v-if="match" data-test="checked-scope">
      {{
        job.result.index_bytes
          ? en
            ? 'File bytes checked. CRAM decoding was not tested.'
            : '已核对文件字节，未测试 CRAM 解码。'
          : en
            ? 'ZIP bytes checked. Extracted files have not been checked.'
            : '已核对 ZIP 文件字节，尚未核对解包文件。'
      }}
    </span>
    <template v-if="portable">
      <span v-if="match && job.result.reference_verified === true" data-test="reference-verified">
        {{
          en
            ? 'Reference verified. FASTA bytes match the receipt, and sequence digests match your library.'
            : '已核对参考。FASTA 文件字节与参考记录一致，逐序列摘要也与本地参考库一致。'
        }}
      </span>
      <span v-else-if="status === 'reference'">
        {{
          en
            ? 'Check the original FASTA. Line breaks and letter case affect the file checksum even if sequences match.'
            : '请核对原 FASTA。即使序列相同，换行或大小写变化也会改变文件校验值。'
        }}
      </span>
      <span v-else-if="match">{{ en ? 'The reference was not checked.' : '本次未核对参考文件。' }}</span>
      <span>{{
        en
          ? 'Only trusted records can serve as a baseline. This check cannot establish origin or confirm that files will decode.'
          : '请使用自己信任的清单。核验无法证明文件来源，也不能保证能正常解码。'
      }}</span>
      <div>
        <button class="btn sm" @click="router.push({ path: '/convert', query: { kind: 'pack_verify' } })">
          {{ en ? 'Check another file' : '复查其他文件' }}
        </button>
      </div>
    </template>
    <template v-else>
      <span>{{
        en
          ? 'Compares saved bytes only. The reference and biological content were not evaluated.'
          : '仅比对归档记录中的文件字节，未重新核验参考或测序内容。'
      }}</span>
      <div v-if="previous">
        <button class="btn sm" @click="router.push({ path: '/jobs', query: { id: previous } })">
          {{ en ? 'Open original job' : '查看原归档任务' }}
        </button>
      </div>
    </template>
  </section>
  <PortableExtracted v-if="portable && match && job.result.index_bytes === 0" :key="job.id" :job="job" />
</template>
