// SPDX-License-Identifier: AGPL-3.0-only
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { createPinia } from 'pinia'
import { i18n } from '../../i18n'
import { useApp } from '../../stores/app'
import type { ActionKind } from './action'
import TaskReceipt from './TaskReceipt.vue'

const api = vi.hoisted(() => ({ get: vi.fn(), post: vi.fn() }))
vi.mock('../../api/client', () => ({ api }))
const progress = '[data-test=assistant-progress]'
const digest = '[data-test=assistant-digest]'
const cancel = '[data-test=assistant-cancel]'
const confirm = 'dialog .btn.danger'
const hash = 'ac'.repeat(32)
const running = {
  id: 'a',
  kind: 'sha256',
  state: 'running',
  progress_value: 0.125,
  progress_kind: 'estimated',
  params: {},
  title: '/private/input.fastq',
}
const completed = { ...running, state: 'completed', result: { sha256: hash } }
const operations = ['quickcheck', 'index', 'flagstat', 'stats', 'coverage']
function flow(state: string, id = 'a') {
  return {
    id,
    template_id: 'genome_qc',
    input_file_id: 'source',
    state,
    steps: operations.map((tool_id, step_index) => ({
      workflow_id: id,
      step_index,
      tool_id,
      job_id: tool_id + '-job',
      state: step_index === 0 ? 'completed' : state,
    })),
  }
}
function deferred() {
  let resolve!: (result: unknown) => void
  const promise = new Promise<unknown>((accept) => {
    resolve = accept
  })
  return { promise, resolve }
}
function render(kind: ActionKind | 'run_qc' = 'sha256', id = 'a', active = true) {
  const pinia = createPinia()
  useApp(pinia).auth = { mode: 'server', authenticated: true, setup_required: false }
  return mount(TaskReceipt, { props: { kind, id, active }, global: { plugins: [pinia, i18n] } })
}
const original = i18n.global.locale.value
enableAutoUnmount(afterEach)
beforeEach(() => {
  vi.resetAllMocks()
  vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] })
  i18n.global.locale.value = 'en'
})
afterEach(() => {
  vi.useRealTimers()
  i18n.global.locale.value = original
})

it('polls through completion once and keeps SHA-256 and paths hidden until explicit reveal', async () => {
  api.get.mockResolvedValueOnce(running).mockResolvedValueOnce(completed)
  const w = render()
  await flushPromises()
  expect(w.text()).toContain('≈ 12%')
  expect(w.find(digest).exists()).toBe(false)
  await vi.advanceTimersByTimeAsync(1600)
  expect(w.emitted('settled')).toEqual([[true, undefined]])
  expect(w.text()).toContain('Compare with a trusted digest')
  expect(w.html()).not.toContain('/private/')
  expect(w.html()).not.toContain(hash)
  await w.get(digest).trigger('click')
  expect(w.get('code').text()).toBe(hash)
  await w.get(digest).trigger('click')
  expect(w.html()).not.toContain(hash)
  await w.get('.title button').trigger('click')
  expect(w.emitted('detail')).toEqual([['a']])
  await vi.advanceTimersByTimeAsync(20000)
  expect(api.get).toHaveBeenCalledTimes(2)
})

it.each([
  ['quickcheck', { passed: true, exit_code: 0 }, true],
  ['quickcheck', { passed: false }, false],
  ['quickcheck', { passed: true, exit_code: 1 }, false],
  ['sha256', { sha256: 'malformed' }, false],
  ['reads_zip', { sha256: hash, bytes: 0 }, false],
  ['instrument_zip', { sha256: hash, bytes: 42 }, true],
  ['reads_cram', { sha256: hash, bytes: 42, output_file_id: 'out' }, false],
  ['reads_cram', { sha256: hash, bytes: 42, index_sha256: hash, output_file_id: '../out' }, false],
  ['reads_cram', { sha256: hash, bytes: 42, index_sha256: hash, output_file_id: 'out' }, true],
] as const)('validates %s output %j before forwarding any new input', async (kind, result, ok) => {
  api.get.mockResolvedValueOnce({ ...completed, kind, result })
  const w = render(kind)
  await flushPromises()
  expect(w.emitted('settled')).toEqual([[ok, ok && kind === 'reads_cram' ? 'out' : undefined]])
  expect(w.html()).not.toContain(hash)
  expect(w.find(digest).exists()).toBe(false)
})

it.each(['interrupted', 'cancelled', 'failed', 'completed'])(
  'rejects %s with an error even when a digest is present',
  async (state) => {
    api.get.mockResolvedValueOnce({
      ...completed,
      state,
      error_message: '/private/error',
      params: { checkpoint_id: 'old' },
    })
    const w = render()
    await flushPromises()
    expect(w.emitted('settled')).toEqual([[false, undefined]])
    expect(w.html()).not.toContain('/private/')
    expect(w.html()).not.toContain(hash)
    expect(w.find('button.danger').exists()).toBe(false)
  },
)

it('accepts the cancellation reply over a stale in-flight poll and never exposes the original job title', async () => {
  const late = deferred()
  api.get
    .mockResolvedValueOnce(running)
    .mockReturnValueOnce(late.promise)
    .mockResolvedValueOnce(running)
    .mockResolvedValueOnce({ ...running, state: 'cancelled' })
  api.post.mockResolvedValueOnce({ ...running, state: 'cancel_requested' })
  const w = render()
  await flushPromises()
  await vi.advanceTimersByTimeAsync(1600)
  await w.get('.title button.danger').trigger('click')
  expect(w.get('dialog').text()).not.toContain('/private/')
  expect(api.post).not.toHaveBeenCalled()
  await w.get(confirm).trigger('click')
  await flushPromises()
  expect(api.post).toHaveBeenCalledExactlyOnceWith('/api/v1/jobs/a/cancel')
  expect(api.get.mock.calls[1][1].aborted).toBe(true)
  late.resolve(running)
  await flushPromises()
  expect(w.get(progress).attributes('data-state')).toBe('cancel_requested')
  expect(w.find('.title button.danger').exists()).toBe(false)
  await vi.advanceTimersByTimeAsync(1600)
  expect(w.emitted('settled')).toEqual([[false, undefined]])
})

it('respects the latest publication stage during the cancel dialog preflight', async () => {
  api.get.mockResolvedValueOnce(running).mockResolvedValueOnce({ ...running, stage: 'publishing' })
  const w = render()
  await flushPromises()
  await w.get('.title button.danger').trigger('click')
  await w.get(confirm).trigger('click')
  await flushPromises()
  expect(api.post).not.toHaveBeenCalled()
  expect(w.text()).toContain('Cancellation is no longer available')
  expect(w.find('dialog').exists()).toBe(false)
})

it('requires confirmation for QC cancellation, supports Escape and sends just once', async () => {
  api.get.mockResolvedValueOnce(flow('running'))
  api.post.mockResolvedValueOnce(flow('cancelled'))
  const w = render('run_qc')
  await flushPromises()
  expect(w.text()).toContain('1 / 5')
  await w.get(cancel).trigger('click')
  await w.get('dialog').trigger('keydown', { key: 'Escape' })
  expect(w.find('dialog').exists()).toBe(false)
  expect(api.post).not.toHaveBeenCalled()
  await w.get(cancel).trigger('click')
  const button = w.get(confirm)
  await Promise.all([button.trigger('click'), button.trigger('click')])
  await flushPromises()
  expect(api.post).toHaveBeenCalledExactlyOnceWith('/api/v1/workflows/a/cancel', {}, expect.any(AbortSignal))
  expect(w.emitted('settled')).toEqual([[false, undefined]])
  expect(w.find('dialog').exists()).toBe(false)
  expect(w.find('.title button').exists()).toBe(false)
})

it('closes an unanswered QC cancellation when the workflow finishes first', async () => {
  api.get.mockResolvedValueOnce(flow('running')).mockResolvedValueOnce(flow('completed'))
  const w = render('run_qc')
  await flushPromises()
  await w.get(cancel).trigger('click')
  await vi.advanceTimersByTimeAsync(1600)
  expect(w.find('dialog').exists()).toBe(false)
  expect(w.emitted('settled')).toEqual([[true, undefined]])
  expect(api.post).not.toHaveBeenCalled()
})

it('does not resend or chain follow-ups after a lost cancel response even if the workflow completes', async () => {
  api.get
    .mockResolvedValueOnce(flow('running'))
    .mockResolvedValueOnce(flow('running'))
    .mockResolvedValueOnce(flow('completed'))
  api.post.mockRejectedValueOnce(Error('/private/failure'))
  const w = render('run_qc')
  await flushPromises()
  await w.get(cancel).trigger('click')
  await w.get(confirm).trigger('click')
  await flushPromises()
  expect(w.text()).toContain('unconfirmed')
  expect(w.text()).not.toContain('/private/')
  await vi.advanceTimersByTimeAsync(1600)
  expect(w.get(cancel).attributes('disabled')).toBeDefined()
  expect(w.emitted('settled')).toBeUndefined()
  await vi.advanceTimersByTimeAsync(1600)
  expect(w.emitted('settled')).toEqual([[false, undefined]])
  expect(api.post).toHaveBeenCalledOnce()
  expect(w.text()).toContain('QC finished before cancellation')
  await w.get('.title button').trigger('click')
  expect(w.emitted('detail')).toEqual([['a']])
})

it('resets a revealed digest and replaces the endpoint when the action and ID change', async () => {
  api.get
    .mockResolvedValueOnce(completed)
    .mockResolvedValueOnce(flow('running', 'b'))
    .mockResolvedValueOnce(flow('failed', 'c'))
  const w = render()
  await flushPromises()
  await w.get(digest).trigger('click')
  await w.setProps({ kind: 'run_qc', id: 'b' })
  await flushPromises()
  expect(w.html()).not.toContain(hash)
  await w.get(cancel).trigger('click')
  await w.setProps({ id: 'c' })
  await flushPromises()
  expect(w.find('dialog').exists()).toBe(false)
  expect(api.post).not.toHaveBeenCalled()
  expect(api.get.mock.calls.map(([url]) => url)).toEqual([
    '/api/v1/jobs/a',
    '/api/v1/workflows/b',
    '/api/v1/workflows/c',
  ])
  expect(w.emitted('settled')).toEqual([
    [true, undefined],
    [false, undefined],
  ])
})

it('ignores a late cancellation reply after switching to a different workflow', async () => {
  const reply = deferred()
  api.get.mockResolvedValueOnce(flow('running')).mockResolvedValueOnce(flow('running', 'b'))
  api.post.mockReturnValueOnce(reply.promise)
  const w = render('run_qc')
  await flushPromises()
  await w.get(cancel).trigger('click')
  await w.get(confirm).trigger('click')
  await w.setProps({ id: 'b' })
  expect(api.post.mock.calls[0][2].aborted).toBe(true)
  reply.resolve(flow('cancelled'))
  await flushPromises()
  expect(w.get(cancel).attributes('disabled')).toBeUndefined()
  expect(w.emitted('settled')).toBeUndefined()
})

it('rejects untrusted IDs and mismatched replies, retrying only on demand', async () => {
  api.get
    .mockResolvedValueOnce({ ...completed, id: 'b' })
    .mockResolvedValueOnce({ ...completed, kind: 'reads_zip' })
    .mockResolvedValueOnce(completed)
  const w = render('sha256', '../x')
  expect(api.get).not.toHaveBeenCalled()
  await w.setProps({ id: 'a' })
  await flushPromises()
  for (let i = 1; i <= 2; i++) {
    expect(w.get(progress).attributes('data-state')).toBe('unknown')
    expect(w.emitted('settled')).toBeUndefined()
    await vi.advanceTimersByTimeAsync(20000)
    expect(api.get).toHaveBeenCalledTimes(i)
    await w.get('.title button').trigger('click')
    await flushPromises()
  }
  expect(w.emitted('settled')).toEqual([[true, undefined]])
})

it('does not accept an unrelated workflow step or a completed run missing its final job', async () => {
  const wrong = flow('running')
  wrong.steps[0].workflow_id = 'another'
  const broken = flow('completed')
  broken.steps[4].job_id = ''
  api.get.mockResolvedValueOnce(wrong).mockResolvedValueOnce(broken)
  const w = render('run_qc')
  await flushPromises()
  expect(w.find(cancel).exists()).toBe(false)
  expect(w.emitted('settled')).toBeUndefined()
  await w.get('.title button').trigger('click')
  await flushPromises()
  expect(w.text()).toContain('Result not verified')
  expect(w.find('button').exists()).toBe(false)
  expect(w.emitted('settled')).toEqual([[false, undefined]])
})

it('times out a poll without leaking the error or replaying it until the user retries', async () => {
  api.get
    .mockImplementationOnce(
      (_, signal: AbortSignal) =>
        new Promise((_, reject) => {
          signal.addEventListener('abort', () => reject(Error('/private/timeout')), { once: true })
        }),
    )
    .mockResolvedValueOnce(completed)
  const w = render()
  await vi.advanceTimersByTimeAsync(30000)
  expect(w.text()).toContain('Status unavailable')
  expect(w.text()).not.toContain('/private/')
  expect(api.get).toHaveBeenCalledOnce()
  await w.get('.title button').trigger('click')
  await flushPromises()
  expect(w.emitted('settled')).toEqual([[true, undefined]])
})

it('leaves no poll scheduled after the card is removed', async () => {
  api.get.mockResolvedValue(running)
  const w = render()
  await flushPromises()
  w.unmount()
  await vi.advanceTimersByTimeAsync(30000)
  expect(api.get).toHaveBeenCalledOnce()
  expect(vi.getTimerCount()).toBe(0)
})

it.each(['inactive', 'logout', 'unmount'])(
  'aborts the request on %s and ignores its late completion',
  async (how) => {
    const response = deferred()
    api.get.mockReturnValueOnce(response.promise)
    const w = render()
    if (how === 'unmount') w.unmount()
    else if (how === 'inactive') await w.setProps({ active: false })
    else useApp().auth = { authenticated: true, mode: 'server', setup_required: false }
    await flushPromises()
    expect(api.get.mock.calls[0][1].aborted).toBe(true)
    response.resolve(completed)
    await flushPromises()
    await vi.advanceTimersByTimeAsync(20000)
    expect(api.get).toHaveBeenCalledOnce()
    expect(w.emitted('settled')).toBeUndefined()
    expect(api.post).not.toHaveBeenCalled()
  },
)
