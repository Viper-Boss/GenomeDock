<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { computed, onMounted, onBeforeUnmount, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { api, ApiError } from '../api/client'
import { useApp } from '../stores/app'
import type { FixedPair } from './KinshipModel'
import { jointTemplate, parseJoint, type JointStudy, type JointInput } from './KinshipJoint'

interface MapStatus {
  ready: boolean
  supported: boolean
  offline: boolean
  sha256: string
  release: string
  source: string
}
const props = defineProps<{ pair: FixedPair; disabled: boolean }>()
const emit = defineEmits<{ change: [study?: JointStudy] }>()
const { locale } = useI18n(),
  app = useApp()
const l = (a: string, b: string) => (locale.value === 'en' ? b : a)
const info = ref<MapStatus>(),
  input = ref<JointInput>()
const operation = ref<'status' | 'download'>()
const blocked = computed(() => app.usage?.offline !== false || info.value?.offline !== false)
const failed = ref(false),
  mapError = ref('')
let ticket = 0
let controller: AbortController | undefined
watch(
  [info, input],
  () => {
    const m = info.value
    emit('change', m?.ready && m.supported && input.value ? { input: input.value, archive: m.sha256 } : undefined)
  },
  { flush: 'sync' },
)
onBeforeUnmount(() => {
  ticket++
  controller?.abort()
})
onMounted(() => request('status'))
async function request(action: 'status' | 'download') {
  if (
    props.disabled ||
    operation.value ||
    (action === 'download' && (blocked.value || !info.value?.supported || info.value.ready))
  )
    return
  operation.value = action
  mapError.value = ''
  controller = new AbortController()
  const signal = controller.signal
  try {
    const data = await api.post<MapStatus>(
      '/api/v1/recombination',
      { action, assembly: props.pair.full.assembly },
      signal,
    )
    if (signal.aborted) return
    if (
      !data ||
      typeof data.ready !== 'boolean' ||
      typeof data.supported !== 'boolean' ||
      typeof data.offline !== 'boolean' ||
      (data.supported && !/^[a-f0-9]{64}$/.test(data.sha256)) ||
      (!data.supported && data.ready)
    )
      throw new Error()
    info.value = data
  } catch (e) {
    if (signal.aborted) return
    if (action === 'status') info.value = undefined
    mapError.value =
      e instanceof ApiError
        ? l(e.body.message_zh, e.body.message_en)
        : l('图谱检查或下载失败，请重试。', 'Map check or download failed. Retry.')
  } finally {
    operation.value = undefined
  }
}
async function pick(e: Event) {
  const id = ++ticket
  const el = e.target as HTMLInputElement
  const file = el.files?.[0]
  el.value = ''
  failed.value = false
  input.value = undefined
  if (!file) return
  try {
    if (file.size > 65536 || !file.name.toLowerCase().endsWith('.json')) throw new Error()
    const parsed = parseJoint(await file.text(), props.pair)
    if (id === ticket) input.value = parsed.input
  } catch {
    if (id === ticket) failed.value = true
  }
}
function download() {
  const link = document.createElement('a')
  link.download = 'GenomeDock-GD110-adjacent-template.json'
  link.href = URL.createObjectURL(
    new Blob([JSON.stringify(jointTemplate(props.pair), null, 2)], { type: 'application/json' }),
  )
  try {
    link.click()
  } finally {
    setTimeout(() => URL.revokeObjectURL(link.href), 1000)
  }
}
</script>
<template>
  <div class="stack small joint">
    <strong>{{
      l(
        '研究预览。用相邻位点近似整条染色体，不保留远距离关联的全部信息。',
        'Research preview. Adjacent sites approximate each chromosome and may miss long-range associations.',
      )
    }}</strong>
    <div class="row wrap">
      <b>{{ pair.full.assembly }} · {{ l('重组图谱', 'Recombination map') }}</b>
      <button class="btn sm" id="kin-map-check" @click="request('status')" :disabled="!!operation || disabled">
        {{ l('检查本地', 'Check locally') }}
      </button>
    </div>
    <div v-if="operation" role="status">
      {{
        operation === 'download'
          ? l('正在下载并校验…', 'Downloading and verifying…')
          : l('正在检查本地文件…', 'Checking local files…')
      }}
    </div>
    <div v-if="mapError" class="notice warn" role="alert">{{ mapError }}</div>
    <template v-if="info">
      <div v-if="!info.supported" class="notice warn">
        {{ l('此版本暂不支持联合模型。', 'This build is unsupported for joint analysis.') }}
      </div>
      <template v-else>
        <div>{{ info.release }} · {{ info.source }}</div>
        <code>ZIP SHA-256 {{ info.sha256 }}</code>
        <div v-if="info.ready" class="notice ok" id="kin-map-ready">
          {{ l('图谱已就绪，可离线使用。', 'Map ready for offline use.') }}
        </div>
        <template v-else>
          <div v-if="blocked" class="notice warn">
            {{ l('离线或状态未知，已禁止下载。', 'Offline or unknown status. Downloads disabled.') }}
          </div>
          <div v-else>
            {{
              l(
                '点击后由本机或 NAS 从公开来源获取图谱，不发送样本。',
                'On request your device or NAS fetches the public map without sending samples.',
              )
            }}
          </div>
          <button
            id="kin-map-download"
            class="btn sm"
            :disabled="!!operation || disabled || blocked"
            @click="request('download')"
          >
            {{ l('下载并校验图谱', 'Download and verify map') }}
          </button>
        </template>
      </template>
    </template>
    <b>{{ l('汇总单倍型计数 · 同人群 88 对', 'Aggregate haplotype counts · 88 pairs, same cohort') }}</b>
    <button class="btn sm" id="kin-joint-template" :disabled="disabled" @click="download">
      {{ l('下载空白 JSON 模板', 'Download blank JSON template') }}
    </button>
    <details>
      <summary>{{ l('如何填写', 'How to fill it in') }}</summary>
      {{
        l(
          '保留模板中的位点顺序。填写 source、release 和每对的 counts（00、01、10、11 四个正整数，0 指 REF，1 指 ALT）。每对总数为 AN，两项 ALT 计数须分别等于 AC。请勿猜测或使用个人数据。',
          'Preserve the marker order. Fill source, release and counts for every pair with positive counts of 00, 01, 10, 11 (0 = REF, 1 = ALT). Totals must equal AN and each ALT count must match AC. Never guess or use individual records.',
        )
      }}
    </details>
    <label
      >{{ l('本地汇总 JSON，最多 64 KiB', 'Local aggregate JSON, 64 KiB maximum')
      }}<input type="file" accept=".json" id="kin-joint-file" :disabled="disabled" @change="pick"
    /></label>
    <div v-if="failed" class="notice warn" role="alert">
      {{
        l(
          '请核对人群、来源、版本、88 对位点的顺序及计数。',
          'Check the cohort, source, version, order and counts for all 88 pairs.',
        )
      }}
    </div>
    <div v-if="input">
      {{ input.source }} · {{ input.release }} ·
      {{ l('仅授权后提交至本机或 NAS，不保存。', 'Sent to your device or NAS only with permission. Not stored.') }}
    </div>
  </div>
</template>
<style scoped>
.joint {
  background: var(--card-2);
  padding: 14px;
  border-radius: var(--radius-sm);
}
input {
  max-width: 100%;
  display: block;
  margin-top: 4px;
}
summary {
  cursor: pointer;
  color: var(--primary);
}
</style>
