<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { Download, FileJson, ShieldCheck } from 'lucide-vue-next'
import { useApp } from '../stores/app'
import { useLive } from '../stores/live'
import { diagnosticBundle, type DiagnosticLevel } from './diagnosticBundle'

const { locale } = useI18n()
const l = (zh: string, en: string) => locale.value === 'en' ? en : zh
const app = useApp()
const live = useLive()
const level = ref<DiagnosticLevel>('basic')
const checked = ref(false)
const state = ref<'ready' | 'changed' | 'requested' | 'error'>('ready')
const preview = computed(() => app.auth?.authenticated && app.about
  ? diagnosticBundle(app.about, app.usage?.offline, live.connected, level.value)
  : '')
watch(() => app.auth, () => {
  level.value = 'basic'
  checked.value = false
  state.value = 'ready'
}, { flush: 'sync' })
watch(preview, () => {
  state.value = checked.value ? 'changed' : 'ready'
  checked.value = false
}, { flush: 'sync' })

function save() {
  if (!checked.value || !preview.value) return
  try {
    const link = document.createElement('a')
    if (!('download' in link)) throw Error()
    link.download = 'GenomeDock-Diagnostics.json'
    const url = URL.createObjectURL(new Blob([preview.value], { type: 'application/json;charset=utf-8' }))
    try {
      link.href = url
      link.click()
      state.value = 'requested'
      checked.value = false
    } finally {
      window.setTimeout(() => URL.revokeObjectURL(url), 1000)
    }
  } catch {
    state.value = 'error'
  }
}
</script>

<template>
  <section class="card diagnostics" aria-labelledby="diagnostic-title" data-test="diagnostics">
    <div class="intro">
      <span class="shield"><ShieldCheck :size="24" aria-hidden="true" /></span>
      <div>
        <h2 id="diagnostic-title">{{ l('本地诊断包', 'Local diagnostics') }}</h2>
        <p>{{ l('排查软件问题时，可以把下方预览保存为 JSON。只保存在本机，不自动发送。', 'Save the preview as a JSON file for troubleshooting. Nothing is sent automatically.') }}</p>
      </div>
    </div>
    <p v-if="!preview" role="status" class="notice warn">
      {{ l('暂时无法读取应用信息。请检查连接和登录状态。', 'App information unavailable. Check your connection and sign-in status.') }}
    </p>
    <template v-else>
      <fieldset>
        <legend>{{ l('选择包含的信息', 'Choose what to include') }}</legend>
        <div class="levels">
          <label :class="{ selected: level === 'basic' }">
            <input v-model="level" name="diagnostic-level" type="radio" value="basic" data-test="diagnostics-basic" />
            <span>
              <strong>{{ l('基础信息', 'Basic') }}</strong>
              <small>{{ l('应用版本、运行模式、数据库版本、离线模式和事件连接状态。', 'App version, runtime mode, database schema, offline mode and event connection.') }}</small>
            </span>
          </label>
          <label :class="{ selected: level === 'engines' }">
            <input v-model="level" name="diagnostic-level" type="radio" value="engines" data-test="diagnostics-engines" />
            <span>
              <strong>{{ l('包含工具状态', 'Include engines') }}</strong>
              <small>{{ l('另含平台和 6 个内置工具的检测结果、版本及来源类型。', 'Also includes platform, check results, versions and source types for six built-in tools.') }}</small>
            </span>
          </label>
        </div>
      </fieldset>
      <div class="preview">
        <div class="caption">
          <FileJson :size="16" aria-hidden="true" />
          <b id="diagnostic-preview">{{ l('完整导出预览', 'Full export preview') }}</b>
          <span class="num">{{ preview.length }} B</span>
        </div>
        <pre tabindex="0" role="region" aria-labelledby="diagnostic-preview" data-test="diagnostics-preview">{{ preview }}</pre>
      </div>
      <p>{{ l('仅使用当前页面已有的状态。null 表示未知或已隐藏。不含文件路径、样本、密钥、任务和日志。', 'Uses the current app snapshot. null means unknown or withheld. No paths, samples, credentials, jobs or logs.') }}</p>
      <p v-if="level === 'engines'" class="notice small">
        {{ l('工具信息可能已改变，可先到「工具引擎」重新检测。平台和版本组合可能帮助他人识别你的环境。', 'For fresh results, recheck in Engines first. Platform and version combinations may distinguish your setup.') }}
      </p>
      <div class="actions">
        <label>
          <input v-model="checked" data-test="diagnostics-check" type="checkbox" @change="state = 'ready'" />
          {{ l('已核对预览，可以保存到本机', 'I reviewed the preview and want to save it locally') }}
        </label>
        <button class="btn primary" type="button" :disabled="!checked" data-test="diagnostics-save" @click="save">
          <Download :size="16" aria-hidden="true" />{{ l('导出 JSON', 'Export JSON') }}
        </button>
      </div>
      <p v-if="state === 'error'" role="alert" class="notice err">
        {{ l('无法启动下载。请检查下载权限，或在浏览器中重试。', 'Could not start download. Check download permissions or retry in a browser.') }}
      </p>
      <p v-else-if="state === 'requested'" role="status">
        {{ l('已请求保存，请在下载列表中确认文件。', 'Save requested. Check your downloads for the file.') }}
      </p>
      <p v-else-if="state === 'changed'" role="status">
        {{ l('预览已变化，请重新核对。', 'Preview changed. Please review it again.') }}
      </p>
    </template>
  </section>
</template>

<style scoped>
.diagnostics { display: grid; gap: 16px; grid-template-columns: minmax(0, 1fr); min-width: 0; overflow-wrap: anywhere; }
.intro, .caption, label, .actions { display: flex; align-items: center; gap: 12px; }
.intro { align-items: flex-start; }
.shield { width: 44px; height: 44px; flex: none; display: grid; place-items: center; border-radius: 14px; color: var(--success); background: var(--success-soft); }
h2 { margin: 0 0 3px; font-size: 18px; }
p, small { color: var(--text-2); margin: 0; font-size: 13px; line-height: 1.6; }
fieldset { border: 0; min-width: 0; margin: 0; padding: 0; }
legend { font-weight: 600; padding: 0 0 9px; font-size: 14px; }
.levels { display: grid; gap: 10px; grid-template-columns: repeat(auto-fit, minmax(min(250px, 100%), 1fr)); }
label { cursor: pointer; align-items: flex-start; font-size: 14px; gap: 9px; line-height: 1.5; }
.levels label { padding: 13px; border-radius: 12px; border: 1px solid var(--border); }
.levels label.selected { border-color: var(--primary); background: var(--primary-soft); }
input { width: 16px; height: 16px; margin: 2px 0 0; flex: none; accent-color: var(--primary); }
small { display: block; margin-top: 3px; }
.preview { border-radius: 12px; border: 1px solid var(--border); background: var(--card-2); }
.caption { padding: 10px 14px; font-size: 13px; gap: 7px; border-bottom: 1px solid var(--border); }
.caption svg { color: var(--primary); }
.caption span { margin-left: auto; color: var(--text-2); }
pre { margin: 0; padding: 12px; white-space: pre-wrap; font-size: 12px; line-height: 1.55; max-height: min(320px, 45vh); overflow: auto; outline-offset: -3px; }
.actions { justify-content: space-between; flex-wrap: wrap; }
@media (max-width: 580px) { .actions .btn { width: 100%; } }
</style>
