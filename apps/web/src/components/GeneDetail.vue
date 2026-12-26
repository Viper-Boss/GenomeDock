<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { api, errorText } from '../api/client'
import type { FileRecord } from '../api/types'
interface Gene {
  id: string
  reference_id: string
  chr: string
  gid: string
}
interface Detail {
  symbol: string
  gid: string
  chr: string
  strand: string
  release: string
  assembly: string
  count: number
  lo: number
  hi: number
  sha256: string
  isoforms: { tid: string; lo: number; hi: number; exons: number }[]
}
interface Stats {
  records: number
  skipped: number
  unknown: number
  hom_ref: number
  sites: number
  snv: number
  indel: number
  other: number
  more: boolean
  rows: { pos: number; reference: string; alternate: string; gt: string; index: number; kind: string }[]
}
const props = defineProps<{ gene: Gene; file: string; vcfs: FileRecord[] }>()
const vcf = defineModel<string>({ required: true })
const emit = defineEmits<{ close: []; locate: [lo: number, hi: number, strand: string] }>()
const { locale } = useI18n()
const l = (a: string, b: string) => (locale.value === 'en' ? b : a)
const detail = ref<Detail>(),
  stats = ref<Stats>(),
  busy = ref(false),
  error = ref(''),
  problem = ref('')
let run = 0
watch(
  () => props.gene,
  async (g, _, cleanup) => {
    let live = true
    cleanup(() => {
      live = false
    })
    detail.value = undefined
    error.value = ''
    try {
      const data = await api.post<Detail>('/api/v1/genes/detail', g)
      if (live) detail.value = data
    } catch (e) {
      if (live) error.value = errorText(e, locale.value)
    }
  },
  { immediate: true },
)
watch(
  [vcf, () => props.gene, () => props.file],
  () => {
    run++
    busy.value = false
    stats.value = undefined
    problem.value = ''
  },
  { flush: 'sync' },
)
async function summarize() {
  if (!vcf.value || busy.value) return
  const ticket = ++run
  busy.value = true
  problem.value = ''
  stats.value = undefined
  try {
    const result = await api.post<Stats>('/api/v1/genes/variants', {
      gene: props.gene,
      file_id: props.file,
      vcf_id: vcf.value,
    })
    if (run === ticket) stats.value = result
  } catch (e) {
    if (run === ticket) problem.value = errorText(e, locale.value)
  } finally {
    if (run === ticket) busy.value = false
  }
}
</script>
<template>
  <section class="gene-detail stack">
    <div class="row wrap">
      <b>{{ l('基因详情', 'Gene details') }}</b
      ><span class="spacer" /><button class="btn sm" @click="emit('close')">
        {{ l('关闭详情', 'Close details') }}
      </button>
    </div>
    <div class="notice" v-if="error" role="alert">{{ error }}</div>
    <template v-if="detail">
      <div class="row wrap">
        <strong>{{ detail.symbol }}</strong
        ><span class="tag">{{ detail.gid }}</span
        ><span
          >{{ detail.chr }}:{{ detail.lo.toLocaleString() }}–{{ detail.hi.toLocaleString() }} ({{
            detail.strand
          }})</span
        ><span>{{ (detail.hi - detail.lo + 1).toLocaleString() }} bp</span>
      </div>
      <small class="muted"
        >{{ detail.release }} · {{ detail.assembly }} · SHA-256 {{ detail.sha256.slice(0, 16) }}…</small
      >
      <details>
        <summary>{{ l('查看转录本', 'View transcripts') }} · {{ detail.count }}</summary>
        <div class="scroll">
          <button
            class="row wrap iso"
            v-for="t in detail.isoforms"
            :key="t.tid"
            @click="emit('locate', t.lo, t.hi, detail.strand)"
          >
            <b>{{ t.tid }}</b
            ><span>{{ t.lo }}–{{ t.hi }}</span
            ><span>{{ t.exons }} {{ l('个外显子', 'exons') }}</span
            ><span class="spacer" />{{
              t.hi - t.lo >= 20000 ? l('定位 5′ 端', 'Go to 5′ end') : l('定位', 'View')
            }}
            →
          </button>
        </div>
        <small v-if="detail.count > 100">{{ l('仅列出前 100 条。', 'First 100 shown.') }}</small>
      </details>
      <div class="row wrap">
        <b>{{ l('个人变异汇总', 'Personal variant summary') }}</b>
        <select v-model="vcf" class="select" :aria-label="l('个人 VCF', 'Personal VCF')">
          <option value="">{{ l('选择单样本 VCF', 'Select single-sample VCF') }}</option>
          <option v-for="v in vcfs" :key="v.id" :value="v.id">{{ v.display_name }}</option>
        </select>
        <button class="btn primary" :disabled="busy || !vcf" @click="summarize">
          {{ busy ? l('读取中…', 'Reading…') : l('汇总整个基因', 'Summarize gene') }}
        </button>
      </div>
      <small class="muted">{{
        l(
          '按变异起点统计整个基因跨度（含内含子）。仅计 PASS 且 GT 完整的单倍体或二倍体记录。需有索引、长度和 M5。',
          'Uses start positions across the gene including introns. Requires indexed VCF with length and M5. PASS calls with complete haploid or diploid GT only.',
        )
      }}</small>
      <div class="notice" role="alert" v-if="problem">{{ problem }}</div>
      <template v-if="stats">
        <div class="numbers">
          <div
            v-for="[key, n] in [
              [l('非参考记录', 'Non-reference records'), stats.sites],
              ['SNV', stats.snv],
              ['InDel', stats.indel],
              [l('多碱基替换', 'MNV'), stats.other],
            ]"
            :key="key"
          >
            <small>{{ key }}</small
            ><b>{{ n }}</b>
          </div>
        </div>
        <small
          >{{ l('记录总数', 'Records') }} {{ stats.records }} · {{ l('参考型', 'Reference') }}
          {{ stats.hom_ref }} · {{ l('GT 未知或不支持', 'Unknown or unsupported GT') }} {{ stats.unknown }} ·
          {{ l('过滤或不支持', 'Filtered or unsupported') }} {{ stats.skipped }}</small
        >
        <small v-if="stats.rows.length">{{
          l(
            '同一记录内每种非参考等位基因计一次。点击定位，可在下方查询本地证据。',
            'Each distinct ALT index counts once per record. Select a row to locate it and inspect available evidence below.',
          )
        }}</small>
        <div class="scroll">
          <button
            v-for="(r, i) in stats.rows"
            :key="i"
            class="iso row wrap allele"
            @click="emit('locate', r.pos, r.pos + r.reference.length - 1, '+')"
          >
            <b>{{ r.pos }}</b
            ><span>{{ r.reference }} → {{ r.alternate }}</span
            ><span class="tag">{{ r.kind }}</span
            ><span>GT {{ r.gt }} · ALT {{ r.index }}</span
            ><span class="spacer" />→
          </button>
        </div>
        <small v-if="stats.more">{{
          l(
            '仅显示前 200 个等位基因，统计包含全部符合条件的记录。',
            'First 200 alleles shown. All eligible records counted.',
          )
        }}</small>
        <small class="muted">{{
          l(
            '未做归一化和跨记录去重。零条记录不能说明未携带变异，结果仅供研究。',
            'No normalization or deduplication across records. Zero records cannot rule out variants. Research only.',
          )
        }}</small>
      </template>
    </template>
  </section>
</template>
<style scoped>
.gene-detail {
  border: 1px solid var(--border);
  padding: 16px;
  border-radius: 14px;
  gap: 10px;
  overflow-wrap: anywhere;
}
strong {
  font-size: 23px;
  color: var(--primary);
}
summary {
  cursor: pointer;
  font-size: 14px;
}
.scroll {
  max-height: 188px;
  overflow: auto;
}
.iso {
  width: 100%;
  font-size: 13px;
  color: inherit;
  cursor: pointer;
  border: 0;
  background: none;
  padding: 9px;
  text-align: left;
  overflow-wrap: anywhere;
}
.iso:hover {
  background: var(--bg);
}
.numbers {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(126px, 1fr));
  gap: 8px;
}
.numbers div {
  padding: 10px;
  background: var(--bg);
  border-radius: 10px;
}
.numbers b {
  display: block;
  font-size: 20px;
}
select {
  width: auto;
  max-width: 100%;
  min-width: 0;
}
</style>
