<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import {
  computed,
  defineAsyncComponent,
  nextTick,
  onBeforeUnmount,
  onMounted,
  ref,
  shallowRef,
  watch,
} from 'vue'
import { useI18n } from 'vue-i18n'
import {
  ArrowLeft,
  ArrowUp,
  ArrowRight,
  Archive,
  Activity,
  ChartNoAxesCombined,
  ChevronDown,
  CircleHelp,
  FileText,
  Languages,
  LoaderCircle,
  LockKeyhole,
  MessageSquarePlus,
  Moon,
  Settings2,
  Sparkles,
  Sun,
  SunMoon,
  ShieldCheck,
  X,
  Square,
  Box,
  FolderOpen,
  ListChecks,
} from 'lucide-vue-next'
import Modal from '../components/Modal.vue'
import { useApp } from '../stores/app'
import { useLive } from '../stores/live'
import { isTauri } from '../utils/desktop'
import type { UsageStatus } from '../api/types'
import { api, ApiError } from '../api/client'
import {
  phrases,
  isResult,
  reportStep,
  checkedPlan,
  maxPrompt,
  interpret,
  type Step,
  type Topic,
} from '../components/assistant/intent'
import { replies } from '../components/assistant/conversation'
import { hints, titles, nextSteps, checkedSuggestions, type Goal } from '../components/assistant/guidance'
import {
  names,
  catalogOk,
  providerEndpoint,
  endpoint,
  trustedConnection,
  requestBody,
  type Config,
  type Catalog,
} from '../components/assistant/providers'
import { actionId, type ActionKind } from '../components/assistant/action'
import type { ResultKind } from '../components/assistant/results'
import AssistantOrb from '../components/assistant/AssistantOrb.vue'
import ModelSettings from '../components/assistant/ModelSettings.vue'
const AssistantAction = defineAsyncComponent(() => import('../components/assistant/AssistantAction.vue'))
const QcAction = defineAsyncComponent(() => import('../components/assistant/QcAction.vue'))
const AssistantResults = defineAsyncComponent(() => import('../components/assistant/AssistantResults.vue'))
const TaskReceipt = defineAsyncComponent(() => import('../components/assistant/TaskReceipt.vue'))
const props = defineProps<{ active: boolean }>()
const emit = defineEmits<{ exit: [] }>()
const app = useApp()
const live = useLive()
const { locale } = useI18n()
const en = computed(() => locale.value === 'en')
const l = (a: string, b: string) => (en.value ? b : a)
const label = (s: Step) => phrases[s][en.value ? 1 : 0]
const secure = trustedConnection(isTauri())
const offline = computed(() => app.usage?.offline !== false)
const active = computed(() => props.active && app.auth?.authenticated === true)
const config = shallowRef<Config>()
const showSettings = ref(false)
const confirm = ref<'exit' | 'reset' | 'abandon'>()
const themeIcon = computed(() => (app.theme === 'light' ? Sun : app.theme === 'dark' ? Moon : SunMoon))
const engineName = computed(() =>
  config.value
    ? config.value.provider === 'custom'
      ? l('自定义 API', 'Custom API')
      : names[config.value.provider]
    : l('本地指令', 'Local commands'),
)
const destination = computed(() =>
  config.value?.provider === 'custom'
    ? endpoint(config.value.baseUrl || '')
    : config.value
      ? providerEndpoint(config.value.provider)
      : '',
)
const failureText = computed(
  () =>
    ({
      offline: l('服务处于离线状态，未继续规划。', 'Offline mode blocked the request.'),
      invalid: l(
        '无法核实计划或服务配置。不会执行有缺漏的步骤。',
        'Invalid configuration or incomplete plan. No steps were run.',
      ),
      provider: l(
        '未收到有效的计划。请检查模型、连接和密钥。',
        'No valid plan returned. Check the model, connection and key.',
      ),
      busy: l('服务正在忙或已限流，请稍后重试。', 'Service busy or rate-limited. Try later.'),
      expired: l('规划超时，未自动重试。', 'Request timed out. No automatic retry.'),
    })[planFailure.value || 'provider'],
)
const currentMode = computed(() => config.value?.model || l('无需密钥', 'No key required'))
const choices = [
  {
    icon: Activity,
    theme: 'teal',
    label: ['综合质控', 'Run QC'],
    sub: ['读取比对文件，生成报告', 'Check an alignment'],
    text: ['做一次综合质控，再画图并出 PDF 报告', 'Run QC, show a chart and prepare a PDF'],
  },
  {
    icon: Archive,
    theme: 'blue',
    label: ['压缩与归档', 'Archive'],
    sub: ['仪器目录或 FASTQ', 'Instrument data or FASTQ'],
    text: ['我想压缩测序数据', 'How do I archive sequencing data?'],
  },
  {
    icon: ChartNoAxesCombined,
    theme: 'violet',
    label: ['看图表', 'Charts'],
    sub: ['查看覆盖与深度', 'Explore coverage and depth'],
    text: ['画一张深度分布图', 'Show a depth distribution chart'],
  },
  {
    icon: FileText,
    theme: 'amber',
    label: ['生成 PDF', 'Create PDF'],
    sub: ['先预览，再保存', 'Preview before saving'],
    text: ['生成 PDF 报告', 'Prepare a PDF report'],
  },
]
const starter: Step[] = ['overview', 'files', 'jobs']
type Action = ActionKind | 'run_qc'
type Block =
  | { n: number; tag: 'prompt'; text: string }
  | { n: number; tag: 'note'; topic: Topic }
  | { n: number; tag: 'advice'; goal: Goal; list: Step[]; via: string }
  | { n: number; tag: 'plan'; list: Step[]; via: string }
  | { n: number; tag: 'result'; kind: ResultKind; id?: string }
  | {
      n: number
      tag: 'task'
      kind: Action
      files: string[]
      refId?: string
      id?: string
      finished?: boolean
      busy?: boolean
      expired?: boolean
      remaining: Step[]
      via: string
    }
type Task = Extract<Block, { tag: 'task' }>
type Result = Extract<Block, { tag: 'result' }>
const items = ref<Block[]>([])
const hasChat = computed(() => items.value.length > 0)
const textbox = ref<HTMLTextAreaElement>()
const stream = ref<HTMLDivElement>()
const prompt = ref('')
const reviewing = ref<Step[]>()
const advising = ref<Goal>()
const planning = ref(false)
const planFailure = ref<'offline' | 'invalid' | 'provider' | 'busy' | 'expired'>()
const files = shallowRef<string[]>([])
const reference = ref<string>()
const report = ref<string>()
const waiting = computed(() => items.value.find((t): t is Task => t.tag === 'task' && !t.id && !t.expired))
const inProgress = computed(() => items.value.some((t) => t.tag === 'task' && t.id && !t.finished))
const lastTask = computed(() => [...items.value].reverse().find((t): t is Task => t.tag === 'task' && !!t.id))
const lastResult = computed(() => [...items.value].reverse().find((t): t is Result => t.tag === 'result'))
let sequence = 0
let epoch = 0
let controller: AbortController | undefined
let replacement: { steps: Step[]; via: string; id?: string } | undefined
let selectedAt = 0
let choiceOwner = 0
let latestTask = 0
const full = computed(() => items.value.length > 54)
const submitting = computed(() => !!waiting.value?.busy)
const disabled = computed(
  () => !active.value || submitting.value || planning.value || !!reviewing.value || full.value,
)
function mode() {
  void app.setTheme(app.theme === 'light' ? 'dark' : app.theme === 'dark' ? 'system' : 'light')
}
function focus() {
  textbox.value?.focus({ preventScroll: true })
}
function fit() {
  const field = textbox.value
  if (!field) return
  field.style.height = 'auto'
  field.style.height = Math.min(130, field.scrollHeight) + 'px'
}
function scroll(id?: number) {
  void nextTick(() => {
    const container = stream.value
    if (!container) return
    const el = id == null ? null : container.querySelector<HTMLElement>('[data-block="' + id + '"]')
    if (el) container.scrollTop += el.getBoundingClientRect().top - container.getBoundingClientRect().top - 22
    else container.scrollTop = container.scrollHeight
  })
}
function abandonApi() {
  controller?.abort()
  controller = undefined
  planning.value = false
  reviewing.value = undefined
  advising.value = undefined
  planFailure.value = undefined
}
function clearSession() {
  epoch++
  refresh?.abort()
  choiceOwner = 0
  abandonApi()
  config.value = undefined
  replacement = undefined
  confirm.value = undefined
  showSettings.value = false
  prompt.value = ''
  items.value = []
  files.value = []
  reference.value = undefined
  report.value = undefined
  selectedAt = 0
  latestTask = 0
}
function disconnect(reason: 'offline' | 'connection') {
  const shouldNotify = !!(config.value || reviewing.value)
  config.value = undefined
  abandonApi()
  if (shouldNotify && active.value) {
    app.toast(
      reason === 'offline'
        ? l(
            '服务已离线，临时密钥与待发请求已清除。',
            'Service offline. The key and pending request have been cleared.',
          )
        : l(
            '连接已断开，临时密钥与待发请求已清除。',
            'Disconnected. The key and pending request have been cleared.',
          ),
      'info',
    )
  }
}
let refresh: AbortController | undefined
async function checkNetwork() {
  refresh?.abort()
  const req = (refresh = new AbortController())
  const original = app.usage
  const id = epoch
  try {
    const usage = await api.get<UsageStatus>('/api/v1/usage-stats', req.signal)
    if (req.signal.aborted || !active.value || epoch !== id || app.usage !== original) return
    if (typeof usage?.offline === 'boolean') app.usage = usage
  } catch {
    /* The next provider request always checks the gate again. */
  }
}
onMounted(() => window.addEventListener('pagehide', clearSession))
onBeforeUnmount(() => {
  window.removeEventListener('pagehide', clearSession)
  clearSession()
})
watch(() => app.auth, clearSession, { flush: 'sync' })
watch(
  active,
  (value) => {
    if (!value) {
      refresh?.abort()
      abandonApi()
      config.value = undefined
      prompt.value = ''
      showSettings.value = false
      confirm.value = undefined
    }
  },
  { flush: 'sync' },
)
watch(
  offline,
  (v) => {
    if (v) disconnect('offline')
  },
  { flush: 'sync' },
)
watch(
  () => live.connected,
  (v) => {
    if (!v) {
      showSettings.value = false
      disconnect('connection')
    } else if (active.value) void checkNetwork()
  },
  { flush: 'sync' },
)
function catalogOffline() {
  disconnect('offline')
  void checkNetwork()
}
function openSettings() {
  if (active.value && live.connected && !submitting.value && !planning.value && !reviewing.value)
    showSettings.value = true
}
defineExpose({ openSettings })
function settings(next?: Config) {
  if (!active.value) return
  config.value = offline.value || !live.connected ? undefined : next
  showSettings.value = false
  abandonApi()
  void nextTick(focus)
}
function finish(which: 'exit' | 'reset') {
  if (which === 'exit') emit('exit')
  else {
    clearSession()
    void nextTick(() => {
      fit()
      focus()
    })
  }
}
function leave(which: 'exit' | 'reset') {
  if (!active.value || submitting.value) return
  if (
    inProgress.value ||
    waiting.value ||
    config.value ||
    prompt.value.trim() ||
    planning.value ||
    reviewing.value ||
    (which === 'reset' && hasChat.value)
  )
    confirm.value = which
  else finish(which)
}
function dismiss() {
  confirm.value = undefined
  replacement = undefined
}
function accept() {
  if (submitting.value) return
  const which = confirm.value
  const pending = replacement
  dismiss()
  if (which === 'abandon' && pending) {
    if (waiting.value) waiting.value.expired = true
    execute(pending.steps, pending.via, pending.id)
  } else if (which && which !== 'abandon') finish(which)
}
function newMessage(s: string) {
  items.value.push({ n: ++sequence, tag: 'prompt', text: s })
}
function note(topic: Topic) {
  items.value.push({ n: ++sequence, tag: 'note', topic })
  scroll()
}
function suggest(goal: Goal, list: Step[], via: string) {
  const n = ++sequence
  items.value.push({ n, tag: 'advice', goal, list, via })
  scroll(n)
}
function ask(what = prompt.value) {
  if (disabled.value || !what.trim()) return
  const local = what.trim()
  const secret = config.value?.apiKey
  const intent =
    secret && local.toLowerCase().includes(secret.toLowerCase())
      ? { topic: 'secret' as const, actions: undefined, goal: undefined }
      : interpret(local, {
          reads: !!files.value.length && lastTask.value?.kind === 'reads_zip',
          report: !!report.value,
          last: lastResult.value?.kind,
        })
  if (what === prompt.value) {
    prompt.value = ''
    void nextTick(fit)
  }
  if (
    intent.topic !== 'secret' &&
    intent.topic !== 'limits' &&
    intent.topic !== 'long' &&
    intent.topic !== 'setup'
  )
    newMessage(local)
  if (intent.goal) {
    const choices = nextSteps(intent.goal)
    if (!config.value || offline.value)
      suggest(intent.goal, choices.slice(0, 3), l('本地建议', 'Local guide'))
    else {
      advising.value = intent.goal
      reviewing.value = choices
      scroll()
    }
    return
  }
  if (!intent.actions) {
    note(intent.topic)
    if (intent.topic === 'cancel' && lastTask.value && !lastTask.value.finished) scroll(lastTask.value.n)
    return
  }
  if (!config.value || offline.value) execute(intent.actions, l('本地指令', 'Local commands'))
  else {
    reviewing.value = intent.actions
    scroll()
  }
}
function useLocal() {
  const steps = reviewing.value
  if (!steps || planning.value) return
  const goal = advising.value
  abandonApi()
  if (goal) suggest(goal, steps.slice(0, 3), l('本地建议', 'Local guide'))
  else execute(steps, l('本地指令', 'Local commands'))
}
async function plan() {
  const current = config.value
  const goal = advising.value
  const steps = reviewing.value
  if (!active.value || !current || !steps || planning.value || offline.value || !live.connected) return
  const id = epoch
  const ctrl = (controller = new AbortController())
  planning.value = true
  planFailure.value = undefined
  const timer = window.setTimeout(() => {
    if (controller !== ctrl) return
    controller = undefined
    planning.value = false
    planFailure.value = 'expired'
    ctrl.abort()
  }, 36000)
  try {
    const catalog = await api.get<Catalog>('/api/v1/assistant/providers', ctrl.signal)
    if (
      controller !== ctrl ||
      !live.connected ||
      !active.value ||
      config.value !== current ||
      ctrl.signal.aborted ||
      offline.value ||
      epoch !== id
    )
      return
    if (!catalogOk(catalog)) {
      planFailure.value = 'invalid'
      return
    }
    if (catalog.offline) {
      catalogOffline()
      return
    }
    const body = requestBody(current, steps, catalog, secure, goal)
    if (!body) {
      planFailure.value = 'invalid'
      return
    }
    const reply = await api.post<unknown>('/api/v1/assistant/plan', body, ctrl.signal)
    if (
      controller !== ctrl ||
      !live.connected ||
      !active.value ||
      config.value !== current ||
      ctrl.signal.aborted ||
      offline.value ||
      epoch !== id
    )
      return
    const actions = goal ? checkedSuggestions(reply, goal) : checkedPlan(reply, steps)
    if (!actions) {
      planFailure.value = 'invalid'
      return
    }
    reviewing.value = undefined
    advising.value = undefined
    const via = names[current.provider] + ' · ' + current.model
    if (goal) suggest(goal, actions, via)
    else execute(actions, via)
  } catch (e) {
    if (controller === ctrl && epoch === id && active.value) {
      if (e instanceof ApiError && e.status === 403) {
        catalogOffline()
        return
      }
      planFailure.value =
        e instanceof ApiError && [409, 429].includes(e.status)
          ? 'busy'
          : ctrl.signal.aborted
            ? 'expired'
            : 'provider'
    }
  } finally {
    window.clearTimeout(timer)
    if (controller === ctrl) {
      planning.value = false
      controller = undefined
    }
  }
}
function execute(steps: Step[], via: string, explicit?: string) {
  if (!active.value || !steps.length) return
  if (steps.some((k) => !isResult(k)) && waiting.value) {
    if (submitting.value) return
    replacement = { steps, via, id: explicit }
    confirm.value = 'abandon'
    return
  }
  if (steps.length > 1 || via.includes(' · '))
    items.value.push({ n: ++sequence, tag: 'plan', list: steps, via })
  const head = sequence + 1
  for (let i = 0; i < steps.length; i++) {
    const k = steps[i]
    if (isResult(k)) {
      const id = reportStep(k)
        ? explicit || report.value
        : k === 'jobs' && steps.length === 1
          ? explicit
          : undefined
      items.value.push({ n: ++sequence, tag: 'result', kind: k, id })
    } else {
      const n = ++sequence
      latestTask = n
      selectedAt = n
      choiceOwner = 0
      report.value = undefined
      items.value.push({
        n,
        tag: 'task',
        kind: k,
        files: files.value.slice(),
        refId: reference.value,
        remaining: steps.slice(i + 1),
        via,
      })
      break
    }
  }
  scroll(head)
}
function onRequest(s: Step, id?: string) {
  if (disabled.value || (id !== undefined && !actionId(id))) return
  if (id && reportStep(s)) {
    forget()
    report.value = id
  }
  newMessage(label(s))
  execute([s], l('本地操作', 'Local action'), id)
}
// Only an explicit choice in a card can change a follow-up. A late response
// for an older analysis is still displayed, but never becomes the new sample.
function forget() {
  choiceOwner = 0
  selectedAt = ++sequence
  report.value = undefined
}
function selected(item: Result, id: string) {
  if (!active.value || !items.value.includes(item) || !reportStep(item.kind)) return
  if (!id) {
    forget()
    choiceOwner = item.n
    return
  }
  if (!actionId(id) || choiceOwner !== item.n) return
  choiceOwner = 0
  report.value = id
}
// If a selection changes while a model reviews an explicit chart request,
// discard the pending request instead of silently switching reports.
watch(
  report,
  () => {
    if (!advising.value && reviewing.value?.some(reportStep)) {
      abandonApi()
      if (active.value)
        app.toast(
          l(
            '已切换质控记录，请为当前记录重新发出指令。',
            'The selected report changed. Please request the current report again.',
          ),
          'info',
        )
    }
  },
  { flush: 'sync' },
)
function setBusy(item: Task, isBusy: boolean) {
  if (waiting.value === item) item.busy = isBusy
}
function context(item: Task, ids: string[], refId?: string) {
  if (
    !active.value ||
    waiting.value !== item ||
    !ids.every(actionId) ||
    (refId !== undefined && !actionId(refId))
  )
    return
  // Selecting a different source invalidates any previously selected report.
  if ((report.value || choiceOwner) && (reference.value !== refId || files.value.join(',') !== ids.join(',')))
    forget()
  files.value = ids.slice()
  reference.value = refId
}
function submitted(item: Task, id: string) {
  if (!active.value || waiting.value !== item || !actionId(id)) return
  item.busy = false
  item.id = id
  scroll(item.n)
}
function settled(item: Task, ok: boolean, output?: string) {
  if (!active.value || !items.value.includes(item) || item.finished || !item.id) return
  item.finished = true
  if (!ok) return
  const isCurrent = latestTask === item.n
  const isWorkflow = item.kind === 'run_qc'
  if (isCurrent && item.kind === 'reads_cram') {
    if (!output || !actionId(output)) {
      files.value = []
      reference.value = undefined
      note('missingOutput')
      return
    }
    files.value = [output]
  }
  if (isWorkflow && isCurrent && selectedAt <= item.n) report.value = item.id
  const more = item.remaining.slice()
  if (isWorkflow && !more.some(reportStep)) more.unshift('qc_report')
  if (!more.length || !isCurrent || (isWorkflow && selectedAt > item.n)) return

  if (more.some(reportStep) && !isWorkflow && !more.includes('run_qc')) {
    note('quality')
    return
  }
  execute(more, item.via, isWorkflow ? item.id : undefined)
}
function enter(e: KeyboardEvent) {
  if (e.isComposing || e.keyCode === 229 || e.shiftKey) return
  if (e.key === 'Enter') {
    e.preventDefault()
    ask()
  }
}
</script>

<template>
  <main class="autopilot" data-test="assistant-workspace">
    <header class="bar">
      <button
        type="button"
        class="flat back"
        data-test="assistant-exit"
        :disabled="submitting"
        @click="leave('exit')"
        :aria-label="l('返回手动模式', 'Back to manual mode')"
      >
        <ArrowLeft :size="18" /><span>{{ l('手动模式', 'Manual mode') }}</span>
      </button>
      <span class="divider"></span>
      <div id="assistant-heading" role="heading" aria-level="1" tabindex="-1" class="heading">
        <Sparkles :size="17" /><span>{{ l('AI 全自动接管模式', 'AI autopilot') }}</span>
      </div>
      <span class="spacer" />
      <button
        class="flat detail"
        data-test="assistant-settings"
        type="button"
        :disabled="!!reviewing || planning || submitting || !live.connected"
        @click="openSettings"
      >
        <Settings2 :size="16" />{{ l('设置自己的 API', 'Set up API') }}
      </button>
      <button
        type="button"
        class="flat icon moderate"
        :title="l('浅色、深色或跟随系统', 'Switch theme')"
        :aria-label="l('切换主题', 'Switch theme')"
        @click="mode"
      >
        <component :is="themeIcon" :size="18" />
      </button>
      <button
        type="button"
        class="flat icon moderate"
        :title="l('English', '中文')"
        :aria-label="l('English', '中文')"
        @click="app.toggleLang()"
      >
        <Languages :size="18" />
      </button>
      <button
        type="button"
        class="flat icon new"
        data-test="assistant-new"
        :disabled="submitting"
        :title="l('新建对话', 'New chat')"
        :aria-label="l('新建对话', 'New chat')"
        @click="leave('reset')"
      >
        <MessageSquarePlus :size="18" />
      </button>
    </header>
    <div v-if="!live.connected" class="lost" role="status">
      {{
        l(
          '本地服务连接中断，任务状态可能已变化。',
          'Local service disconnected. Task status may have changed.',
        )
      }}
    </div>
    <div ref="stream" class="stream" :class="{ fresh: !hasChat }" data-test="assistant-stream">
      <section v-if="!hasChat" class="intro" aria-labelledby="question">
        <AssistantOrb class="assistant-mark" />
        <p class="signature" lang="en">GenomeDock</p>
        <h1 id="question">{{ l('想先看看什么？', 'Where should we start?') }}</h1>
        <p class="sub">
          {{
            l(
              '告诉我你想做什么。我会在本地处理数据，把结果放在这里。',
              'Tell me what you need. Your data stays local and results appear here.',
            )
          }}
        </p>
        <div class="suggestions">
          <button
            v-for="(c, i) in choices"
            :key="c.theme"
            :class="c.theme"
            type="button"
            :disabled="disabled"
            :data-test="'assistant-choice-' + i"
            @click="ask(c.text[en ? 1 : 0])"
          >
            <span class="tile-icon"><component :is="c.icon" :size="20" :stroke-width="1.8" /></span>
            <span class="tile-text"
              ><b>{{ c.label[en ? 1 : 0] }}</b
              ><small>{{ c.sub[en ? 1 : 0] }}</small></span
            >
            <ArrowRight :size="15" class="go" />
          </button>
        </div>
        <div class="starter">
          <button
            type="button"
            class="flat"
            data-test="assistant-suggest"
            :disabled="disabled"
            @click="ask(titles.first_steps[en ? 1 : 0])"
          >
            <Sparkles :size="15" />{{ l('帮我选下一步', 'Suggest a step') }}
          </button>
          <button
            v-for="(s, i) in starter"
            :key="s"
            type="button"
            class="flat"
            :disabled="disabled"
            @click="ask(label(s))"
          >
            <component :is="[Box, FolderOpen, ListChecks][i]" :size="15" />{{ label(s) }}
          </button>
        </div>
      </section>
      <div v-else class="thread">
        <article v-for="item in items" :key="item.n" :data-block="item.n" :class="['block', item.tag]">
          <p v-if="item.tag === 'prompt'" class="bubble" dir="auto">{{ item.text }}</p>
          <template v-else-if="item.tag === 'note'">
            <div class="speaker"><Sparkles :size="16" /> GenomeDock</div>
            <p class="explain">{{ replies[item.topic].text[en ? 1 : 0] }}</p>
            <div class="actions">
              <button
                v-if="['setup', 'secret', 'privacy'].includes(item.topic)"
                class="chip"
                type="button"
                data-test="assistant-inline-setup"
                :disabled="disabled || !live.connected"
                @click="openSettings"
              >
                <Settings2 :size="14" />{{ l('设置自己的 API', 'Set up API') }}
              </button>
              <button
                v-for="s in replies[item.topic].examples"
                :key="s"
                class="chip"
                type="button"
                :disabled="disabled"
                @click="ask(label(s))"
              >
                {{ label(s) }}<ArrowRight :size="13" />
              </button>
            </div>
          </template>
          <section v-else-if="item.tag === 'advice'" class="guide" data-test="assistant-guide">
            <div class="speaker"><Sparkles :size="16" />{{ item.via }}</div>
            <h2>{{ titles[item.goal][en ? 1 : 0] }}</h2>
            <p>
              {{
                l(
                  '以下是可选的起点，还没有读取文件或启动任务。选一步在本机继续。',
                  'Choose a starting point to continue locally. No files were read and no jobs were started.',
                )
              }}
            </p>
            <button
              v-for="(s, i) in item.list"
              :key="s"
              type="button"
              class="idea"
              :disabled="disabled"
              @click="onRequest(s)"
              :data-test="'assistant-suggest-' + s"
            >
              <strong>0{{ i + 1 }}</strong
              ><span
                ><b>{{ label(s) }}</b
                ><small>{{ hints[s][en ? 1 : 0] }}</small></span
              ><ArrowRight :size="16" />
            </button>
          </section>
          <div v-else-if="item.tag === 'plan'" class="plan-line">
            <b><Sparkles :size="14" />{{ item.via }}</b>
            <span v-for="(s, i) in item.list" :key="s"><ArrowRight v-if="i" :size="13" />{{ label(s) }}</span>
          </div>
          <AssistantResults
            v-else-if="item.tag === 'result'"
            :active="active"
            :kind="item.kind"
            :job-id="item.id"
            @inspect="onRequest('jobs', $event)"
            @request="onRequest"
            @selected="selected(item, $event)"
          />
          <template v-else-if="item.tag === 'task'">
            <div class="speaker"><Sparkles :size="16" />{{ label(item.kind) }}</div>
            <p v-if="item.expired" class="small muted">
              {{
                l(
                  '已关闭该表单。若曾提交，请先核对任务中心。',
                  'Form closed. Check the job center before resubmitting.',
                )
              }}
            </p>
            <TaskReceipt
              v-else-if="item.id"
              :kind="item.kind"
              :active="active"
              :id="item.id"
              @settled="(pass, id) => settled(item, pass, id)"
              @detail="onRequest(item.kind === 'run_qc' ? 'qc_report' : 'jobs', $event)"
            />
            <QcAction
              v-else-if="item.kind === 'run_qc'"
              :active="active"
              :file-ids="item.files"
              :reference-id="item.refId"
              @busy="setBusy(item, $event)"
              @context="(ids, refId) => context(item, ids, refId)"
              @submitted="submitted(item, $event)"
            />
            <AssistantAction
              v-else
              :active="active"
              :kind="item.kind"
              :file-ids="item.files"
              :reference-id="item.refId"
              @busy="setBusy(item, $event)"
              @context="(ids, refId) => context(item, ids, refId)"
              @submitted="submitted(item, $event)"
            />
          </template>
        </article>
        <section v-if="reviewing" class="review" data-test="assistant-review">
          <h2><ShieldCheck :size="19" /> {{ l('发送前核对', 'Review before sending') }}</h2>
          <p>
            {{ l('目标', 'Destination') }} · <b>{{ engineName }} / {{ currentMode }}</b>
          </p>
          <code class="dest">{{ destination }}</code>
          <p v-if="advising">
            {{
              l(
                '模型会从这些候选项里推荐一至三项。你可以再选择要做的事。',
                'The model suggests up to three of these options. You choose what to do.',
              )
            }}
          </p>
          <div class="codes">
            <code v-if="advising">{{ advising }}</code>
            <code v-for="s in reviewing" :key="s">{{ s }}</code>
          </div>
          <p>
            {{
              l(
                '只发送操作标签、固定提示和模型配置。密钥只用于所选服务的身份验证，原话和数据留在本地。',
                'Only these labels, fixed planning instructions and model settings go to the endpoint. A cloud key authenticates that provider only. Your message and data stay local.',
              )
            }}
          </p>
          <p v-if="reviewing.length === 1">
            {{
              l(
                '这一步也可直接在本地完成。模型复核标签可能产生费用。',
                'You can run this step locally. Using a model to check the label may cost money.',
              )
            }}
          </p>
          <p v-if="planFailure" class="notice warn" role="alert">{{ failureText }}</p>
          <div class="actions">
            <button
              type="button"
              class="btn primary"
              :disabled="!live.connected || planning || offline"
              data-test="assistant-send-model"
              @click="plan()"
            >
              <LoaderCircle v-if="planning" class="spin" :size="15" />{{
                planning ? l('正在规划', 'Planning') : l('发送这些标签', 'Send labels')
              }}
            </button>
            <button
              type="button"
              class="btn"
              :disabled="planning"
              data-test="assistant-use-local"
              @click="useLocal"
            >
              {{ l('本次用本地指令', 'Use local commands') }}
            </button>
            <button type="button" class="btn ghost" data-test="assistant-abort" @click="abandonApi">
              <Square :size="13" />{{ l('取消', 'Cancel') }}
            </button>
          </div>
        </section>
        <div v-if="full" class="notice warn">
          {{ l('本次对话已满。新建对话后再继续。', 'This chat is full. Start a new chat to continue.') }}
        </div>
      </div>
    </div>
    <div class="dock">
      <div v-if="hasChat && (report || waiting || inProgress)" class="breadcrumb">
        <button v-if="waiting" type="button" @click="scroll(waiting.n)">
          <Activity :size="14" />{{
            submitting
              ? l('正在核实提交，请稍候', 'Confirming submission…')
              : l('有一步待确认', 'Awaiting confirmation')
          }}
        </button>
        <button
          v-else-if="inProgress"
          type="button"
          @click="scroll(items.find((t) => t.tag === 'task' && t.id && !t.finished)?.n)"
        >
          <LoaderCircle class="spin" :size="14" />{{ l('查看运行进度', 'Running jobs') }}
        </button>
        <button v-if="report" type="button" data-test="assistant-forget" @click="forget">
          {{ l('当前质控', 'Selected QC') }} · {{ report.slice(0, 8) }}
          <X :size="13" :aria-label="l('取消关联', 'Unlink')" />
        </button>
      </div>
      <div class="composer">
        <textarea
          ref="textbox"
          v-model="prompt"
          rows="1"
          :disabled="disabled"
          :maxlength="maxPrompt"
          spellcheck="false"
          autocomplete="off"
          autocorrect="off"
          autocapitalize="off"
          data-test="assistant-input"
          :aria-label="l('给 GenomeDock 的指令', 'Message GenomeDock')"
          :placeholder="
            hasChat
              ? l('继续提问，或告诉我下一步…', 'Ask a follow-up or give another command…')
              : l(
                  '比如，做一次质控，画图并出 PDF…',
                  'Try “Run QC, chart the depth distribution and prepare a PDF”…',
                )
          "
          @keydown="enter"
          @input="fit"
        ></textarea>
        <div class="controls">
          <button
            class="engine"
            type="button"
            data-test="assistant-engine"
            :disabled="!!reviewing || planning || submitting || !live.connected"
            @click="openSettings"
          >
            <i :class="{ model: config }"></i><span>{{ engineName }}</span
            ><ChevronDown :size="14" />
          </button>
          <button
            type="button"
            class="flat icon"
            :disabled="disabled"
            :title="l('查看能做的事', 'Show supported tasks')"
            :aria-label="l('查看能做的事', 'Show supported tasks')"
            @click="ask(l('你能做什么？', 'What can you do?'))"
          >
            <CircleHelp :size="17" />
          </button>
          <span class="spacer" />
          <span class="count" v-if="prompt.length > 400">{{ prompt.length }} / {{ maxPrompt }}</span>
          <span v-else class="kbd">{{ l('回车发送', 'Enter to send') }}</span>
          <button
            type="button"
            class="submit"
            :aria-label="l('发送指令', 'Send message')"
            data-test="assistant-send"
            @click="ask()"
            :disabled="disabled || !prompt.trim()"
          >
            <ArrowUp :size="19" :stroke-width="2.3" />
          </button>
        </div>
      </div>
      <div class="footnote">
        <LockKeyhole :size="12" />{{
          l('数据留在本地，退出即清除对话。', 'Local data. Chat clears on exit.')
        }}
      </div>
    </div>
    <ModelSettings
      v-if="showSettings"
      :current="config"
      :offline="offline"
      :secure="secure"
      @offline="catalogOffline"
      @apply="settings"
      @close="showSettings = false"
    />
    <Modal
      v-if="confirm"
      :width="465"
      :title="
        confirm === 'abandon' ? l('切换操作？', 'Switch action?') : l('清除本次对话？', 'Clear this chat?')
      "
      @close="dismiss"
    >
      <p>
        {{
          confirm === 'abandon'
            ? l(
                '将收起尚未确认的表单，请先核实它是否已经提交。',
                'The previous form will close. Check whether it has already been submitted first.',
              )
            : l(
                '消息、临时密钥和未提交的选择会清除。已提交的任务会继续，可在任务中心查看。',
                'Messages, the temporary key and unsubmitted choices will clear. Submitted work continues in the job center.',
              )
        }}
      </p>
      <template #footer>
        <button type="button" class="btn" @click="dismiss">{{ l('返回', 'Back') }}</button>
        <button type="button" class="btn primary" data-test="assistant-confirm-leave" @click="accept">
          {{ confirm === 'abandon' ? l('切换操作', 'Switch') : l('清除并继续', 'Clear and continue') }}
        </button>
      </template>
    </Modal>
  </main>
</template>

<style scoped>
.autopilot {
  --glow: color-mix(in srgb, var(--primary) 8%, transparent);
  --lilac: color-mix(in srgb, var(--violet) 7%, transparent);
  --page: color-mix(in srgb, var(--card) 57%, var(--bg));
  --soft: color-mix(in srgb, var(--card) 90%, transparent);
  --line: color-mix(in srgb, var(--border) 78%, transparent);
  display: flex;
  flex-direction: column;
  isolation: isolate;
  position: relative;
  min-width: 0;
  height: 100%;
  overflow: hidden;
  background:
    radial-gradient(ellipse 46% 51% at 58% 15%, var(--lilac), transparent),
    radial-gradient(ellipse 54% 58% at 29% 14%, var(--glow), transparent), var(--page);
  font-size: 15px;
}
.autopilot:before {
  content: '';
  position: absolute;
  inset: 0;
  pointer-events: none;
  z-index: -1;
  background-image: radial-gradient(var(--border-strong) 0.75px, transparent 0.9px);
  background-size: 19px 19px;
  mask-image: radial-gradient(ellipse 55% 60% at 50% 18%, black, transparent);
  opacity: 0.59;
}
.bar,
.heading,
.flat,
.controls,
.engine,
.actions,
.starter,
.footnote,
.speaker,
.chip,
.review h2,
.plan-line,
.codes,
.breadcrumb,
.breadcrumb button {
  display: flex;
  align-items: center;
  gap: 8px;
}
.bar {
  padding: 18px clamp(16px, 3vw, 48px);
  gap: 10px;
  flex: none;
  min-width: 0;
}
button {
  font: inherit;
  cursor: pointer;
  color: var(--text);
  border: 0;
  background: transparent;
}
button:disabled {
  cursor: default;
  opacity: 0.56;
}
button svg {
  flex: none;
}
.flat,
.icon,
.chip,
.engine,
.breadcrumb button {
  white-space: nowrap;
  border-radius: 12px;
  color: var(--text-2);
  padding: 0 12px;
  height: 36px;
  font-size: 14px;
  transition:
    background 0.18s,
    color 0.18s;
}
.icon {
  width: 36px;
  padding: 0;
  justify-content: center;
}
.icon.new,
.back,
.detail {
  background: var(--soft);
  border: 1px solid var(--line);
  box-shadow: var(--shadow);
}
.back {
  font-weight: 600;
}
.divider {
  height: 16px;
  border-left: 1px solid var(--border-strong);
  margin-inline: 8px;
}
.heading {
  font-size: 15px;
  font-weight: 650;
  letter-spacing: 0.1px;
}
.heading:focus {
  outline: none;
}
.heading svg {
  color: var(--violet);
}
.flat:hover:not(:disabled),
.chip:hover:not(:disabled),
.engine:hover:not(:disabled),
.breadcrumb button:hover:not(:disabled) {
  color: var(--primary);
  background: var(--primary-soft);
}
.lost {
  color: var(--warning);
  background: var(--warning-soft);
  padding: 6px 12px;
  text-align: center;
  font-size: 13px;
}
.stream {
  min-width: 0;
  min-height: 0;
  overflow-y: auto;
  overflow-x: hidden;
  overscroll-behavior: contain;
  flex: 1;
  scroll-padding: 20px;
  scrollbar-width: thin;
  scrollbar-color: var(--border-strong) transparent;
}
.stream.fresh {
  display: flex;
  flex-direction: column;
}
.intro,
.thread,
.dock {
  box-sizing: border-box;
  width: min(100% - 40px, 812px);
  margin-inline: auto;
}
.intro {
  text-align: center;
  padding: 8px 0 22px;
  margin-block: auto;
}
.assistant-mark {
  width: clamp(94px, 15vh, 147px);
  margin: 0 auto 3px;
}
.signature {
  font-size: 13px;
  letter-spacing: 0.18em;
  font-weight: 700;
  color: var(--primary);
  margin: 0 0 9px;
}
.intro h1 {
  margin: 0;
  color: var(--text);
  font-size: clamp(29px, 3.1vw, 43px);
  letter-spacing: -0.04em;
  line-height: 1.28;
  font-weight: 700;
}
.sub {
  font-size: 15px;
  color: var(--text-2);
  line-height: 1.65;
  margin: 14px auto 32px;
}
.suggestions {
  display: grid;
  grid-template-columns: repeat(4, minmax(0, 1fr));
  gap: 12px;
}
.suggestions button {
  text-align: left;
  position: relative;
  padding: 17px 16px 16px;
  border-radius: 18px;
  background: var(--soft);
  border: 1px solid var(--line);
  box-shadow: var(--shadow);
  transition:
    transform 0.2s ease,
    box-shadow 0.2s,
    border-color 0.2s;
}
.suggestions button:hover:not(:disabled) {
  transform: translateY(-4px);
  box-shadow: 0 12px 38px #26386312;
  border-color: color-mix(in srgb, var(--accent) 60%, var(--border));
}
.teal {
  --accent: var(--success);
  --tint: var(--success-soft);
}
.blue {
  --accent: var(--primary);
  --tint: var(--primary-soft);
}
.violet {
  --accent: var(--violet);
  --tint: var(--violet-soft);
}
.amber {
  --accent: var(--warning);
  --tint: var(--warning-soft);
}
.tile-icon {
  display: grid;
  place-items: center;
  color: var(--accent);
  background: var(--tint);
  width: 36px;
  height: 36px;
  border-radius: 12px;
  margin-bottom: 18px;
}
.tile-text {
  display: flex;
  flex-direction: column;
  gap: 5px;
}
.tile-text b {
  font-size: 15px;
  font-weight: 650;
}
.tile-text small {
  font-size: 12px;
  line-height: 1.5;
  color: var(--text-2);
}
.go {
  position: absolute;
  top: 20px;
  right: 16px;
  color: var(--text-3);
  transform: rotate(-42deg);
  transition: transform 0.22s;
}
.suggestions button:hover .go {
  color: var(--accent);
  transform: rotate(0);
}
.starter {
  justify-content: center;
  gap: 12px;
  margin-top: 21px;
  flex-wrap: wrap;
}
.starter button {
  font-size: 13px;
}
.thread {
  padding: 18px 8px 46px;
  display: grid;
  grid-template-columns: minmax(0, 1fr);
  gap: 19px;
}
.block {
  min-width: 0;
  overflow-wrap: anywhere;
}
.block.task,
.block.result {
  max-width: 100%;
}
.bubble {
  width: fit-content;
  max-width: min(87%, 620px);
  background: linear-gradient(
    120deg,
    var(--primary-soft),
    color-mix(in srgb, var(--violet-soft) 64%, var(--primary-soft))
  );
  color: var(--text);
  border-radius: 20px 20px 4px 20px;
  white-space: pre-wrap;
  padding: 12px 17px;
  margin: 7px 0 0 auto;
  line-height: 1.65;
}
.speaker {
  color: var(--primary);
  font-size: 14px;
  font-weight: 650;
  gap: 8px;
  margin: 0 0 9px 1px;
}
.explain {
  margin: 0;
  line-height: 1.78;
  font-size: 15px;
}
.actions,
.codes,
.plan-line {
  gap: 8px;
  flex-wrap: wrap;
}
.actions:not(:empty) {
  margin-top: 14px;
}
.chip {
  font-size: 13px;
  border: 1px solid var(--border);
  background: var(--card);
  white-space: normal;
  height: auto;
  min-height: 34px;
  padding: 6px 11px;
}
.plan-line {
  padding: 4px;
  color: var(--text-2);
  font-size: 13px;
  line-height: 1.65;
}
.plan-line b,
.plan-line span {
  display: inline-flex;
  align-items: center;
  gap: 6px;
}
.plan-line b {
  color: var(--violet);
  margin-right: 6px;
  word-break: break-all;
}
.dock {
  flex: none;
  padding-top: 10px;
  padding-bottom: env(safe-area-inset-bottom);
}
.composer {
  display: flex;
  flex-direction: column;
  gap: 13px;
  min-width: 0;
  padding: 16px 16px 12px;
  background: var(--card);
  border: 1px solid var(--border-strong);
  box-shadow:
    0 5px 30px #1736710b,
    0 1px 3px #0e244408;
  border-radius: 23px;
  transition:
    box-shadow 0.2s,
    border-color 0.2s;
}
.composer:focus-within {
  border-color: color-mix(in srgb, var(--primary) 60%, var(--border-strong));
  box-shadow:
    0 0 0 4px var(--glow),
    0 8px 28px #3861bf14;
}
.composer textarea {
  font: inherit;
  width: 100%;
  line-height: 1.58;
  min-height: 32px;
  resize: none;
  border: 0;
  outline: 0;
  padding: 3px 2px;
  color: var(--text);
  background: transparent;
}
.composer textarea::placeholder {
  color: var(--text-3);
  opacity: 1;
}
.engine {
  font-size: 13px;
  gap: 7px;
  background: var(--card-2);
  height: 33px;
  border-radius: 10px;
  min-width: 0;
  border: 1px solid var(--line);
}
.engine i {
  width: 7px;
  height: 7px;
  flex: none;
  border-radius: 50%;
  background: var(--success);
  box-shadow: 0 0 0 3px var(--success-soft);
}
.engine i.model {
  background: var(--violet);
  box-shadow: 0 0 0 3px var(--violet-soft);
}
.submit {
  height: 36px;
  width: 36px;
  flex: none;
  border-radius: 12px;
  display: grid;
  place-items: center;
  color: white;
  background: linear-gradient(138deg, #2868ed, #6851d4);
  box-shadow: 0 2px 8px #245ddd21;
}
.submit:disabled {
  background: var(--primary-soft);
  color: var(--primary);
  opacity: 1;
  box-shadow: none;
}
.footnote,
.kbd,
.count {
  font-size: 12px;
  color: var(--text-2);
}
.footnote {
  justify-content: center;
  margin: 15px 0 20px;
  line-height: 1.5;
  gap: 6px;
}
.footnote svg {
  flex: none;
}
.breadcrumb {
  position: relative;
  margin-bottom: 6px;
  flex-wrap: wrap;
}
.breadcrumb button {
  height: 28px;
  font-size: 12px;
  padding: 0 8px;
}
.guide h2 {
  font-size: 18px;
  margin: 0;
}
.guide p {
  font-size: 14px;
  line-height: 1.6;
  color: var(--text-2);
  margin: 7px 0 14px;
}
.idea {
  display: flex;
  gap: 14px;
  align-items: center;
  text-align: left;
  width: 100%;
  background: var(--card);
  border: 1px solid var(--line);
  border-radius: 16px;
  margin-top: 8px;
  padding: 16px;
  color: var(--text);
  box-shadow: var(--shadow);
}
.idea strong {
  font: 600 13px var(--mono);
  color: var(--primary);
  background: var(--primary-soft);
  border-radius: 50%;
  width: 35px;
  height: 35px;
  display: grid;
  place-items: center;
  flex: none;
}
.idea span {
  display: grid;
  gap: 5px;
  min-width: 0;
  flex: 1;
  line-height: 1.55;
  overflow-wrap: anywhere;
  white-space: normal;
}
.idea small {
  font-size: 13px;
  color: var(--text-2);
}
.idea b {
  font-size: 15px;
}
.idea svg {
  color: var(--primary);
  flex: none;
}
.idea:hover:not(:disabled) {
  border-color: var(--primary);
  background: color-mix(in srgb, var(--card) 73%, var(--primary-soft));
}
.review {
  background: var(--card);
  padding: 18px 20px;
  border-radius: 18px;
  border: 1px solid var(--border);
  overflow-wrap: anywhere;
}
.review h2 {
  font-size: 16px;
  margin: 0;
}
.review p {
  font-size: 14px;
  color: var(--text-2);
  line-height: 1.6;
  margin: 9px 0;
}
.review code {
  font: 13px var(--mono);
  background: var(--primary-soft);
  color: var(--primary);
  padding: 4px 6px;
  border-radius: 6px;
}
.review .dest {
  background: none;
  color: var(--text);
  padding: 0;
  display: block;
  margin-bottom: 12px;
}
.spin {
  animation: spin 1.5s linear infinite;
}
@keyframes spin {
  to {
    transform: rotate(360deg);
  }
}
@media (max-width: 760px) {
  .bar {
    gap: 6px;
    padding: 12px 15px;
  }
  .bar .divider,
  .bar .moderate {
    display: none;
  }
  .heading {
    margin-left: 4px;
    font-size: 14px;
  }
  .suggestions {
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 9px;
  }
  .suggestions button {
    display: flex;
    align-items: center;
    padding: 14px 12px;
    gap: 10px;
    border-radius: 15px;
  }
  .tile-icon {
    margin: 0;
    flex: none;
  }
  .go {
    display: none;
  }
  .sub {
    margin: 9px auto 23px;
    font-size: 14px;
  }
  .starter {
    gap: 2px;
    margin-top: 14px;
  }
  .intro,
  .thread,
  .dock {
    width: calc(100% - 28px);
  }
  .thread {
    padding-inline: 0;
  }
}
@media (max-width: 540px) {
  .bar {
    padding: 10px 12px;
  }
  .back {
    width: 36px;
    justify-content: center;
    padding: 0;
  }
  .back span,
  .heading svg,
  .kbd,
  .tile-text small {
    display: none;
  }
  .detail {
    font-size: 12px;
    padding: 0 9px;
    gap: 5px;
  }
  .heading {
    font-size: 13px;
    line-height: 1.25;
    min-width: 0;
  }
  .assistant-mark {
    width: 110px;
  }
  .intro {
    padding-bottom: 6px;
  }
  .intro h1 {
    font-size: 29px;
  }
  .sub {
    max-width: 320px;
    font-size: 13px;
    line-height: 1.65;
  }
  .suggestions button {
    padding: 13px 11px;
    gap: 9px;
  }
  .tile-icon {
    width: 30px;
    height: 30px;
    border-radius: 9px;
  }
  .tile-icon svg {
    width: 17px;
  }
  .tile-text b {
    font-size: 14px;
  }
  .starter button {
    padding-inline: 7px;
    gap: 4px;
    font-size: 12px;
  }
  .composer {
    padding: 10px;
    gap: 5px;
    border-radius: 18px;
  }
  .composer textarea {
    font-size: 16px;
  }
  .footnote {
    font-size: 11px;
    margin: 10px 0 12px;
    text-align: center;
  }
  .review {
    padding: 14px;
  }
  .review .btn {
    height: auto;
    white-space: normal;
    min-height: 34px;
  }
  .engine {
    max-width: 60%;
    padding: 0 8px;
  }
  .engine span {
    overflow: hidden;
    text-overflow: ellipsis;
  }
}
@media (max-width: 380px) {
  .bar {
    padding-inline: 8px;
    gap: 4px;
  }
  .detail svg {
    display: none;
  }
  .heading {
    font-size: 12px;
  }
  .starter {
    gap: 0;
  }
  .starter button {
    padding-inline: 4px;
  }
  .suggestions button {
    padding: 12px 8px;
    gap: 6px;
  }
  .tile-icon {
    width: 26px;
    height: 26px;
  }
  .tile-text b {
    letter-spacing: -0.2px;
  }
  .tile-text {
    overflow-wrap: anywhere;
  }
  .composer textarea::placeholder {
    font-size: 13px;
  }
  .tile-text b {
    font-size: 13px;
  }
}
@media (max-height: 770px) {
  .assistant-mark {
    width: 87px;
  }
  .signature {
    display: none;
  }
  .intro h1 {
    font-size: 30px;
  }
  .sub {
    margin: 6px auto 17px;
  }
  .starter {
    margin-top: 9px;
  }
  .tile-icon {
    margin-bottom: 7px;
  }
  .footnote {
    margin: 10px 0 12px;
  }
}
@media (max-height: 510px) {
  .footnote {
    display: none;
  }
  .dock {
    padding-bottom: 7px;
  }
  .bar {
    padding-block: 6px;
  }
  .composer {
    gap: 1px;
    padding-block: 5px;
  }
  .composer textarea {
    max-height: 56px;
  }
}
@media (prefers-reduced-motion: reduce) {
  .spin {
    animation: none;
  }
  .suggestions button,
  .go {
    transition: none;
  }
  .suggestions button:hover:not(:disabled) {
    transform: none;
  }
}
</style>
