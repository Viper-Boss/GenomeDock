<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { computed, onMounted, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRouter } from 'vue-router'
import { ArrowDown, ArrowUp, Download, FileArchive, Globe, Magnet, Pause, Play, Plus, Radio, Settings2, Trash2, Wifi, X, Zap } from 'lucide-vue-next'
import LineChart from '../components/LineChart.vue'
import Modal from '../components/Modal.vue'
import ReferenceDownload from '../components/ReferenceDownload.vue'
import { api, errorText, requestId } from '../api/client'
import type { CatalogEntry, DownloadRecord, DownloadSettings, DownloadsView } from '../api/types'
import { useApp } from '../stores/app'
import { useLive } from '../stores/live'
import { bytes, dateTime, duration, eta, middle, speed } from '../utils/format'
import { openExternal, thunderAvailable } from '../utils/desktop'

const { t, locale } = useI18n()
const router = useRouter()
const app = useApp()
const live = useLive()
const tab = ref<'active' | 'completed' | 'bt' | 'settings'>('active')
const view = ref<DownloadsView | null>(null)
const link = ref('')
const torrent = ref<{ name: string; b64: string } | null>(null)
const busy = ref(false)
const addError = ref('')
const thunder = ref(false)
const recommended = ref<CatalogEntry[]>([])
const settings = ref<DownloadSettings | null>(null)
const quotaChoice = ref('10')
const customGb = ref(10)
const pendingRemoval = ref<DownloadRecord | null>(null)
const deleteFiles = ref(false)
const removing = ref(false)
const finishedStatuses = ['complete', 'seeding', 'verified', 'checksum_failed']
const isFinished = (d: DownloadRecord) => finishedStatuses.includes(d.status)

async function load() {
  try {
    view.value = await api.get<DownloadsView>('/api/v1/downloads?group=all')
  } catch (e) {
    app.fail(e)
  }
}
onMounted(async () => {
  load()
  thunder.value = await thunderAvailable()
  try {
    recommended.value = (await api.get<CatalogEntry[]>('/api/v1/references/catalog')).filter((c) => c.recommended).slice(0, 3)
    settings.value = await api.get<DownloadSettings>('/api/v1/settings/downloads')
    syncQuotaChoice()
  } catch (e) {
    app.fail(e)
  }
})
watch(() => live.downloads, (v) => v && (view.value = v))

const GB = 1024 ** 3
function syncQuotaChoice() {
  const q = settings.value?.daily_upload_quota
  if (q === null || q === undefined) quotaChoice.value = 'unlimited'
  else if ([0, 0.5, 1, 5, 10].some((g) => Math.round(g * GB) === q)) quotaChoice.value = String(q / GB)
  else {
    quotaChoice.value = 'custom'
    customGb.value = +(q / GB).toFixed(2)
  }
}

const items = computed(() => {
  const all = view.value?.items ?? []
  if (tab.value === 'active') return all.filter((d) => ['waiting', 'active', 'paused', 'error', 'verifying'].includes(d.status))
  if (tab.value === 'completed') return all.filter((d) => ['complete', 'seeding', 'verified', 'checksum_failed'].includes(d.status))
  if (tab.value === 'bt') return all.filter((d) => ['magnet', 'torrent'].includes(d.source_kind))
  return []
})
const hist = computed(() => view.value?.speed_history ?? [])
const labels = computed(() => hist.value.map((p) => new Date(p.time).toLocaleTimeString([], { hour12: false, hour: '2-digit', minute: '2-digit' })))
const quota = computed(() => view.value?.quota)
const btBlocked = computed(() => quota.value?.bt_blocked ?? quota.value?.reached)
const en = computed(() => locale.value === 'en')

function pct(d: DownloadRecord) {
  return d.total_bytes ? d.completed_bytes / d.total_bytes : 0
}
function icon(d: DownloadRecord) {
  return d.source_kind === 'magnet' ? Magnet : d.source_kind === 'torrent' ? FileArchive : Globe
}
async function add() {
  busy.value = true
  addError.value = ''
  try {
    await api.post('/api/v1/downloads', torrent.value ? { torrent_base64: torrent.value.b64, client_request_id: requestId() } : { uri: link.value.trim(), client_request_id: requestId() })
    link.value = ''
    torrent.value = null
    tab.value = 'active'
    load()
  } catch (e) {
    addError.value = errorText(e, locale.value)
  } finally {
    busy.value = false
  }
}
async function sendToThunder() {
  try {
    const r = await api.post<{ link: string }>('/api/v1/downloads/thunder-link', { url: link.value.trim() })
    await openExternal(r.link)
  } catch (e) {
    addError.value = errorText(e, locale.value)
  }
}
function onTorrent(ev: Event) {
  const f = (ev.target as HTMLInputElement).files?.[0]
  if (!f) return
  const reader = new FileReader()
  reader.onload = () => {
    const s = String(reader.result)
    torrent.value = { name: f.name, b64: s.slice(s.indexOf(',') + 1) }
  }
  reader.readAsDataURL(f)
}
async function act(d: DownloadRecord, a: 'pause' | 'resume') {
  try {
    await api.post(`/api/v1/downloads/${d.id}/${a}`)
    load()
  } catch (e) {
    app.fail(e)
  }
}
function askRemove(d: DownloadRecord) {
  pendingRemoval.value = d
  deleteFiles.value = false
}
async function remove() {
  const d = pendingRemoval.value
  if (!d || removing.value) return
  removing.value = true
  try {
    await api.del(`/api/v1/downloads/${d.id}?delete_files=${deleteFiles.value}`)
    pendingRemoval.value = null
    await load()
  } catch (e) {
    app.fail(e)
    await load()
  } finally {
    removing.value = false
  }
}
async function saveSettings() {
  if (!settings.value) return
  const s = { ...settings.value }
  s.daily_upload_quota = quotaChoice.value === 'unlimited' ? null : quotaChoice.value === 'custom' ? Math.round(customGb.value * GB) : Math.round(Number(quotaChoice.value) * GB)
  if (s.daily_upload_quota !== null && (!Number.isSafeInteger(s.daily_upload_quota) ||
    s.daily_upload_quota < 0 || (quotaChoice.value === 'custom' && typeof customGb.value !== 'number'))) {
    app.toast(en.value ? 'Enter a valid daily quota in GiB.' : '请输入有效的每日上传额度，单位 GiB。', 'err')
    return
  }
  try {
    await api.put('/api/v1/settings/downloads', s)
    settings.value = s
    app.toast(t('common.saved'), 'ok')
    load()
  } catch (e) {
    app.fail(e)
  }
}
const mbps = (v: number) => +(v / 1024 / 1024).toFixed(2)
</script>

<template>
  <div class="page">
    <router-link v-if="app.usage?.offline" class="notice small" to="/settings?tab=privacy">{{ locale==='en' ? 'Offline · Privacy settings' : '已离线 · 隐私设置' }} →</router-link>
    <div class="cols">
      <div class="stack" style="min-width: 0">
        <section class="card">
          <div class="head">
            <Download :size="26" class="hi" />
            <div><h1>{{ t('dl.title') }}</h1><p class="muted small" style="margin: 2px 0 0">{{ t('dl.subtitle') }}</p></div>
          </div>
          <div class="tabs" style="margin-top: 12px">
            <button :class="{ active: tab === 'active' }" @click="tab = 'active'">{{ t('dl.tabActive') }}</button>
            <button :class="{ active: tab === 'completed' }" @click="tab = 'completed'">{{ t('dl.tabDone') }}</button>
            <button :class="{ active: tab === 'bt' }" @click="tab = 'bt'">{{ t('dl.tabBt') }}</button>
            <button :class="{ active: tab === 'settings' }" @click="tab = 'settings'">{{ t('dl.tabSettings') }}</button>
          </div>
          <div v-if="view && !view.engine.running" class="notice err" style="margin-top: 12px">{{ t('dl.engineMissing') }} <span class="small">{{ view.engine.error }}</span></div>

          <div v-if="tab !== 'settings'" class="list">
            <div v-if="!items.length" class="empty small">{{ t('dl.noTasks') }}</div>
            <div v-for="d in items" :key="d.id" class="dl">
              <span class="di" :class="d.source_kind"><component :is="icon(d)" :size="22" /></span>
              <div class="dm">
                <div class="row wrap">
                  <b class="ellipsis" :title="d.name">{{ middle(d.name, 56) }}</b>
                </div>
                <div class="row wrap small">
                  <span v-if="d.resource_id" class="tag">{{ t('nav.references') }}</span>
                  <span class="tag gray">{{ d.source_kind.toUpperCase() }}</span>
                  <span class="num muted">{{ bytes(d.total_bytes) }}</span>
                  <span class="tag" :class="{ ok: ['complete', 'verified', 'seeding'].includes(d.status), err: ['error', 'checksum_failed'].includes(d.status), warn: d.status === 'paused' }">{{ t('dl.status.' + d.status) }}</span>
                  <span v-if="d.quota_paused" class="tag warn">{{ t('dl.quotaPaused') }}</span>
                </div>
                <div class="row">
                  <div class="progress" style="flex: 1"><div :style="{ width: (pct(d) * 100).toFixed(1) + '%' }" /></div>
                  <span class="num small" style="width: 58px; text-align: right">{{ (pct(d) * 100).toFixed(1) }}%</span>
                </div>
                <div class="row wrap small muted num">
                  <span>{{ bytes(d.completed_bytes) }} / {{ bytes(d.total_bytes) }}</span>
                  <span class="spacer" />
                  <span><ArrowDown :size="12" /> {{ speed(d.download_speed) }}</span>
                  <span v-if="d.source_kind === 'magnet' || d.source_kind === 'torrent'"><ArrowUp :size="12" /> {{ speed(d.upload_speed) }}</span>
                  <span>{{ t('dl.peers') }} {{ d.connections }}</span>
                  <span>{{ t('dl.eta') }} {{ duration(eta((d.total_bytes ?? 0) - d.completed_bytes, d.download_speed)) }}</span>
                </div>
                <div v-if="d.error_message" class="small" style="color: var(--danger)">{{ d.error_message }}</div>
                <div v-if="d.checksum_result?.startsWith('job:')" class="small"><router-link :to="`/jobs?id=${d.checksum_result.slice(4)}`">{{ t('kinds.reference_import') }} →</router-link></div>
              </div>
              <div class="da">
                <button v-if="['active', 'waiting', 'seeding'].includes(d.status)" class="btn sm icon-only" :title="t('common.pause')" @click="act(d, 'pause')"><Pause :size="15" /></button>
                <button v-else-if="['paused', 'error'].includes(d.status)" class="btn sm icon-only" :title="t('common.resume')" :disabled="app.usage?.offline || (btBlocked && ['magnet','torrent'].includes(d.source_kind))" @click="act(d, 'resume')"><Play :size="15" /></button>
                <button v-if="d.status === 'paused' && d.quota_paused && settings?.auto_resume_next_day" class="btn sm"
                  :disabled="app.usage?.offline" @click="act(d, 'pause')">{{ en ? 'Keep paused' : '保持暂停' }}</button>
                <button class="btn sm icon-only" :title="t(isFinished(d) ? 'dl.deleteDownload' : 'dl.cancelDownload')" :aria-label="t(isFinished(d) ? 'dl.deleteDownload' : 'dl.cancelDownload')" @click="askRemove(d)"><Trash2 v-if="isFinished(d)" :size="15" /><X v-else :size="15" /></button>
              </div>
            </div>
          </div>

          <div v-else-if="settings" class="stack" style="margin-top: 16px">
            <div class="grid2">
              <div class="field"><label>{{ t('dl.settings.maxConcurrent') }}</label><input v-model.number="settings.max_concurrent" type="number" min="1" max="16" class="input" /></div>
              <div class="field"><label>{{ t('dl.settings.ports') }}</label><input v-model="settings.bt_listen_ports" class="input" /></div>
              <div class="field"><label>{{ t('dl.settings.maxDown') }}</label><input :value="mbps(settings.max_download_speed)" type="number" min="0" step="0.5" class="input" @change="settings.max_download_speed = Math.round(+($event.target as HTMLInputElement).value * 1048576)" /><span class="hint">{{ t('dl.settings.unit') }}</span></div>
              <div class="field"><label>{{ t('dl.settings.maxUp') }}</label><input :value="mbps(settings.max_upload_speed)" type="number" min="0" step="0.5" class="input" @change="settings.max_upload_speed = Math.round(+($event.target as HTMLInputElement).value * 1048576)" /><span class="hint">{{ t('dl.settings.unit') }}</span></div>
              <div class="field">
                <label>{{ t('dl.settings.quota') }}</label>
                <select v-model="quotaChoice" class="select">
                  <option value="0">{{ t('dl.settings.quotaZero') }}</option>
                  <option value="0.5">500 MiB</option><option value="1">1 GiB</option><option value="5">5 GiB</option><option value="10">10 GiB</option>
                  <option value="custom">{{ t('dl.settings.custom') }}</option>
                  <option value="unlimited">{{ t('common.unlimited') }}</option>
                </select>
                <input v-if="quotaChoice === 'custom'" v-model.number="customGb" type="number" min="0" step="0.5" class="input" placeholder="GiB" />
                <span v-if="quotaChoice === 'unlimited'" class="hint" style="color: var(--warning)">{{ t('dl.settings.quotaUnlimitedWarn') }}</span>
              </div>
              <div class="field"><label>{{ t('dl.settings.seedRatio') }}</label><input v-model.number="settings.seed_ratio" type="number" min="0" step="0.1" class="input" /></div>
              <div class="field"><label>{{ t('dl.settings.seedTime') }}</label><input v-model.number="settings.seed_time_minutes" type="number" min="0" class="input" /></div>
            </div>
            <label class="row"><span class="switch"><input v-model="settings.auto_resume_next_day" type="checkbox" /><span /></span>{{ t('dl.settings.autoResume') }}</label>
            <label class="row"><span class="switch"><input v-model="settings.enable_dht" type="checkbox" /><span /></span>{{ t('dl.settings.dht') }}</label>
            <div class="small muted">
              {{ en ? 'DHT and port changes apply the next time the download engine starts. Offline mode stops it immediately.' :
                'DHT 和监听端口在下次启动下载引擎时生效。需要立即停止时，请开启完全离线模式。' }}
            </div>
            <label class="row"><span class="switch"><input v-model="settings.prefer_bt" type="checkbox" /><span /></span>{{ t('dl.settings.preferBt') }}</label>
            <div class="notice small">
              {{ en ? 'BT slows as the daily allowance runs low. The last 16 KiB are reserved. HTTP downloads can continue.' :
                '每日上传额度越少，BT 上传速度越低。剩余 16 KiB 时暂停 BT，HTTP 下载可继续。' }}
              {{ t('dl.settings.quotaNote') }}
            </div>
            <div class="row"><span class="spacer" /><button class="btn primary" @click="saveSettings">{{ t('common.save') }}</button></div>
          </div>
        </section>

        <div class="grid2">
          <section class="card">
            <div class="card-title"><Radio :size="18" class="icon" />{{ t('dl.speedChart') }}</div>
            <LineChart
              :series="[
                { name: t('dl.down'), color: 'var(--series-1)', values: hist.map((p) => p.download_bps) },
                { name: t('dl.up'), color: 'var(--series-2)', values: hist.map((p) => p.upload_bps) },
              ]"
              :labels="labels" :y-format="(v) => speed(v)" :height="170" :empty-text="t('dl.noChart')"
            />
          </section>
          <section class="card">
            <div class="card-title"><Wifi :size="18" class="icon" />{{ t('dl.net') }}<span class="spacer" />
              <span class="tag" :class="view?.engine.running ? 'ok' : 'err'">{{ view?.engine.running ? `aria2 ${view.engine.version}` : t('dl.engineMissing') }}</span></div>
            <div class="nstats">
              <div><span class="muted small">{{ t('dl.totalDown') }}</span><b class="num">{{ speed(view?.download_bps) }}</b></div>
              <div><span class="muted small">{{ t('dl.totalUp') }}</span><b class="num">{{ speed(view?.upload_bps) }}</b></div>
              <div><span class="muted small">{{ t('dl.active') }}</span><b class="num">{{ view?.active ?? 0 }}</b></div>
              <div><span class="muted small">{{ t('dl.settings.todayUsage') }}</span><b class="num">{{ bytes(quota?.used_bytes ?? 0) }}</b></div>
            </div>
          </section>
        </div>
      </div>

      <div class="stack side">
        <section class="card stack">
          <div class="card-title"><Plus :size="18" class="icon" />{{ t('dl.newTask') }}</div>
          <textarea v-model="link" class="input" rows="3" :placeholder="t('dl.linkPh')" :disabled="!!torrent" />
          <label class="btn sm" style="align-self: flex-start">
            <FileArchive :size="14" />{{ torrent ? torrent.name : t('dl.chooseTorrent') }}
            <input type="file" accept=".torrent,application/x-bittorrent" hidden @change="onTorrent" />
          </label>
          <div v-if="addError" class="notice err small">{{ addError }}</div>
          <button class="btn primary block" :disabled="app.usage?.offline || busy || (!link.trim() && !torrent)" @click="add"><Download :size="16" />{{ t('dl.startNow') }}</button>
          <template v-if="thunder && !app.usage?.offline">
            <button class="btn block" :disabled="!link.trim() || link.startsWith('magnet')" @click="sendToThunder"><Zap :size="16" />{{ t('dl.thunder') }}</button>
            <span class="small faint">{{ t('dl.thunderTip') }}</span>
          </template>
          <span class="small faint">{{ t('dl.privateNote') }}</span>
        </section>

        <section class="card stack">
          <div class="card-title"><Settings2 :size="18" class="icon" />{{ t('dl.settings.todayUsage') }}</div>
          <div v-if="view?.engine.dht_enabled" class="notice warn small" role="status" data-test="dht-active">
            {{ en ? 'DHT is enabled for BT peer discovery. Peers can see your IP. Review Download settings.' :
              '下载引擎已允许 DHT 发现 BT 节点，其他节点可见你的 IP。可在下载设置中关闭。' }}
          </div>
          <div class="progress"><div :style="{ width: (quota?.percent ?? 0) + '%' }" :class="{ warnbar: btBlocked }" /></div>
          <div class="row small num"><span>{{ bytes(quota?.used_bytes ?? 0) }} / {{ quota?.quota_bytes === null ? t('common.unlimited') : bytes(quota?.quota_bytes ?? 0) }}</span><span class="spacer" /><span>{{ quota?.percent !== null && quota?.percent !== undefined ? quota.percent.toFixed(0) + '%' : '' }}</span></div>
          <div class="small muted">{{ t('dl.settings.resetAt') }}: {{ dateTime(quota?.next_reset, locale) }} · {{ t('dl.settings.tz') }} UTC{{ quota?.timezone }}</div>
          <div v-if="quota && quota.remaining_bytes !== null" class="small num" data-test="quota-left">
            {{ en ? 'Remaining today' : '今日剩余' }} · {{ bytes(quota.remaining_bytes) }}
          </div>
          <div v-if="btBlocked" class="notice warn small" role="status" data-test="quota-blocked">
            {{ quota?.reached ? t('dl.quotaPaused') : en ? 'BT paused to reserve the last 16 KiB.' : '为保留最后 16 KiB 额度，已暂停 BT。' }}
            {{ en ? 'HTTP downloads can continue.' : 'HTTP 下载可继续。' }}
          </div>
          <div v-else-if="view?.engine.running && quota?.effective_upload_bps" class="small num" data-test="quota-rate">
            {{ en ? 'BT upload limit' : '当前 BT 上传限速' }} · {{ speed(quota.effective_upload_bps) }}
          </div>
        </section>

        <section class="card stack">
          <div class="card-title">{{ t('dl.recommend') }}<span class="spacer" /><router-link class="small" to="/references">{{ t('dl.more') }} →</router-link></div>
          <div v-for="c in recommended" :key="c.id" class="rec">
            <div style="min-width: 0"><b class="ellipsis" style="display: block">{{ c.name }}</b><span class="small muted">{{ c.provider }}</span></div>
            <span class="spacer" />
            <span v-if="c.local_status === 'verified'" class="tag ok">✓</span>
            <button v-else-if="c.download_id" class="btn sm" @click="router.push('/downloads')">{{ t('refs.downloading') }}</button>
            <ReferenceDownload v-else :entry="c" @started="load()" />
          </div>
        </section>
      </div>
    </div>
    <Modal v-if="pendingRemoval" :title="t(isFinished(pendingRemoval) ? 'dl.deleteDownload' : 'dl.cancelDownload')" @close="!removing && (pendingRemoval = null)">
      <p>{{ t(isFinished(pendingRemoval) ? 'dl.deleteConfirm' : 'dl.removeConfirm') }}</p>
      <p class="small muted" style="margin-top: 8px">{{ pendingRemoval.name }}</p>
      <label class="row" style="margin-top: 16px"><input v-model="deleteFiles" type="checkbox" :disabled="removing" />{{ t('dl.removeWithFiles') }}</label>
      <template #footer>
        <button class="btn" :disabled="removing" @click="pendingRemoval = null">{{ t('common.cancel') }}</button>
        <button class="btn primary" :disabled="removing" @click="remove">{{ t(isFinished(pendingRemoval) ? 'dl.deleteDownload' : 'dl.cancelDownload') }}</button>
      </template>
    </Modal>
  </div>
</template>

<style scoped>
.cols { display: grid; grid-template-columns: minmax(0, 1fr) 340px; gap: 16px; align-items: start; }
.head { display: flex; gap: 12px; align-items: flex-start; }
.head h1 { font-size: 20px; }
.hi { color: var(--primary); flex: none; margin-top: 2px; }
.list { display: flex; flex-direction: column; }
.dl { display: flex; gap: 12px; padding: 14px 4px; border-bottom: 1px solid var(--border); align-items: flex-start; }
.di { width: 46px; height: 46px; border-radius: 12px; display: flex; align-items: center; justify-content: center; background: var(--violet-soft); color: var(--violet); flex: none; }
.di.torrent, .di.magnet { background: var(--success-soft); color: var(--success); }
.di.http, .di.ftp { background: var(--card-2); color: var(--text-2); }
.dm { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 6px; }
.da { display: flex; gap: 6px; }
.grid2 { display: grid; grid-template-columns: 1fr 1fr; gap: 16px; }
.nstats { display: grid; grid-template-columns: 1fr 1fr; gap: 16px; }
.nstats div { display: flex; flex-direction: column; }
.nstats b { font-size: 20px; }
.rec { display: flex; align-items: center; gap: 8px; padding: 6px 0; border-bottom: 1px solid var(--border); }
.warnbar { background: var(--warning) !important; }
@media (max-width: 1200px) { .cols { grid-template-columns: minmax(0, 1fr); } }
@media (max-width: 720px) { .grid2 { grid-template-columns: minmax(0, 1fr); } }
</style>
