<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { computed, onBeforeUnmount, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRouter } from 'vue-router'
import {
  Archive,
  CircleCheck,
  FolderOpen,
  HardDrive,
  ArrowRight,
  FileSearch,
  Fingerprint,
} from 'lucide-vue-next'
import type { Job } from '../api/types'
import { bytes } from '../utils/format'
import { isTauri, revealPath } from '../utils/desktop'
import { api } from '../api/client'
import CheckExtracted from './CheckExtracted.vue'
import VerifyPack from './VerifyPack.vue'
import PackChecksums from './PackChecksums.vue'
import ExtractedReceipt from './ExtractedReceipt.vue'
import ReferenceReceipt from './ReferenceReceipt.vue'
import CopyText from './CopyText.vue'

const props = defineProps<{ job: Job }>()
const { locale } = useI18n()
const en = computed(() => locale.value === 'en')
const router = useRouter()
const instrument = computed(() => props.job.kind === 'instrument_zip')
const cram = computed(() => props.job.kind === 'reads_cram')
const data = computed(() => props.job.result)
const shown = ref(false)
const path = ref('')
const pathBusy = ref(false)
let controller = new AbortController()
const details = ref<HTMLDetailsElement>()
onBeforeUnmount(() => controller.abort())
const revealFailed = ref(false)
watch(
  [
    () => props.job.id,
    () => props.job.kind,
    () => props.job.state,
    () => props.job.result?.sha256,
    () => props.job.result?.index_sha256,
  ],
  () => {
    controller.abort()
    controller = new AbortController()
    path.value = ''
    pathBusy.value = false
    revealFailed.value = false
    shown.value = false
    if (details.value) details.value.open = false
  },
  { flush: 'sync' },
)
const total = computed(() => data.value.bytes + (data.value.index_bytes ?? 0))
const change = computed(() => {
  if (!data.value.input_bytes) return ''
  const saved = 100 * (1 - total.value / data.value.input_bytes)
  if (Math.abs(saved) < 0.1) return en.value ? 'Similar size' : '大小相近'
  const pct = Math.abs(saved).toFixed(1) + '%'
  if (saved > 0) return en.value ? pct + ' smaller' : '减少 ' + pct
  return en.value ? pct + ' larger' : '增加 ' + pct
})
const hashes = computed(() =>
  [
    { id: 'output', title: cram.value ? 'CRAM' : 'ZIP', hash: data.value.sha256 },
    { id: 'index', title: 'CRAI', hash: data.value.index_sha256 },
    {
      id: 'reference',
      title: en.value ? 'FASTA reference' : '参考 FASTA',
      hash: data.value.reference?.sha256,
    },
    ...(data.value.files ?? []).map((f: { sha256: string }, i: number) => ({
      id: 'R' + (i + 1),
      title: 'R' + (i + 1) + ' · FASTQ',
      hash: f.sha256,
    })),
  ].filter((item) => item.hash),
)
const fmt = (n: number) => n.toLocaleString(en.value ? 'en-US' : 'zh-CN')
async function showPath(reveal = false) {
  if (pathBusy.value) return
  revealFailed.value = false
  if (path.value && !reveal) {
    path.value = ''
    return
  }
  pathBusy.value = true
  const { signal } = controller
  try {
    const result = await api.post<{ path: string }>(
      '/api/v1/jobs/' + encodeURIComponent(props.job.id) + '/archive-path',
      {},
      signal,
    )
    if (signal.aborted) return
    if (!result?.path) throw new Error()
    if (reveal) await revealPath(result.path)
    else path.value = result.path
  } catch {
    if (!signal.aborted) revealFailed.value = true
  } finally {
    if (!signal.aborted) pathBusy.value = false
  }
}
</script>
<template>
  <section id="read-pack-result" aria-labelledby="read-pack-title">
    <header>
      <span class="icon"><Archive :size="21" /></span>
      <div>
        <h3 id="read-pack-title">
          {{
            cram
              ? en
                ? 'CRAM + CRAI verified at creation'
                : '生成时已校验 CRAM 与索引'
              : en
                ? 'ZIP read-back verified at creation'
                : '生成时已读回核对 ZIP'
          }}
        </h3>
        <span v-if="instrument" class="muted small"
          >{{ en ? 'Files packed' : '已归档' }} {{ fmt(data.file_count) }} {{ en ? '' : '个文件' }} ·
          {{ en ? 'Skipped entries' : '跳过' }} {{ fmt(data.skipped) }} {{ en ? '' : '项' }}</span
        >
        <span v-else class="muted small"
          >{{ data.paired ? (en ? 'Paired-end' : '双端') : en ? 'Single-end' : '单端' }} ·
          {{ fmt(data.reads) }} {{ en ? 'reads' : '条读段' }} · {{ fmt(data.bases) }} bp</span
        >
      </div>
      <CircleCheck class="check" :size="20" aria-hidden="true" />
    </header>
    <div class="sizes num">
      <div>
        <span v-if="instrument">{{ en ? 'Selected files' : '收录文件' }}</span>
        <span v-else>FASTQ{{ data.paired ? ' × 2' : '' }}</span
        ><strong>{{ bytes(data.input_bytes) }}</strong>
      </div>
      <ArrowRight :size="16" aria-hidden="true" />
      <div>
        <span>{{ cram ? 'CRAM + CRAI' : 'ZIP' }}</span
        ><strong>{{ bytes(total) }}</strong>
      </div>
      <b v-if="change">{{ change }}</b>
    </div>
    <div v-if="data.reference" class="reference small">
      <HardDrive :size="15" aria-hidden="true" />
      <div>
        <b>{{ data.reference.assembly ?? (en ? 'Assembly unconfirmed' : '参考版本未确认') }}</b> ·
        {{ fmt(data.reference.sequence_count) }} {{ en ? 'sequences' : '条序列' }} ·
        {{ fmt(data.reference.bases) }} bp
        <div class="muted">
          {{
            cram
              ? en
                ? 'Keep the exact FASTA for decoding.'
                : '请保留这份参考 FASTA，解码时仍需使用。'
              : en
                ? 'Reference fingerprint only. No FASTA inside the ZIP.'
                : '仅在清单中记录参考指纹，压缩包不含 FASTA。'
          }}
        </div>
        <ReferenceReceipt :job="job" />
      </div>
    </div>
    <div v-if="cram" class="small note">
      <b>{{ en ? 'Mapped reads' : '已比对读段' }} · {{ fmt(data.mapped_reads) }} / {{ fmt(data.reads) }}</b>
      <p>
        {{
          en
            ? 'This alignment reorders reads and omits FASTQ header comments. Keep the original files.'
            : '比对会改变读段顺序，并省略 FASTQ 标题备注。请保留原始文件。'
        }}
      </p>
      <span class="muted">Minimap2 {{ data.minimap2 }} · samtools {{ data.samtools }}</span>
      <p v-if="!data.output_file_id || data.reference_bound === false" class="warning" role="status">
        {{
          !data.output_file_id
            ? en
              ? 'Output saved. Register the CRAM manually in Genome files.'
              : '文件已保存，自动登记失败。请在基因组文件中手动导入 CRAM。'
            : en
              ? 'Select this reference again in Genome files before decoding.'
              : '文件已保存，请在基因组文件中重新关联所选参考后再解码。'
        }}
      </p>
    </div>
    <div v-else-if="instrument" class="small note">
      <b class="row wrap"
        ><span v-for="(count, format) in data.formats" :key="format"
          >{{ String(format).toUpperCase() }} × {{ count }}</span
        ></b
      >
      <p>
        {{
          en
            ? 'Files are under data/ with their relative names. manifest.json lists each entry’s SHA-256 by index. This ZIP is unencrypted and only covers the selected formats. Keep your source directory.'
            : '文件保存在 data/ 下，保留相对路径。manifest.json 按条目序号记录 SHA-256。ZIP 未加密且只含支持的格式，请保留原始目录。'
        }}
      </p>
    </div>
    <p v-else class="small note">
      {{
        en
          ? 'Original bytes verified. The ZIP is unencrypted. Already compressed inputs can make the archive slightly larger.'
          : '已逐份读回文件并核对 SHA-256。ZIP 未加密，已压缩的输入打包后可能稍大。'
      }}
    </p>
    <div class="row wrap">
      <button
        v-if="cram && data.output_file_id"
        class="btn primary sm"
        @click="router.push({ path: '/files', query: { open: data.output_file_id } })"
      >
        <FileSearch :size="15" />{{ en ? 'View CRAM' : '查看 CRAM' }}
      </button>
      <button v-if="isTauri()" class="btn sm" :disabled="pathBusy" @click="showPath(true)">
        <FolderOpen :size="15" />{{ en ? 'Show in folder' : '打开所在目录' }}
      </button>
      <button
        id="pack-show-path"
        class="btn sm"
        :disabled="pathBusy"
        :aria-expanded="!!path"
        @click="showPath()"
      >
        {{ path ? (en ? 'Hide path' : '隐藏路径') : en ? 'Show output path' : '查看输出路径' }}
      </button>
    </div>
    <p v-if="revealFailed" class="small warning" role="status">
      {{
        en
          ? 'Could not access the output folder. Check permissions and the mount.'
          : '无法访问输出目录，请检查挂载和访问权限。'
      }}
    </p>
    <CopyText v-if="path" :text="path" mono />
    <details ref="details" @toggle="shown = ($event.currentTarget as HTMLDetailsElement).open">
      <summary>
        <Fingerprint :size="14" aria-hidden="true" /> {{ en ? 'SHA-256 checksums' : '查看 SHA-256 校验值' }}
      </summary>
      <div v-if="shown">
        <p class="muted small">
          {{
            en
              ? 'Checksums can link to your files. Do not share them publicly.'
              : '完整指纹可用于关联你的文件，请勿公开分享。'
          }}
        </p>
        <div v-for="item in hashes" :key="item.id" :data-hash="item.id" class="digest">
          <b class="small">{{ item.title }}</b
          ><CopyText :text="item.hash" mono />
        </div>
        <PackChecksums :job="job" />
        <ExtractedReceipt v-if="!cram" :key="job.id" :job="job" />
      </div>
    </details>
    <VerifyPack :job="job" />
    <CheckExtracted :job="job" />
  </section>
</template>
<style scoped>
#read-pack-result {
  min-width: 0;
  display: grid;
  grid-template-columns: minmax(0, 1fr);
  gap: 13px;
  padding: 15px;
  background: linear-gradient(145deg, var(--primary-soft), var(--card) 60%);
  border: 1px solid var(--border);
  border-radius: 15px;
  overflow-wrap: anywhere;
}
header,
.reference,
.sizes {
  display: flex;
  align-items: center;
  gap: 10px;
}
.icon,
.check,
.reference > svg,
.sizes > svg {
  color: var(--primary);
  flex-shrink: 0;
}
.icon {
  background: var(--card);
  border: 1px solid var(--border);
  border-radius: 11px;
  padding: 10px;
  display: grid;
}
.check {
  margin-left: auto;
  color: var(--success, var(--primary));
}
h3,
p {
  margin: 0;
}
h3 {
  font-size: 15px;
  margin-bottom: 4px;
}
.sizes {
  flex-wrap: wrap;
  gap: 10px 14px;
  padding: 11px 13px;
  background: var(--card);
  border: 1px solid var(--border);
  border-radius: 11px;
}
.sizes div {
  display: grid;
  gap: 4px;
}
.sizes span {
  font-size: 11px;
  color: var(--text-2);
  font-weight: 600;
}
.sizes strong {
  font-size: 16px;
}
.sizes b {
  margin-left: auto;
  color: var(--primary);
  font-size: 12px;
}
.reference {
  align-items: flex-start;
  line-height: 1.6;
}
.reference > svg {
  margin-top: 3px;
}
.note {
  display: grid;
  gap: 5px;
  line-height: 1.6;
  color: var(--text-2);
}
.warning {
  background: var(--warning-soft);
  padding: 8px 10px;
  border-radius: 8px;
}
details {
  border-top: 1px solid var(--border);
  padding-top: 11px;
}
summary {
  cursor: pointer;
  color: var(--primary);
  font-size: 13px;
  font-weight: 600;
}
summary svg {
  vertical-align: -2px;
}
.digest,
details p {
  margin-top: 10px;
}
.digest {
  display: grid;
  gap: 4px;
  grid-template-columns: minmax(0, 1fr);
}
@media (max-width: 600px) {
  #read-pack-result {
    padding: 11px;
  }
  .sizes {
    gap: 8px;
    padding: 9px;
  }
  .sizes strong {
    font-size: 14px;
  }
}
</style>
