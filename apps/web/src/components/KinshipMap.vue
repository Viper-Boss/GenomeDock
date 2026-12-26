<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { computed, onMounted, onBeforeUnmount, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { api, ApiError } from '../api/client'
import { useApp } from '../stores/app'
interface MapStatus {
  ready: boolean
  supported: boolean
  offline: boolean
  sha256: string
  release: string
  source: string
}
const props = defineProps<{ assembly: string; disabled: boolean }>()
const emit = defineEmits<{ change: [data?: MapStatus] }>()
const { locale } = useI18n(),
  app = useApp()
const l = (a: string, b: string) => (locale.value === 'en' ? b : a)
const info = ref<MapStatus>()
const mapError = ref('')
let controller: AbortController | undefined
onBeforeUnmount(() => controller?.abort())
const operation = ref<'status' | 'download'>()
const blocked = computed(() => app.usage?.offline !== false || info.value?.offline !== false)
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
    const data = await api.post<MapStatus>('/api/v1/recombination', { action, assembly: props.assembly }, signal)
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
    emit('change', data)
  } catch (e) {
    if (signal.aborted) return
    if (action === 'status') {
      info.value = undefined
      emit('change')
    }
    mapError.value =
      e instanceof ApiError
        ? l(e.body.message_zh, e.body.message_en)
        : l('图谱检查或下载失败，请重试。', 'Map check or download failed. Retry.')
  } finally {
    operation.value = undefined
  }
}
</script>
<template>
  <div class="row wrap">
    <b>{{ assembly }} · {{ l('重组图谱', 'Recombination map') }}</b>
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
</template>
<style scoped>
code {
  overflow-wrap: anywhere;
}
</style>
