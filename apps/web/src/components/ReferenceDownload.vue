<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { computed, onBeforeUnmount, onDeactivated, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { Download, LockKeyhole, Radio } from 'lucide-vue-next'
import type { CatalogEntry, DownloadSettings, QuotaStatus } from '../api/types'
import { api, requestId } from '../api/client'
import { useApp } from '../stores/app'
import Modal from './Modal.vue'

const props = defineProps<{ entry: CatalogEntry }>()
const emit = defineEmits<{ started: [] }>()
const app = useApp()
const { t, locale } = useI18n()
const l = (zh: string, en: string) => locale.value === 'en' ? en : zh
const state = ref<'idle' | 'options' | 'submit'>('idle')
const offered = ref(false)
const blocked = ref(false)
const peers = ref(false)
const disabled = computed(() => !props.entry.checksum || !app.auth?.authenticated || app.usage?.offline === true ||
  !!props.entry.download_id || props.entry.local_status === 'verified')
let controller: AbortController | undefined
function reset() {
  controller?.abort()
  controller = undefined
  peers.value = false
  offered.value = false
  blocked.value = false
  state.value = 'idle'
}
watch([() => props.entry.id, () => props.entry.has_torrent, () => app.auth, disabled], reset, { flush: 'sync' })
onBeforeUnmount(reset)
onDeactivated(reset)

async function start() {
  if (disabled.value || state.value !== 'idle') return
  if (!props.entry.has_torrent) return submit()
  state.value = 'options'
  controller = new AbortController()
  const { signal } = controller
  try {
    const settings = await api.get<DownloadSettings>('/api/v1/settings/downloads', signal)
    if (signal.aborted || settings?.prefer_bt !== true) return
    const quota = await api.get<QuotaStatus>('/api/v1/downloads/upload-quota/today', signal)
    if (!signal.aborted) {
      blocked.value = (quota?.bt_blocked ?? quota?.reached) !== false
      offered.value = !blocked.value
    }
  } catch { /* The official HTTPS source remains available. */ }
}
async function submit() {
  if (disabled.value || state.value === 'submit') return
  const allow = state.value === 'options' && props.entry.has_torrent && offered.value && peers.value
  controller?.abort()
  controller = new AbortController()
  const { signal } = controller
  state.value = 'submit'
  try {
    await api.post('/api/v1/references/download', {
      resource_id: props.entry.id, client_request_id: requestId(),
      force_http: !allow, allow_reference_bt: allow,
    }, signal)
    if (signal.aborted) return
    app.toast(t('refs.downloadStarted'), 'ok')
    emit('started')
  } catch (e) {
    if (!signal.aborted) app.fail(e)
  } finally {
    if (!signal.aborted) reset()
  }
}
</script>
<template>
  <button class="btn sm primary" data-test="reference-download" type="button" :disabled="disabled || state !== 'idle'" @click="start">
    <Download :size="14" aria-hidden="true" />{{ entry.checksum ? t('refs.download') : l('需手动导入', 'Manual import required') }}
  </button>
  <Modal v-if="state === 'options'" :title="l('下载公开参考', 'Download public reference')" @close="reset">
    <div class="stack">
      <strong>{{ entry.name }}</strong>
      <span class="small muted">{{ entry.provider }}</span>
      <div class="row"><LockKeyhole :size="17" />{{ l('默认从官方 HTTPS 源下载。', 'Official HTTPS is the default.') }}</div>
      <label v-if="offered" class="row">
        <input v-model="peers" type="checkbox" data-test="reference-bt" />
        {{ l('仅这次允许使用 BT 和官方源', 'Allow peers and the official source for this download') }}
      </label>
      <p v-else-if="blocked" class="small muted">{{ l('当前上传额度不足，仅可使用官方源。', 'The upload budget is too low for BT. Only HTTPS is available.') }}</p>
      <p v-else class="small muted">{{ l('BT 需在下载设置中开启，且上传额度充足。', 'BT requires permission in download settings and a sufficient upload budget.') }}</p>
      <p v-if="offered" class="notice warn small">
        {{ l('使用 BT 时，其他节点可能看到你的 IP 地址和资源标识。下载期间及完成后可能上传这份公开参考。接近上传限额时优先走 HTTPS。', 'Peers may see your IP address and the resource identifier. This public reference may be uploaded during and after download. Near the upload limit, HTTPS takes priority.') }}
      </p>
    </div>
    <template #footer>
      <button class="btn" data-test="reference-dismiss" @click="reset">{{ t('common.cancel') }}</button>
      <button class="btn primary" :disabled="disabled" data-test="reference-confirm" @click="submit">
        <Radio v-if="peers" :size="15" />{{ peers ? l('允许 BT 并下载', 'Allow BT') : l('仅 HTTPS', 'HTTPS only') }}
      </button>
    </template>
  </Modal>
</template>
