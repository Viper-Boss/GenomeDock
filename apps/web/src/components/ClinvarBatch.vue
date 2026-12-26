<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { computed, onMounted, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRouter } from 'vue-router'
import { api, requestId } from '../api/client'
import { useApp } from '../stores/app'
import type { Job } from '../api/types'
import PathPicker from './PathPicker.vue'

const props = defineProps<{ fileId:string }>()
const { locale } = useI18n()
const l = (cn:string, en:string) => locale.value === 'en' ? en : cn
const router = useRouter()
const app = useApp()
const releases = ref<{ sha256:string; date:string; assembly:string; records:number }[]>([])
const assembly = ref('')
const sha = ref('')
const dir = ref('')
const busy = ref(false)
const picker = ref(false)
const relevant = computed(() => releases.value.filter(d => d.assembly === assembly.value))
const ready = computed(() => !!props.fileId && relevant.value.some(d => d.sha256 === sha.value))
watch(() => props.fileId, () => { assembly.value = ''; sha.value = ''; dir.value = '' })
watch(assembly, () => { sha.value = relevant.value[0]?.sha256 ?? '' })
onMounted(async () => {
  try { releases.value = await api.get('/api/v1/clinvar') }
  catch (err) { app.fail(err) }
})
async function submit() {
  if (busy.value || !ready.value) return
  busy.value = true
  try {
    const job = await api.post<Job>('/api/v1/jobs', {
      kind:'clinvar_annotate', file_id:props.fileId, clinvar_assembly:assembly.value,
      clinvar_sha256:sha.value, output_dir:dir.value.trim() || null, client_request_id:requestId(),
    })
    await router.push('/jobs?id=' + job.id)
  } catch (err) { app.fail(err) } finally { busy.value = false }
}
</script>
<template>
  <section class="card stack batch">
    <div class="row wrap">
      <h2>{{ l('ClinVar 本地批量注释','Local ClinVar annotation') }}</h2>
      <span class="tag gray">{{ l('研究预览','Research preview') }}</span>
      <span class="spacer" />
      <button class="btn sm" @click="router.push('/tools?tab=research')">{{ l('管理数据库','Manage releases') }}</button>
    </div>
    <div class="muted small">{{ l('逐个核对全文件的 ALT 和公开记录，不应用下方筛选。仅注释位点，不判断样本是否携带变异。未命中不代表正常。','Checks every ALT in the full file regardless of filters below. Site evidence only. No genotype inference. Missing evidence is inconclusive.') }}</div>
    <div v-if="!releases.length" class="notice small">{{ l('请先在研究预览中下载或导入 ClinVar。','Download or import ClinVar in Research preview first.') }}</div>
    <template v-else>
      <div class="grid">
        <label>{{ l('确认原文件的坐标版本','Confirm input assembly') }}
          <select v-model="assembly" class="select" :disabled="!fileId || busy">
            <option value="">{{ l('请核对测序方提供的信息','Check the provider’s documentation') }}</option>
            <option>GRCh37</option><option>GRCh38</option>
          </select>
        </label>
        <label>{{ l('本地数据库版本','Local release') }}
          <select v-model="sha" class="select" :disabled="!assembly || busy">
            <option v-if="!relevant.length" value="">{{ l('无对应版本','No matching release') }}</option>
            <option v-for="d in relevant" :key="d.sha256" :value="d.sha256">{{ d.date }} · {{ d.records.toLocaleString() }} · {{ d.sha256.slice(0,8) }}</option>
          </select>
        </label>
      </div>
      <div class="row wrap">
        <button class="btn sm" @click="picker=true">{{ l('选择输出目录','Choose output folder') }}</button>
        <span class="muted small">{{ dir || l('使用默认输出目录','Default output folder') }}</span>
      </div>
      <div class="notice small">{{ l('生成未压缩的 .vcf 副本，保留个人样本和基因型，请预留空间并保护输出目录。此功能可离线运行，无需 BCFtools。','Writes an uncompressed .vcf copy including private samples and genotypes. Allow extra space and protect the folder. Works offline without BCFtools.') }}</div>
      <div><button class="btn primary" :disabled="!ready || busy" @click="submit">{{ l('生成注释副本','Create annotated copy') }}</button></div>
    </template>
    <PathPicker v-if="picker" mode="dir" @pick="p => dir = p[0] ?? ''" @close="picker=false" />
  </section>
</template>
<style scoped>
.batch { overflow-wrap:anywhere }
h2 { margin:0; font-size:18px }
.grid { display:grid; grid-template-columns:repeat(auto-fit,minmax(min(100%,235px),1fr));gap:12px }
label { display:grid; gap:6px; min-width:0; font-size:14px }
.select { min-width:0; width:100% }
</style>
