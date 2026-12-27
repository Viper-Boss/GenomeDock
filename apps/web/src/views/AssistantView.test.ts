// SPDX-License-Identifier: AGPL-3.0-only
import { createPinia } from 'pinia'
import { mount, flushPromises, enableAutoUnmount } from '@vue/test-utils'
import { nextTick, defineComponent, h } from 'vue'
import { it, expect, vi, beforeEach, afterEach } from 'vitest'
import { useLive } from '../stores/live'
import { useApp } from '../stores/app'
import { i18n } from '../i18n'
import { ApiError } from '../api/client'
import type { UsageStatus } from '../api/types'
import AssistantView from './AssistantView.vue'

const api = vi.hoisted(() => ({ get: vi.fn(), post: vi.fn() }))
vi.mock('../api/client', async (importOriginal) => {
  const original = await importOriginal<typeof import('../api/client')>()
  return { ...original, api }
})
const Catalog = {
  offline: false,
  custom_available: true,
  providers: [
    {
      id: 'openai',
      models: ['gpt-5.4-mini'],
      requires_key: true,
      endpoint: 'https://api.openai.com/v1/responses',
    },
    {
      id: 'deepseek',
      models: ['deepseek-flash'],
      requires_key: true,
      endpoint: 'https://api.deepseek.com/chat/completions',
    },
    { id: 'ollama', models: ['qwen3:4b'], requires_key: false, endpoint: 'http://127.0.0.1:11434/api/chat' },
  ],
}
const mock = (name: string) =>
  defineComponent({
    name,
    props: ['active', 'fileIds', 'referenceId', 'kind', 'jobId', 'id'],
    emits: ['submitted', 'settled', 'busy', 'context', 'request', 'selected', 'detail', 'inspect'],
    setup(props) {
      return () => h('div', { class: name, 'data-id': props.jobId || props.id || 'none' }, props.kind)
    },
  })
const qc = mock('qc-card'),
  action = mock('action-card'),
  receipt = mock('receipt-card'),
  results = mock('results-card')
const original = i18n.global.locale.value
const by = (key: string) => '[data-test=assistant-' + key + ']'
function setup() {
  const pinia = createPinia()
  const app = useApp(pinia)
  app.auth = { authenticated: true, mode: 'server', setup_required: false }
  app.usage = { offline: false } as UsageStatus
  const live = useLive(pinia)
  const w = mount(AssistantView, {
    props: { active: true },
    global: {
      plugins: [pinia, i18n],
      stubs: { QcAction: qc, TaskReceipt: receipt, AssistantAction: action, AssistantResults: results },
    },
  })
  async function ask(text: string) {
    await w.get(by('input')).setValue(text)
    await w.get(by('input')).trigger('keydown', { key: 'Enter' })
    await flushPromises()
  }
  async function configure() {
    await w.get(by('settings')).trigger('click')
    await flushPromises()
    await w.get('[value=custom]').setValue()
    await w.get(by('base')).setValue('https://api.example.org/v1')
    await w.get(by('model-name')).setValue('testing/project')
    await w.get(by('key')).setValue('temporary-session-key')
    await w.get(by('model-apply')).trigger('click')
    await flushPromises()
    expect(w.get(by('engine')).text()).toContain('自定义 API')
    expect(w.html()).not.toContain('temporary-session-key')
  }
  const getReport = () => (w.find(by('forget')).exists() ? w.get(by('forget')).text() : '')
  return { w, app, live, ask, configure, getReport }
}
enableAutoUnmount(afterEach)
beforeEach(() => {
  i18n.global.locale.value = 'zh-CN'
  api.post.mockReset()
  api.get.mockReset().mockResolvedValue(Catalog)
})
afterEach(() => {
  i18n.global.locale.value = original
})
it('asks for advice with only a fixed goal and does not execute any returned suggestions', async () => {
  const { w, ask, configure } = setup()
  await configure()
  await ask('private-canary 刚拿到数据，先做什么？')
  expect(w.get(by('review')).text()).not.toContain('private-canary')
  expect(w.get(by('review')).text()).toContain('first_steps')
  expect(api.post).not.toHaveBeenCalled()
  api.post.mockResolvedValueOnce({ actions: ['quickcheck', 'files'] })
  await w.get(by('send-model')).trigger('click')
  await flushPromises()
  const body = api.post.mock.calls[0][1]
  expect(body.goal).toBe('first_steps')
  expect(body.signals).toEqual(['files', 'sha256', 'quickcheck', 'overview', 'run_qc'])
  expect(JSON.stringify(body)).not.toContain('private-canary')
  expect(w.get(by('guide')).findAll('button')).toHaveLength(2)
  expect(w.findComponent(results).exists()).toBe(false)
  expect(w.findComponent(action).exists()).toBe(false)
  await w.get(by('suggest-quickcheck')).trigger('click')
  await flushPromises()
  expect(w.getComponent(action).props('kind')).toBe('quickcheck')
  expect(api.post).toHaveBeenCalledTimes(1)
})
it('keeps local guidance available when an unapproved suggestion comes back', async () => {
  const { w, ask, configure } = setup()
  await configure()
  await ask('怎样节省空间')
  api.post.mockResolvedValueOnce({ actions: ['run_qc'] })
  await w.get(by('send-model')).trigger('click')
  await flushPromises()
  expect(w.findComponent(qc).exists()).toBe(false)
  expect(w.find('[role=alert]').exists()).toBe(true)
  await w.get(by('use-local')).trigger('click')
  expect(w.find(by('suggest-reads_cram')).exists()).toBe(true)
  expect(w.find(by('suggest-run_qc')).exists()).toBe(false)
  expect(api.post).toHaveBeenCalledTimes(1)
})
it('shows a useful local menu without loading a model catalog or reading files', async () => {
  const { w } = setup()
  await w.get(by('suggest')).trigger('click')
  expect(w.get(by('guide')).text()).toContain('本地建议')
  expect(w.get(by('guide')).findAll('button')).toHaveLength(3)
  expect(api.get).not.toHaveBeenCalled()
  expect(api.post).not.toHaveBeenCalled()
})
it('opens setup help locally and prevents accidental key material from echoing in an API question', async () => {
  const { w, ask } = setup()
  await ask('API 怎么设置？')
  expect(api.get).not.toHaveBeenCalled()
  await w.get(by('inline-setup')).trigger('click')
  await flushPromises()
  expect(w.find(by('models')).exists()).toBe(true)
  expect(api.post).not.toHaveBeenCalled()
})
it('cancels a pending chart when the current report changes', async () => {
  const { w, ask, configure } = setup()
  await ask('查看质控报告')
  const panel = w.getComponent(results)
  panel.vm.$emit('selected', '')
  panel.vm.$emit('selected', 'first')
  await configure()
  await ask('画图')
  let resolve!: (s: unknown) => void
  api.post.mockReturnValueOnce(
    new Promise((r) => {
      resolve = r
    }),
  )
  await w.get(by('send-model')).trigger('click')
  await flushPromises()
  panel.vm.$emit('selected', '')
  panel.vm.$emit('selected', 'second')
  resolve({ actions: ['chart'] })
  await flushPromises()
  expect(api.post.mock.calls[0][2].aborted).toBe(true)
  expect(w.find(by('review')).exists()).toBe(false)
  expect(w.findAllComponents(results)).toHaveLength(1)
})
it('allows local fallback when the service has not acknowledged an abort at the deadline', async () => {
  const { w, ask, configure } = setup()
  await configure()
  await ask('看图表')
  vi.useFakeTimers()
  try {
    let resolve!: (s: unknown) => void
    api.post.mockReturnValueOnce(
      new Promise((r) => {
        resolve = r
      }),
    )
    await w.get(by('send-model')).trigger('click')
    await vi.advanceTimersByTimeAsync(36001)
    expect(w.get('[role=alert]').text()).toContain('超时')
    expect(api.post.mock.calls[0][2].aborted).toBe(true)
    await w.get(by('use-local')).trigger('click')
    resolve({ actions: ['chart'] })
    await vi.advanceTimersByTimeAsync(5)
    expect(w.findAllComponents(results)).toHaveLength(1)
  } finally {
    vi.useRealTimers()
  }
})
it('keeps a later sample when an earlier QC finishes last, and can explicitly open its report', async () => {
  const { w, ask, getReport } = setup()
  for (const id of ['sample-a', 'sample-b']) {
    await ask('跑一次综合质控，再画图并出 PDF')
    const active = w.getComponent(qc)
    active.vm.$emit('context', [id], 'same-reference')
    active.vm.$emit('submitted', id)
    await nextTick()
  }
  const jobs = w.findAllComponents(receipt)
  expect(jobs).toHaveLength(2)
  jobs[1].vm.$emit('settled', true)
  await nextTick()
  expect(getReport()).toContain('sample-b')
  jobs[0].vm.$emit('settled', true)
  await nextTick()
  expect(w.findAllComponents(results).map((c) => c.props('jobId'))).toEqual(['sample-b', 'sample-b'])
  await ask('出 PDF')
  expect(w.findAllComponents(results).slice(-1)[0]?.props('jobId')).toBe('sample-b')
  jobs[0].vm.$emit('detail', 'sample-a')
  await nextTick()
  expect(w.findAllComponents(results).slice(-1)[0]?.props('jobId')).toBe('sample-a')
  expect(getReport()).toContain('sample-a')
})
it('never resumes an older result choice after the card or context changed', async () => {
  const { w, ask, getReport } = setup()
  await ask('看图表')
  await ask('再画图')
  const [a, b] = w.findAllComponents(results)
  a.vm.$emit('selected', '')
  b.vm.$emit('selected', '')
  b.vm.$emit('selected', 'B')
  a.vm.$emit('selected', 'A')
  await nextTick()
  expect(getReport()).toContain('B')
  await ask('压缩 FASTQ')
  await nextTick()
  expect(getReport()).toBe('')
  await ask('生成 PDF')
  expect(w.findAllComponents(results).slice(-1)[0]?.props('jobId')).toBeUndefined()
})
it('blocks replacing an action during a slow send and links the acknowledged job only once', async () => {
  const { w, ask } = setup()
  await ask('计算 SHA256')
  const card = w.getComponent(action)
  card.vm.$emit('busy', true)
  await nextTick()
  for (const k of ['input', 'send', 'new', 'exit']) expect(w.get(by(k)).attributes('disabled')).toBeDefined()
  await w.get(by('new')).trigger('click')
  expect(w.find('dialog').exists()).toBe(false)
  card.vm.$emit('submitted', 'job-123')
  card.vm.$emit('submitted', 'job-duplicate')
  await nextTick()
  expect(w.findAllComponents(receipt)).toHaveLength(1)
  expect(w.get(by('input')).attributes('disabled')).toBeUndefined()
  expect(w.getComponent(receipt).props('id')).toBe('job-123')
})
it('does not run the follow-up on quickcheck failure or replay after completion', async () => {
  const { w, ask } = setup()
  await ask('先快速检查文件结构，再做质控')
  w.getComponent(action).vm.$emit('submitted', 'fast')
  await nextTick()
  const job = w.getComponent(receipt)
  job.vm.$emit('settled', false)
  job.vm.$emit('settled', true)
  await nextTick()
  expect(w.findComponent(qc).exists()).toBe(false)
})
it('keeps a pasted custom credential out of messages, address and model previews', async () => {
  const { w, ask, configure } = setup()
  await configure()
  await ask('请用 temporary-session-key 看任务')
  expect(w.find(by('review')).exists()).toBe(false)
  expect(w.find('.bubble').exists()).toBe(false)
  expect(w.html()).not.toContain('temporary-session-key')
  await w.get(by('settings')).trigger('click')
  await flushPromises()
  await w.get(by('base')).setValue('https://example.org/temporary-session-key')
  await w.get(by('key')).setValue('another-stub')
  expect(w.get(by('model-apply')).attributes('disabled')).toBeDefined()
  expect(w.find('.endpoint').exists()).toBe(false)
  await w.get(by('base')).setValue('https://api.example.org/v1')
  await w.get(by('model-name')).setValue('org/credential-literal')
  await w.get(by('key')).setValue('credential-literal')
  expect(w.get(by('model-apply')).attributes('disabled')).toBeDefined()
  expect(w.get(by('probe')).attributes('disabled')).toBeDefined()
  expect(api.post).not.toHaveBeenCalled()
})
it('checks a credential on demand using one fixed label without touching the workspace', async () => {
  const { w, configure } = setup()
  await configure()
  await w.get(by('settings')).trigger('click')
  await flushPromises()
  expect(api.post).not.toHaveBeenCalled()
  api.post.mockResolvedValueOnce({ actions: ['overview'] })
  await w.get(by('probe')).trigger('click')
  await flushPromises()
  expect(w.get(by('probe-status')).text()).toContain('连接成功')
  expect(api.post).toHaveBeenCalledTimes(1)
  expect(api.post.mock.calls[0][0]).toBe('/api/v1/assistant/plan')
  expect(api.post.mock.calls[0][1].signals).toEqual(['overview'])
  expect(w.findComponent(results).exists()).toBe(false)
  await w.get(by('model-name')).setValue('new-id')
  expect(w.find(by('probe-status')).exists()).toBe(false)
  expect(w.get(by('probe')).attributes('disabled')).toBeDefined()
})
it('discards late probe results and removes a key on a new offline catalog', async () => {
  const { w, configure } = setup()
  await configure()
  await w.get(by('settings')).trigger('click')
  await flushPromises()
  let resolve!: (s: unknown) => void
  api.post.mockReturnValueOnce(
    new Promise((r) => {
      resolve = r
    }),
  )
  await w.get(by('probe')).trigger('click')
  await flushPromises()
  expect(w.get(by('model-apply')).attributes('disabled')).toBeDefined()
  await w.get(by('probe-cancel')).trigger('click')
  resolve({ actions: ['overview'] })
  await flushPromises()
  expect(api.post.mock.calls[0][2].aborted).toBe(true)
  expect(w.find(by('probe-status')).exists()).toBe(false)
  api.get.mockResolvedValueOnce({ ...Catalog, offline: true }).mockResolvedValueOnce({ offline: true })
  await w.get(by('probe')).trigger('click')
  await flushPromises()
  expect(w.get(by('engine')).text()).toContain('本地指令')
  expect(w.find(by('key')).exists()).toBe(false)
  expect(w.find(by('probe')).exists()).toBe(false)
  expect(api.post).toHaveBeenCalledTimes(1)
})
it('allows a stalled catalog to be retried without accepting the previous response', async () => {
  vi.useFakeTimers()
  try {
    const { w } = setup()
    let resolve!: (s: unknown) => void
    api.get.mockReturnValueOnce(
      new Promise((r) => {
        resolve = r
      }),
    )
    await w.get(by('settings')).trigger('click')
    await nextTick()
    await vi.advanceTimersByTimeAsync(10001)
    expect(w.get('[role=alert]').text()).toContain('重试')
    expect(api.get.mock.calls[0][1].aborted).toBe(true)
    await w.get('[role=alert] button').trigger('click')
    await vi.advanceTimersByTimeAsync(1)
    resolve({ ...Catalog, offline: true })
    await vi.advanceTimersByTimeAsync(1)
    expect(w.find(by('offline')).exists()).toBe(false)
    expect(w.get('[value=custom]').attributes('disabled')).toBeUndefined()
  } finally {
    vi.useRealTimers()
  }
})
it('stops instead of offering an old input when a CRAM job lacks a usable output ID', async () => {
  const { w, ask } = setup()
  await ask('将 FASTQ 压成 CRAM，接着质控再出 PDF')
  w.getComponent(action).vm.$emit('context', ['reads'], 'ref')
  w.getComponent(action).vm.$emit('submitted', 'pack')
  await nextTick()
  w.getComponent(receipt).vm.$emit('settled', true, '../bad')
  await nextTick()
  expect(w.findComponent(qc).exists()).toBe(false)
  expect(w.findComponent(results).exists()).toBe(false)
  expect(w.text()).toContain('没有拿到可复核的 CRAM')
})
it('retains the output ID only for a confirmed CRAM result and prepares the next card', async () => {
  const { w, ask } = setup()
  await ask('将双端 FASTQ 压缩为 CRAM，再做综合质控')
  w.getComponent(action).vm.$emit('context', ['left', 'right'], 'verified-ref')
  w.getComponent(action).vm.$emit('submitted', 'pack')
  await nextTick()
  w.getComponent(receipt).vm.$emit('settled', true, 'cram-output')
  await nextTick()
  expect(w.getComponent(qc).props('fileIds')).toEqual(['cram-output'])
  expect(w.getComponent(qc).props('referenceId')).toBe('verified-ref')
  expect(api.post).not.toHaveBeenCalled()
})
it('never sends entered words or local context and rejects a response proposing a new action', async () => {
  const { w, ask, configure } = setup()
  await configure()
  await ask('private-canary 查看任务进度')
  expect(api.post).not.toHaveBeenCalled()
  expect(w.get(by('review')).text()).not.toContain('private-canary')
  api.post.mockResolvedValueOnce({ actions: ['run_qc'] })
  await w.get(by('send-model')).trigger('click')
  await flushPromises()
  expect(api.post).toHaveBeenCalledTimes(1)
  expect(api.post.mock.calls[0][1]).toEqual({
    provider: 'custom',
    base_url: 'https://api.example.org/v1',
    model: 'testing/project',
    api_key: 'temporary-session-key',
    signals: ['jobs'],
  })
  expect(w.findComponent(qc).exists()).toBe(false)
  expect(w.find('[role=alert]').exists()).toBe(true)
  await w.get(by('use-local')).trigger('click')
  await flushPromises()
  expect(w.getComponent(results).props('kind')).toBe('jobs')
})
it.each(['offline', 'catalog', '403', 'pagehide', 'disconnected', 'signout'])(
  'forgets API configuration and cancels stale permissions on %s',
  async (reason) => {
    const { w, ask, configure, app, live } = setup()
    await configure()
    await ask('查看工作区概览')
    expect(w.find(by('review')).exists()).toBe(true)
    if (reason === 'offline') app.usage = { offline: true } as UsageStatus
    if (reason === 'disconnected') live.connected = false
    if (reason === 'pagehide') window.dispatchEvent(new Event('pagehide'))
    if (reason === 'signout') app.clearSession()
    if (reason === '403' || reason === 'catalog') {
      if (reason === 'catalog') api.get.mockResolvedValueOnce({ ...Catalog, offline: true })
      else {
        api.get.mockResolvedValueOnce(Catalog)
        api.post.mockRejectedValueOnce(
          new ApiError(403, {
            code: 'FORBIDDEN',
            message_en: 'denied',
            message_zh: '禁止',
            retryable: false,
          }),
        )
      }
      api.get.mockResolvedValue({ offline: true })
      await w.get(by('send-model')).trigger('click')
    }
    await flushPromises()
    expect(api.post).toHaveBeenCalledTimes(reason === '403' ? 1 : 0)
    expect(w.find(by('review')).exists()).toBe(false)
    expect(w.get(by('engine')).text()).toContain('本地指令')
    if (reason === 'pagehide' || reason === 'signout') expect(w.find('.bubble').exists()).toBe(false)
  },
)
it('discards a late model response after the user cancels planning', async () => {
  const { w, ask, configure } = setup()
  await configure()
  await ask('计算 SHA-256')
  let resolve!: (s: unknown) => void
  api.post.mockReturnValueOnce(
    new Promise((r) => {
      resolve = r
    }),
  )
  await w.get(by('send-model')).trigger('click')
  await flushPromises()
  await w.get(by('abort')).trigger('click')
  resolve({ actions: ['sha256'] })
  await flushPromises()
  expect(w.findComponent(action).exists()).toBe(false)
  expect(api.post.mock.calls[0][2].aborted).toBe(true)
})
it('does not submit unfinished IME composition, Shift+Enter or an API credential', async () => {
  const { w, ask } = setup()
  await w.get(by('input')).setValue('生成 PDF')
  await w.get(by('input')).trigger('keydown', { key: 'Enter', keyCode: 229 })
  await w.get(by('input')).trigger('keydown', { key: 'Enter', shiftKey: true })
  expect(w.find('.bubble').exists()).toBe(false)
  await ask('api_key=synthetic-input-only')
  expect(w.html()).not.toContain('synthetic-input-only')
  expect(w.findComponent(results).exists()).toBe(false)
})
