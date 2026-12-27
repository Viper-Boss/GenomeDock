<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { Cpu, RadioTower, LockKeyhole, Server, ShieldCheck, WifiOff } from 'lucide-vue-next'
import Modal from '../Modal.vue'
import { checkedPlan } from './intent'
import { api, ApiError } from '../../api/client'
import {
  catalogOk,
  names,
  validConfig,
  endpoint,
  sensitiveField,
  requestBody,
  customModel,
  type Config,
  type Catalog,
  type Service,
} from './providers'
const props = defineProps<{ current?: Config; secure: boolean; offline: boolean }>()
const emit = defineEmits<{ close: []; offline: []; apply: [config?: Config] }>()
const { locale } = useI18n()
const l = (zh: string, en: string) => (locale.value === 'en' ? en : zh)
const catalog = ref<Catalog>()
const failed = ref(false)
const provider = ref<Service | 'local'>(props.current?.provider || 'local')
const model = ref(props.current?.model || '')
const key = ref('')
const canKeep = ref(!!props.current)
const path = ref(props.current?.baseUrl || '')
const address = computed(() => endpoint(path.value))
const custom = computed(() => provider.value === 'custom')
const lockTarget = computed(() => custom.value && (!address.value || !customModel(model.value)))
const chosen = computed(() => catalog.value?.providers.find((p) => p.id === provider.value))
const blocked = computed(() => props.offline || catalog.value?.offline !== false)
const activeKey = computed(() =>
  canKeep.value &&
  props.current?.provider === provider.value &&
  !key.value &&
  (!custom.value || (path.value === props.current?.baseUrl && model.value === props.current?.model))
    ? props.current?.apiKey
    : '',
)
const next = computed<Config | undefined>(() =>
  provider.value === 'local'
    ? undefined
    : {
        provider: provider.value,
        model: model.value,
        ...(custom.value ? { baseUrl: path.value } : {}),
        apiKey: key.value || activeKey.value || '',
      },
)
const alertCredential = computed(
  () =>
    custom.value &&
    [path.value, model.value].some(
      (s) =>
        sensitiveField(s, key.value) || (!!props.current?.apiKey && sensitiveField(s, props.current.apiKey)),
    ),
)
const ready = computed(
  () =>
    !next.value ||
    !!(
      catalog.value &&
      !blocked.value &&
      !alertCredential.value &&
      validConfig(next.value, catalog.value, props.secure)
    ),
)
const loading = ref(false)
const probe = ref<'ready' | 'running' | 'ok' | 'error' | 'timeout' | 'busy'>('ready')
const checking = computed(() => probe.value === 'running')
const ok = computed(() => ready.value && !checking.value)
let ctrl: AbortController | undefined
let connection: AbortController | undefined
function forgetTest() {
  connection?.abort()
  connection = undefined
  probe.value = 'ready'
}
async function load() {
  ctrl?.abort()
  const req = (ctrl = new AbortController())
  failed.value = false
  loading.value = true
  const timer = window.setTimeout(() => {
    if (ctrl === req) {
      ctrl = undefined
      req.abort()
      failed.value = true
      loading.value = false
    }
  }, 10000)
  try {
    const list = await api.get<Catalog>('/api/v1/assistant/providers', req.signal)
    if (req.signal.aborted || req !== ctrl) return
    if (!catalogOk(list)) throw Error()
    catalog.value = list
    if (list.offline && !props.offline) emit('offline')
    if (blocked.value) provider.value = 'local'
  } catch {
    if (!req.signal.aborted) failed.value = true
  } finally {
    clearTimeout(timer)
    if (ctrl === req) {
      ctrl = undefined
      loading.value = false
    }
  }
}
// Deliberately use the same bounded, authenticated plan endpoint as live
// requests. The probe is opt-in, carries one constant label and runs no job.
async function testConnection() {
  const current = next.value
  if (!current || !ok.value || !catalog.value || blocked.value) return
  const req = (connection = new AbortController())
  probe.value = 'running'
  const timer = window.setTimeout(() => {
    if (connection === req) {
      connection = undefined
      req.abort()
      probe.value = 'timeout'
    }
  }, 36000)
  function denyOffline() {
    provider.value = 'local'
    if (catalog.value) catalog.value = { ...catalog.value, offline: true }
    emit('offline')
  }
  try {
    const latest = await api.get<Catalog>('/api/v1/assistant/providers', req.signal)
    if (connection !== req || req.signal.aborted) return
    if (!catalogOk(latest)) throw Error()
    if (latest.offline) {
      denyOffline()
      return
    }
    const body = requestBody(current, ['overview'], latest, props.secure)
    if (!body) throw Error()
    const result = await api.post<unknown>('/api/v1/assistant/plan', body, req.signal)
    if (connection === req && !req.signal.aborted)
      probe.value = checkedPlan(result, ['overview']) ? 'ok' : 'error'
  } catch (err) {
    if (connection !== req || req.signal.aborted) return
    if (err instanceof ApiError && err.status === 403) {
      denyOffline()
      return
    }
    probe.value = err instanceof ApiError && [409, 429].includes(err.status) ? 'busy' : 'error'
  } finally {
    clearTimeout(timer)
    if (connection === req) connection = undefined
  }
}
onMounted(load)
onBeforeUnmount(() => {
  forgetTest()
  key.value = ''
  ctrl?.abort()
})
watch([provider, path, model, key], forgetTest, { flush: 'sync' })
watch(
  [path, model],
  () => {
    canKeep.value = false
    key.value = ''
  },
  { flush: 'sync' },
)
watch(
  provider,
  () => {
    canKeep.value = false
    key.value = ''
    path.value = ''
    model.value = chosen.value?.models[0] || ''
  },
  { flush: 'sync' },
)
watch(
  blocked,
  (v) => {
    if (v) {
      forgetTest()
      provider.value = 'local'
      key.value = ''
    }
  },
  { flush: 'sync' },
)
function save() {
  if (ok.value) emit('apply', next.value)
}
</script>
<template>
  <Modal :title="l('对话引擎与 API 设置', 'Chat engine & API settings')" :width="558" @close="emit('close')">
    <div class="models" data-test="assistant-models">
      <div class="providers">
        <label class="option default" :class="{ picked: provider === 'local' }">
          <input type="radio" name="gd-plan-engine" v-model="provider" value="local" />
          <Cpu :size="17" />{{ l('本地指令', 'Local commands') }}
        </label>
        <label
          v-if="catalog?.custom_available"
          class="option"
          :class="{ picked: custom, locked: blocked || !secure }"
        >
          <input
            type="radio"
            name="gd-plan-engine"
            v-model="provider"
            value="custom"
            :disabled="blocked || !secure"
          />
          {{ l('自定义 API', 'Custom API') }}
        </label>
        <label
          v-for="p in catalog?.providers"
          :key="p.id"
          class="option"
          :class="{ picked: p.id === provider, locked: blocked || (p.requires_key && !secure) }"
        >
          <input
            type="radio"
            name="gd-plan-engine"
            v-model="provider"
            :value="p.id"
            :disabled="blocked || (p.requires_key && !secure)"
          />
          <Server v-if="!p.requires_key" :size="17" />
          {{ names[p.id] }}
        </label>
      </div>
      <p v-if="loading" role="status">{{ l('正在读取可用的服务…', 'Loading provider options…') }}</p>
      <div v-else-if="failed" class="notice warn" role="alert">
        {{ l('模型配置读取失败，仍可用本地指令。', 'Model setup unavailable. Local commands still work.') }}
        <button class="btn sm" type="button" @click="load">{{ l('重试', 'Retry') }}</button>
      </div>
      <div v-else-if="offline || catalog?.offline" class="notice hint" data-test="assistant-offline">
        <WifiOff :size="17" />
        {{
          l(
            '已开启完全离线，所有 API（含 Ollama）暂停。要使用 API，请先回手动模式，在系统设置 → 隐私与统计中关闭完全离线。',
            'All APIs, including Ollama, are disabled in full offline mode. To use one, return to manual mode and turn off full offline mode in Settings → Privacy & stats.',
          )
        }}
      </div>
      <div v-if="!secure && !blocked" class="notice warn">
        {{
          l(
            '当前与服务的连接未加密。请通过可信 HTTPS、桌面或本机回环访问后再配置云端密钥。',
            'This connection is unencrypted. Use trusted HTTPS, desktop or loopback before entering a cloud key.',
          )
        }}
      </div>
      <template v-if="(chosen || custom) && !blocked">
        <template v-if="custom">
          <label class="field">
            <span>{{
              l('服务地址 · 兼容 OpenAI Chat Completions', 'Base URL · OpenAI Chat Completions compatible')
            }}</span>
            <input
              v-model.trim="path"
              class="input"
              type="url"
              autocomplete="off"
              autocapitalize="off"
              :spellcheck="false"
              maxlength="513"
              placeholder="https://example.org/v1"
              data-test="assistant-base"
            />
          </label>
          <p v-if="path && !address" class="warn">
            {{
              l(
                '请填写公网 HTTPS 域名，可带版本路径。不要包含密钥、查询参数或本地地址。',
                'Enter a public HTTPS hostname with an optional version path. Omit credentials, query parameters and local addresses.',
              )
            }}
          </p>
          <label class="field">
            <span>{{ l('模型名称', 'Model ID') }}</span>
            <input
              v-model.trim="model"
              type="text"
              class="input"
              autocomplete="off"
              autocapitalize="off"
              :spellcheck="false"
              maxlength="129"
              :placeholder="l('请按服务商提供的名称填写', 'Enter your provider’s model ID')"
              data-test="assistant-model-name"
            />
          </label>
          <p v-if="model && !customModel(model)" class="warn">
            {{
              l('请核对模型 ID，最多 128 个英文字符。', 'Check the model ID. Use up to 128 ASCII characters.')
            }}
          </p>
          <p>
            {{
              l(
                '请核实目标地址后再输入该平台的密钥。修改地址或模型会清空输入的密钥。需要支持 JSON 输出。',
                'Verify the destination before entering its key. Editing the URL or model clears the typed key. JSON output support is required.',
              )
            }}
          </p>
          <span v-if="alertCredential" role="alert" class="warn">{{
            l(
              '地址或模型名可能包含密钥。请把密钥仅填入下方的密码框。',
              'The address or model ID may contain a credential. Enter keys in the password field only.',
            )
          }}</span>
          <bdi v-else class="endpoint">{{ address || '—' }}</bdi>
        </template>
        <label v-else-if="chosen" class="field">
          <span>{{ l('模型', 'Model') }}</span>
          <select v-model="model" class="select" data-test="assistant-engine-model">
            <option v-for="m in chosen.models" :key="m" :value="m">{{ m }}</option>
          </select>
        </label>
        <p v-if="chosen" class="endpoint">{{ chosen.endpoint }}</p>
        <template v-if="(custom || chosen?.requires_key) && secure">
          <label class="field">
            <span><LockKeyhole :size="14" /> {{ l('本次对话的 API 密钥', 'API key for this chat') }}</span>
            <input
              v-model.trim="key"
              :disabled="lockTarget"
              type="password"
              class="input"
              data-test="assistant-key"
              :placeholder="
                activeKey
                  ? l('留空保留本次密钥', 'Leave empty to keep this session key')
                  : l('仅输入所选服务的密钥', 'Key for this provider only')
              "
              autocomplete="off"
              autocapitalize="off"
              :spellcheck="false"
              maxlength="513"
            />
          </label>
          <span v-if="key && !/^[a-zA-Z0-9_.-]{1,512}$/.test(key)" role="alert" class="warn">{{
            l(
              '请只填密钥本身，限英文、数字、点、下划线和短横线，最多 512 个字符。',
              'Use the key alone. Up to 512 letters, numbers, dots, underscores and hyphens.',
            )
          }}</span>
          <p>
            {{
              l(
                '不附带密钥。密钥由本机或 NAS 转交所选服务，退出或重置对话即清除。对方可见 IP 和时间，可能收费。',
                'Your GenomeDock server forwards the key to this provider. No keys are bundled or saved by the app. Exit, reset or sign out to clear it. Providers see the IP and request time and may charge you.',
              )
            }}
          </p>
        </template>
        <p v-else>
          {{
            l(
              '需提前在运行 GenomeDock 服务的那台机器启动 Ollama 并安装所选模型。这里不会下载模型。Ollama 自身的联网设置请单独管理。',
              'Start Ollama and install this model on the GenomeDock server host first. No model will be downloaded here. Manage Ollama’s own network settings separately.',
            )
          }}
        </p>
        <div class="test-line">
          <button
            v-if="checking"
            type="button"
            class="btn sm"
            data-test="assistant-probe-cancel"
            @click="forgetTest"
          >
            {{ l('停止等待', 'Stop waiting') }}
          </button>
          <button
            v-else
            type="button"
            class="btn sm"
            :disabled="!ok"
            data-test="assistant-probe"
            @click="testConnection"
          >
            <RadioTower :size="15" />{{ l('测试连接', 'Test connection') }}
          </button>
          <p>
            {{
              l(
                '仅用 overview 标签测试，可能计费。测试不会读取工作区。',
                'Uses only the overview label. May incur a fee. No workspace access.',
              )
            }}
          </p>
        </div>
        <span
          v-if="probe !== 'ready'"
          role="status"
          data-test="assistant-probe-status"
          :class="probe === 'ok' ? 'test-ok' : checking ? 'muted' : 'warn'"
          >{{
            {
              running: l('正在检查模型响应…', 'Checking the response…'),
              ok: l('连接成功，模型返回了有效的操作标签。', 'Connected. The model returned a valid label.'),
              busy: l('服务繁忙或已限流，请稍后再试。', 'Busy or rate-limited. Try later.'),
              timeout: l('连接超时，未自动重试。', 'Timed out. No automatic retry.'),
              error: l(
                '测试未通过。请核对服务地址、模型、密钥和 JSON 支持。',
                'Test failed. Check the endpoint, model, key and JSON support.',
              ),
            }[probe]
          }}</span
        >
        <p>
          {{
            l(
              '模型能复核操作标签、推荐下一步。对话原文、文件、路径和结果不发给模型。',
              'Models check labels and suggest next steps without your chat text, files, paths or results.',
            )
          }}
        </p>
      </template>
      <div v-else class="local-info">
        <ShieldCheck :size="20" />
        <p>
          {{
            l(
              '默认使用本地规则理解指令。无需密钥或大模型，可以直接查工作区、运行质控和生成报告。',
              'Local rules handle commands by default. No model or key is required to inspect the workspace, run QC or prepare reports.',
            )
          }}
        </p>
      </div>
    </div>
    <template #footer>
      <button v-if="current" type="button" class="btn ghost" @click="emit('apply', undefined)">
        {{ l('断开', 'Disconnect') }}
      </button>
      <button
        class="btn primary"
        type="button"
        data-test="assistant-model-apply"
        :disabled="!ok"
        @click="save"
      >
        {{ l('使用此引擎', 'Use this engine') }}
      </button>
    </template>
  </Modal>
</template>
<style scoped>
.test-line {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 8px;
}
.test-line p {
  flex: 1 1 170px;
  font-size: 12px;
}
.test-ok {
  color: var(--success);
  font-weight: 600;
}
.models {
  display: grid;
  grid-template-columns: minmax(0, 1fr);
  gap: 8px;
  font-size: 14px;
}
.models p {
  margin: 0;
  color: var(--text-2);
  line-height: 1.5;
  overflow-wrap: anywhere;
  min-width: 0;
}
.providers {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 8px;
}
.option {
  display: flex;
  gap: 8px;
  align-items: center;
  border: 1px solid var(--border);
  padding: 8px 10px;
  border-radius: 12px;
  cursor: pointer;
}
.option.default {
  grid-column: 1/-1;
}
.option input {
  margin: 0;
}
.option.picked {
  color: var(--primary);
  border-color: var(--primary);
  background: var(--primary-soft);
}
.option.locked {
  color: var(--text-3);
  background: var(--card-2);
  cursor: not-allowed;
}
.local-info,
.hint {
  display: flex;
  gap: 9px;
  align-items: flex-start;
}
.local-info svg,
.hint svg {
  flex: none;
  color: var(--success);
}
.local-info {
  background: var(--card-2);
  border-radius: 12px;
  padding: 13px;
}
.models .field {
  display: grid;
  gap: 6px;
  margin: 0;
  min-width: 0;
}
.models .endpoint {
  overflow-wrap: anywhere;
  margin-top: -2px;
  font: 12px var(--mono);
}
@media (max-width: 445px) {
  .providers {
    grid-template-columns: 1fr;
  }
  .option {
    padding: 10px;
  }
}
</style>
