<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { computed, onMounted, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRouter } from 'vue-router'
import { ArrowRightLeft, FolderOpen, ListFilter } from 'lucide-vue-next'
import type { FileRecord, Job, ReferenceRecord, ToolCatalogView } from '../api/types'
import { api, requestId } from '../api/client'
import { useApp } from '../stores/app'
import { bytes } from '../utils/format'
import PathPicker from './PathPicker.vue'

const props = defineProps<{ file: FileRecord | null }>()
const app = useApp()
const router = useRouter()
const { locale } = useI18n()
const l = (zh:string, en:string) => locale.value === 'en' ? en : zh
const lift = ref(false)
const source = ref('')
const target = ref('')
const chain = ref('')
interface Mapping { id:string; from:string; to:string; bytes:number; sha256:string; ready:boolean }
const mappings = ref<Mapping[]>([])
const chainId = ref('')
const downloading = ref('')
async function useMapping(m:Mapping) {
  if (busy.value || downloading.value || !dest.value) return
  const requestedFor = dest.value.id
  if (!m.ready) {
    if (app.usage?.offline !== false) return
    downloading.value = m.id
    try {
      const result = await api.post<Mapping>('/api/v1/references/chains/' + m.id, {})
      if (!result.ready || result.id !== m.id) return
      m.ready = true
    } catch(e) { app.fail(e); return } finally { downloading.value = '' }
  }
  if (dest.value?.id === requestedFor && lift.value) {
    chain.value = ''
    chainId.value = m.id
  }
}
const dir = ref('')
const picker = ref<'files'|'dir'|null>(null)
const split = ref(false)
const atom = ref(false)
const busy = ref(false)
const refs = ref<ReferenceRecord[]>([])
const picard = ref(false)
const loaded = ref(false)
const selected = computed(() => refs.value.find(r => r.id === source.value))
const dest = computed(() => refs.value.find(r => r.id === target.value && r.id !== source.value))
const tools = computed(() => app.about?.engines.bcftools?.ok && app.about?.engines.samtools?.ok)
const estimate = computed(() => {
  if (!props.file || !selected.value || (lift.value && !dest.value)) return null
  return props.file.byte_size * (props.file.format === 'vcf_gz' ? 32 : 6) +
    selected.value.total_bytes + (lift.value ? dest.value!.total_bytes + 128 * 1024 ** 2 : 0) + 16 * 1024 ** 2
})
const ready = computed(() => props.file?.exists && selected.value && tools.value && !busy.value &&
  (!lift.value || (dest.value && picard.value && !downloading.value && (chainId.value || /\.chain(\.gz)?$/i.test(chain.value)))))
watch(() => props.file?.id, () => {
  source.value = target.value = chain.value = dir.value = ''
  split.value = atom.value = false
})
watch(source, () => { target.value = chain.value = '' })
watch(target, () => { chainId.value = chain.value = '' })
onMounted(async () => {
  try {
    mappings.value = await api.get<Mapping[]>('/api/v1/references/chains').catch(() => [])
    const [list, catalog] = await Promise.all([
      api.get<ReferenceRecord[]>('/api/v1/references'), api.get<ToolCatalogView>('/api/v1/tools/catalog'),
    ])
    refs.value = list.filter(r => r.validation_status === 'verified')
    const java = catalog.backends.jvm
    picard.value = !!java?.ok && parseInt(java.version ?? '', 10) >= 17 &&
      catalog.runtimes.some(r => r.package.id === 'picard' && r.engine?.ok)
  } catch (e) { app.fail(e) } finally { loaded.value = true }
})
function pick(paths:string[]) {
  if (picker.value === 'dir') dir.value = paths[0] ?? ''
  else { chainId.value = ''; chain.value = paths[0] ?? '' }
  picker.value = null
}
async function submit() {
  if (!ready.value || !props.file) return
  busy.value = true
  try {
    const j = await api.post<Job>('/api/v1/jobs', {
      file_id: props.file.id, reference_id: source.value, output_dir: dir.value || null,
      client_request_id: requestId(),
      ...(lift.value ? { kind:'vcf_liftover', target_reference_id: target.value, ...(chainId.value ? { chain_id:chainId.value } : { chain_path:chain.value }) }
        : { kind:'vcf_normalize', split_alt: split.value, atomize: atom.value }),
    })
    await router.push('/jobs?id=' + j.id)
  } catch (e) { app.fail(e) } finally { busy.value = false }
}
</script>

<template>
  <section class="card stack transform">
    <div class="row wrap">
      <h2>{{ l('整理变异与转换参考版本','Prepare variants and change assembly') }}</h2>
      <span class="tag gray">{{ l('实验预览','Experimental') }}</span>
      <span class="spacer" />
      <button class="btn sm" @click="router.push('/references')">{{ l('管理参考基因组','Manage references') }}</button>
    </div>
    <div class="modes">
      <button class="btn" :aria-pressed="!lift" @click="lift=false"><ListFilter :size="16"/>{{ l('变异归一化','Normalize variants') }}</button>
      <button class="btn" :aria-pressed="lift" @click="lift=true"><ArrowRightLeft :size="16"/>{{ l('转换参考版本','Lift over VCF') }}</button>
    </div>
    <div class="small muted">
      {{ lift ? l('将整份 VCF 的坐标映射到另一份参考。BAM 和 CRAM 请到格式转换中重新比对。','Map the entire VCF to a different reference. Use Convert for BAM and CRAM realignment.')
        : l('对整份 VCF 的插入、缺失做左对齐并去掉多余的相同碱基。默认保留多等位记录。','Left-align and trim variants across the entire VCF. Multiallelic sites stay together by default.') }}
      {{ l('请使用注释前的原始 VCF。暂不支持符号变异、断点和 gVCF。','Start from an unannotated VCF. Symbolic alleles, breakends and gVCFs are unsupported.') }}
    </div>
    <div v-if="loaded && !tools" class="notice">{{ l('需要本地 BCFtools 和 samtools。','Requires local BCFtools and samtools.') }}</div>
    <div v-if="loaded && lift && !picard" class="notice row wrap small">
      {{ l('需要已安装的 Picard 3.5.0 与 Java 17 或更高版本。','Requires Picard 3.5.0 and Java 17+.') }}
      <button class="btn sm" @click="router.push('/tools?tab=plugins')">{{ l('前往工具箱','Open toolbox') }}</button>
    </div>
    <div class="columns">
      <label>{{ l('原文件使用的参考 FASTA','Source reference FASTA') }}
        <select v-model="source" class="select" :disabled="!file || busy">
          <option value="">{{ l('核对测序方提供的版本后选择','Confirm the source build before choosing') }}</option>
          <option v-for="r in refs" :key="r.id" :value="r.id">{{ r.name }} · {{ r.seq_count }} · {{ r.id.slice(0,8) }}</option>
        </select>
      </label>
      <label v-if="lift">{{ l('目标参考 FASTA','Target reference FASTA') }}
        <select v-model="target" class="select" :disabled="!source || busy">
          <option value="">{{ l('选择目标版本','Choose destination') }}</option>
          <option v-for="r in refs.filter(x => x.id !== source)" :key="r.id" :value="r.id">{{ r.name }} · {{ r.seq_count }} · {{ r.id.slice(0,8) }}</option>
        </select>
      </label>
    </div>
    <div v-if="loaded && refs.length < (lift ? 2 : 1)" class="small muted">
      {{ l('请先在参考基因组中导入并完成 FASTA 校验。','Import and verify the required FASTA files in References first.') }}
    </div>
    <template v-if="lift">
      <div v-if="mappings.length" class="mapping-list stack small">
        <b>{{ l('Ensembl 主染色体映射','Ensembl primary chromosome chains') }}</b>
        <div v-for="m in mappings" :key="m.id" class="row wrap">
          <span>{{ m.from }} → {{ m.to }}</span>
          <span class="muted">{{ bytes(m.bytes) }}</span>
          <span class="spacer" />
          <button class="btn sm" :aria-pressed="chainId === m.id" :disabled="!dest || busy || !!downloading || (!m.ready && app.usage?.offline !== false)" @click="useMapping(m)">
            {{ downloading===m.id ? l('下载并校验中…','Verifying…') : chainId===m.id ? l('已选择','Selected') : m.ready ? l('使用已校验副本','Use verified copy') : l('下载并使用','Download and use') }}
          </button>
        </div>
        <span class="muted">{{ l('选择两份参考后，按源 → 目标选择方向。仅下载公开文件，SHA-256 校验后可离线使用。仅限 M5 匹配的 1–22、X、Y、MT，排除补丁及替代序列。','Select both references and the source → target direction. Only the public chain is downloaded. SHA-256 checked for offline reuse. M5-matched 1–22, X, Y and MT only. Patches and alternate loci excluded.') }}</span>
        <span v-if="app.usage?.offline" role="status">{{ l('完全离线模式下可使用已校验副本或本地文件。','Offline mode allows verified copies or local files.') }}</span>
      </div>
      <div class="row wrap small">
        <button class="btn sm chain" :disabled="!dest || busy || !!downloading" @click="picker='files'"><FolderOpen :size="15"/>{{ l('选择映射文件','Choose chain') }}</button>
        <span v-if="chainId">{{ l('使用内置映射','Built-in mapping') }} · {{ chainId.replace('_to_', ' → ') }}</span>
        <span v-else>{{ chain.split(/[\\/]/).pop() || l('源 → 目标方向的 .chain 或 .chain.gz','Source → target .chain or .chain.gz') }}</span>
      </div>
      <div class="small muted">{{ l('自备映射文件请确认来源和授权，染色体名须与两份参考逐字对应。迁移后请重新注释并复核自定义字段。','Use a trusted, licensed chain with exact contig names. Re-annotate after mapping and review custom fields.') }}</div>
    </template>
    <template v-else>
      <div class="row wrap small">
        <label class="row"><input v-model="split" type="checkbox"/>{{ l('拆分多等位位点','Split multiallelic sites') }}</label>
        <label class="row"><input v-model="atom" type="checkbox"/>{{ l('拆解复合替换（MNV）','Atomize complex substitutions (MNVs)') }}</label>
      </div>
      <div v-if="split || atom" class="notice small">{{ l('拆分可能增加记录数、改变基因型和注释表示。重叠的其他等位基因可记为缺失，不能据此重建原始单倍型。','Splitting can change counts, genotypes and annotations. Other overlapping alleles may become missing. Keep the original haplotypes.') }}</div>
    </template>
    <div class="row wrap small">
      <button class="btn sm" @click="picker='dir'">{{ l('选择输出目录','Choose output folder') }}</button>
      <span class="muted">{{ dir || l('使用默认输出目录','Default output folder') }}</span>
    </div>
    <div class="notice small space">
      {{ l('新建 .vcf.gz 和 CSI 索引，原文件不变。','Creates a .vcf.gz and CSI index. Originals stay unchanged.') }}
      {{ lift ? l('拒绝记录另存为源坐标 .rejected.vcf，请查看 FILTER 原因。','Rejected records retain source coordinates in .rejected.vcf. Check FILTER for reasons.') : '' }}
      {{ l('输出含个人数据。请为临时副本及排序预留额外空间。','Outputs contain private data. Allow extra space for temporary copies and sorting.') }}
      <b v-if="estimate">{{ l('预估空间','Estimated space') }} ≈ {{ bytes(estimate) }}</b>
    </div>
    <div><button class="btn primary" :disabled="!ready" @click="submit">{{ lift ? l('生成新版本 VCF','Create lifted VCF') : l('生成归一化副本','Create normalized copy') }}</button></div>
    <PathPicker v-if="picker" :mode="picker" :multiple="false" :filter-ext="picker === 'files' ? ['chain','gz'] : undefined" @pick="pick" @close="picker=null"/>
  </section>
</template>
<style scoped>
.mapping-list { background:var(--bg);border:1px solid var(--border);border-radius:12px;padding:14px;gap:10px }
@media(max-width:520px) {
  .mapping-list .row {display:grid;grid-template-columns:1fr auto;gap:6px}
  .mapping-list .spacer {display:none}
  .mapping-list .btn {grid-column:1/-1}
}
.mapping-list [aria-pressed=true] { background:var(--primary); color:white }
.transform { overflow-wrap:anywhere; min-width:0 }
.space { display:block }
.space b { display:block; margin-top:4px }
h2 { font-size:18px;margin:0 }
.modes { display:flex;gap:4px;padding:4px;border-radius:12px;background:var(--bg);width:fit-content;max-width:100%;flex-wrap:wrap }
.modes .btn { border-color:transparent; background:transparent; color:var(--text-2) }
.modes [aria-pressed=true] { background:var(--primary);color:white }
.columns { display:grid;grid-template-columns:repeat(auto-fit,minmax(min(100%,220px),1fr));gap:12px }
.columns label { display:grid;gap:6px;min-width:0;font-size:14px }
.select { width:100%;min-width:0 }
</style>
