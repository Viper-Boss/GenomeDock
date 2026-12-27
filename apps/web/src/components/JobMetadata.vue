<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'
import type { Job } from '../api/types'
import { bytes, dateTime, elapsed } from '../utils/format'
const props = defineProps<{ job: Job }>()
const { t, locale } = useI18n()
const en = computed(() => locale.value === 'en')
const tools = computed(() => {
  const { kind, result, tool_versions } = props.job
  const named = (label: string, version?: string) => (version ? label + ' ' + version : label)
  switch (kind) {
    case 'gene_import':
    case 'gencode_update':
      return named('SQLite · GTF', result?.release)
    case 'reads_zip':
    case 'instrument_zip':
      return 'ZIP · SHA-256'
    case 'pack_verify':
    case 'sha256':
      return 'SHA-256'
    case 'reads_cram':
      return [named('Minimap2', result?.minimap2), named('samtools', result?.samtools)].join(' · ')
    case 'vcf_liftover':
      return named('Picard · BCFtools', tool_versions?.bcftools?.version)
  }
  if (kind.startsWith('clinvar_')) return 'SQLite · ClinVar'
  if (result?.tool_id)
    return named(result.tool_id, result.engine_version ?? result.minimap2 ?? result.bcftools)
  if (kind.startsWith('vcf_')) return named('bcftools', tool_versions?.bcftools?.version)
  return named('samtools', tool_versions?.samtools?.version)
})
const output = computed(() => {
  const { kind, result, output_redacted } = props.job
  if (kind === 'pack_verify') return en.value ? 'Read only' : '只读'
  if (kind === 'reads_cram') return 'CRAM + CRAI'
  if (kind === 'reads_zip' || kind === 'instrument_zip') return 'ZIP'
  return result?.output_file_id ?? (output_redacted ? '•••' : '—')
})
const volume = computed(() => {
  const { kind, result, bytes_written } = props.job
  if (kind === 'pack_verify')
    return {
      label: en.value ? 'Checked' : '已复查',
      value: result?.verified ? result.bytes + (result.index_bytes ?? 0) : bytes_written,
    }
  if (
    (kind.startsWith('clinvar_') && !(kind === 'clinvar_annotate' && result?.bytes)) ||
    ['gene_import', 'gencode_update'].includes(kind)
  ) {
    return { label: en.value ? 'Processed' : '已处理', value: bytes_written }
  }
  return { label: t('jobs.written'), value: result?.bytes ?? bytes_written }
})
</script>
<template>
  <dl class="kv">
    <dt>ID</dt>
    <dd class="mono small">{{ job.id }}</dd>
    <dt>{{ t('jobs.stage') }}</dt>
    <dd>{{ job.stage ?? '—' }}</dd>
    <dt>{{ t('jobs.input') }}</dt>
    <dd>{{ job.input_file_id ?? '—' }}</dd>
    <dt>{{ t('jobs.output') }}</dt>
    <dd>{{ output }}</dd>
    <dt>{{ volume.label }}</dt>
    <dd class="num">{{ bytes(volume.value) }}</dd>
    <dt>{{ t('jobs.created') }}</dt>
    <dd>{{ dateTime(job.created_at, locale) }}</dd>
    <dt>{{ t('jobs.elapsed') }}</dt>
    <dd>{{ elapsed(job.started_at, job.finished_at) }}</dd>
    <dt>{{ t('jobs.tools') }}</dt>
    <dd class="small">{{ tools }}</dd>
  </dl>
</template>
