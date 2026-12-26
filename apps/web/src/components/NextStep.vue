<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { api } from '../api/client'
import { bytes } from '../utils/format'
import type { FileRecord, FileDetail } from '../api/types'

const props = defineProps<{files: FileRecord[]}>()
const { locale } = useI18n()
const l = (zh: string, en: string) => locale.value === 'en' ? en : zh
const id = ref('')
const file = computed(() => props.files.find(f => f.id === id.value) ?? props.files[0])
const info = ref<FileDetail>()
const failed = ref(false)
watch([() => file.value?.id, () => file.value?.reference_id, () => file.value?.mtime,()=>file.value?.exists], async (_, __, cleanup) => {
  let stale = false
  cleanup(() => { stale = true })
  info.value = undefined
  failed.value = false
  if (!file.value?.exists) return
  try {
    const data = await api.get<FileDetail>('/api/v1/files/' + file.value.id)
    if (!stale) info.value = data
  } catch { if (!stale) failed.value = true }
}, { immediate: true })
const samples = computed(() => [...new Set(file.value?.header?.read_groups.map(r => r.sample).filter(Boolean))].join(', '))
const exact = computed(() => info.value?.matches.find(m => m.reference_id === file.value?.reference_id && m.report.status === 'exact' && m.report.md5_verified))
const align = computed(() => ['cram','bam'].includes(file.value?.format || ''))
const cram = computed(() => file.value?.format === 'cram')
</script>
<template>
  <section class="card guide stack">
    <div class="row wrap">
      <strong>{{ l('下一步','Next step') }}</strong>
      <select v-if="file" class="select" :aria-label="l('最近文件','Recent files')" :value="file.id" @change="id = ($event.target as HTMLSelectElement).value">
        <option v-for="f in files" :key="f.id" :value="f.id">{{ f.display_name }}</option>
      </select>
      <span class="spacer"/>
      <router-link class="btn sm" to="/files">{{ l('全部文件','All files') }}</router-link>
    </div>
    <p v-if="!file">{{ l('先导入本机文件或 NAS 目录。识别格式后再决定是否转换或质控，原件保留在原处。','Choose data to identify its format. Originals stay in place. No automatic conversion.') }}</p>
    <p v-else-if="!file.exists || failed" role="alert">{{ l('无法读取，请检查目录权限或重新导入。','Check folder access or import again.') }}</p>
    <template v-else>
      <div class="row wrap small muted meta">
        <b class="tag">{{ file.format.toUpperCase() }}</b>{{ bytes(file.byte_size) }}
        <span>{{ l('样本','Sample') }} · {{ samples || '—' }}</span>
        <span>{{ l('实测深度','Measured depth') }} · {{ file.computed_depth == null ? '—' : file.computed_depth.toFixed(1)+'×' }}</span>
        <span>{{ l('所在卷可用','Free on input volume') }} · {{ bytes(info?.volume_available ?? null) }}</span>
      </div>
      <template v-if="align">
        <div v-if="exact" class="small">{{ exact.reference_name }} · M5 {{ exact.report.matched_md5 }}/{{ exact.report.total }}</div>
        <div v-else class="small">{{ l('参考未确认。请向测序方核实版本并导入对应 FASTA，名称和长度无法证明序列相同。','Confirm the original reference with the provider and import its FASTA. Names and lengths alone are insufficient.') }}
          <div v-for="m in info?.matches" :key="m.reference_id">{{ m.reference_name }} · M5 {{ m.report.matched_md5 }}/{{ m.report.total }} · {{ l('冲突','Conflicts') }} {{ m.report.conflicts }} · {{ l('缺失','Missing') }} {{ m.report.missing }}</div>
        </div>
        <div class="row wrap">
          <router-link v-if="!exact" class="btn primary" to="/references">{{ l('导入参考','Import reference') }}</router-link>
          <router-link v-if="!cram || exact" class="btn" :to="{path:'/convert', query:{file:file.id,kind:cram?'cram_to_bam':'bam_to_cram'}}">{{ cram ? l('解压为 BAM','Decode to BAM') : l('压缩为 CRAM','Encode to CRAM') }}</router-link>
          <router-link v-if="!cram || exact" class="btn" :to="{path:'/convert',query:{file:file.id,kind:'to_fastq'}}">{{ l('提取 FASTQ','Extract FASTQ') }}</router-link>
          <router-link v-if="!cram || exact" class="btn" :to="{path:'/tools',query:{file:file.id,kind:'coverage'}}">{{ l('查看覆盖度','Measure depth') }}</router-link>
          <router-link class="btn" :to="{path:'/tools',query:{file:file.id,kind:'quickcheck'}}">{{ l('检查文件完整性','Check file integrity') }}</router-link>
        </div>
        <small class="muted">{{ l('BAM 保存比对结果。提取 FASTQ 不能还原已丢失的读段、质量值或仪器信息。','BAM stores alignments. FASTQ extraction cannot recover lost reads, qualities or instrument metadata.') }}</small>
      </template>
      <div v-else>
        <router-link v-if="file.format.startsWith('vcf')" class="btn" :to="{path:'/vcf',query:{file:file.id}}">{{ l('查看变异、归一化或转换参考版本','Inspect, normalize or lift over VCF') }}</router-link>
        <router-link v-else-if="file.format.startsWith('fast')" class="btn" :to="{path:'/tools',query:{file:file.id}}">{{ l('查看数据质量 · 选择 SeqKit','Review data quality · Select SeqKit') }}</router-link>
        <router-link v-else class="btn" :to="{path:'/files',query:{open:file.id}}">{{ l('查看文件详情','View file details') }}</router-link>
      </div>
      <details v-if="align" class="small muted">
        <summary>{{ l('跨参考重新比对 · 实验预览','Realign to another reference · Experimental') }}</summary>
        <router-link v-if="file" class="btn sm" :to="{path:'/convert',query:{file:file.id,kind:'realign'}}">{{ l('选择目标参考','Choose target reference') }}</router-link>
        {{ l('跨版本须用可恢复的读段重新比对，需额外磁盘和计算时间。修改文件头无法完成迁移。','Realignment needs recoverable reads, extra disk and CPU. Editing a header cannot migrate data.') }}
      </details>
    </template>
  </section>
</template>
<style scoped>
.guide { padding: 20px; overflow-wrap: anywhere; min-width: 0 }
.guide select { max-width: min(100%, 26rem); width: auto }
.meta {gap:10px 16px;line-height:1.6}
.guide summary { cursor: pointer }
</style>
