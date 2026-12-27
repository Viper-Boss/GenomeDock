// SPDX-License-Identifier: AGPL-3.0-only
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { createPinia } from 'pinia'
import { nextTick } from 'vue'
import { i18n } from '../i18n'
import type { Job } from '../api/types'
import { useLive } from '../stores/live'
import JobsView from '../views/JobsView.vue'
import JobAction from './JobAction.vue'

const api = vi.hoisted(() => ({ get: vi.fn(), post: vi.fn(), del: vi.fn() }))
vi.mock('../api/client', () => ({ api, errorText: String }))
vi.mock('vue-router', () => ({
  useRoute: () => ({ query: {} }),
  useRouter: () => ({ replace: vi.fn(), push: vi.fn() }),
}))
const original = i18n.global.locale.value
const trigger = '[aria-haspopup="dialog"]'
const confirm = 'dialog .danger'
const shared = { checkpoint_id: 'saved' }
function job(fields: Partial<Job> = {}): Job {
  return {
    id: 'a/b',
    kind: 'reads_cram',
    state: 'running',
    title: 'Task A',
    stage: 'preparing',
    created_at: '2026-05-01T20:30:00Z',
    progress_value: null,
    params: {},
    ...fields,
  } as Job
}
function button(fields: Partial<Job> = {}) {
  return mount(JobAction, {
    props: { job: job(fields) },
    attachTo: document.body,
    global: { plugins: [i18n] },
  })
}
enableAutoUnmount(afterEach)
beforeEach(() => {
  vi.resetAllMocks()
  i18n.global.locale.value = 'en'
})
afterEach(() => {
  vi.useRealTimers()
  i18n.global.locale.value = original
  document.body.replaceChildren()
})

it('focuses the safe action, traps Tab, and restores focus on Escape or native cancel', async () => {
  const w = button()
  const control = w.get<HTMLButtonElement>(trigger)
  control.element.focus()
  await control.trigger('click')
  const dialog = w.get('dialog')
  expect(dialog.attributes('role')).toBe('alertdialog')
  expect(dialog.text()).toContain('Task A')
  const [back, apply] = dialog.findAll('button')
  expect(document.activeElement).toBe(back.element)
  await back.trigger('keydown', { key: 'Tab', shiftKey: true })
  expect(document.activeElement).toBe(apply.element)
  await apply.trigger('keydown', { key: 'Tab' })
  expect(document.activeElement).toBe(back.element)
  await back.trigger('keydown', { key: 'Escape' })
  expect(w.find('dialog').exists()).toBe(false)
  expect(document.activeElement).toBe(control.element)
  await control.trigger('click')
  await w.get('dialog').trigger('cancel')
  expect(w.find('dialog').exists()).toBe(false)
  expect(api.get).not.toHaveBeenCalled()
})

it('rechecks the encoded task once and submits at most one cancellation', async () => {
  const w = button({ state: 'waiting_space' })
  api.get.mockResolvedValue(job())
  let finish!: (j: Job) => void
  api.post.mockReturnValue(
    new Promise<Job>((resolve) => {
      finish = resolve
    }),
  )
  await w.get(trigger).trigger('click')
  await w.get(confirm).trigger('click')
  await flushPromises()
  await w.get(confirm).trigger('click')
  await w.get('dialog').trigger('keydown', { key: 'Escape' })
  expect(w.get(confirm).attributes('disabled')).toBeDefined()
  expect(api.get).toHaveBeenCalledExactlyOnceWith('/api/v1/jobs/a%2Fb')
  expect(api.post).toHaveBeenCalledExactlyOnceWith('/api/v1/jobs/a%2Fb/cancel')
  const reply = job({ state: 'cancel_requested' })
  finish(reply)
  await flushPromises()
  expect(w.emitted('updated')).toEqual([[reply]])
  expect(w.find('dialog').exists()).toBe(false)
  expect(api.del).not.toHaveBeenCalled()
})

it.each([
  job({ stage: 'publishing' }),
  job({ state: 'cancel_requested' }),
  job({ state: 'cancelling' }),
  job({ state: 'completed' }),
  job({ state: 'failed', params: shared, result: { checkpoint: { cleaned: true } } }),
])('blocks actions for $state at $stage', (j) => {
  const w = button(j)
  expect(w.find(trigger).exists()).toBe(false)
  if (j.stage === 'publishing') expect(w.text()).toContain('Saving verified output')
})

it.each([
  job({ id: 'B' }),
  job({ state: 'completed' }),
  job({ stage: 'publishing' }),
  job({ state: 'failed', params: shared }),
])('drops the pending check after a live change to $id / $state / $stage', async (next) => {
  const w = button()
  let finish!: (j: Job) => void
  api.get.mockReturnValue(
    new Promise<Job>((resolve) => {
      finish = resolve
    }),
  )
  await w.get(trigger).trigger('click')
  await w.get(confirm).trigger('click')
  await w.setProps({ job: next })
  finish(job())
  await flushPromises()
  expect(w.find('dialog').exists()).toBe(false)
  expect(api.del).not.toHaveBeenCalled()
  expect(api.post).not.toHaveBeenCalled()
})

it('updates stale live state from the final check instead of cancelling a publishing job', async () => {
  const w = button()
  const latest = job({ stage: 'publishing' })
  api.get.mockResolvedValue(latest)
  await w.get(trigger).trigger('click')
  await w.get(confirm).trigger('click')
  await flushPromises()
  expect(w.emitted('updated')).toEqual([[latest]])
  expect(api.post).not.toHaveBeenCalled()
  expect(w.find('dialog').exists()).toBe(false)
})

it('does not submit on a lost preflight and never exposes a raw error or private path', async () => {
  const w = button()
  api.get.mockRejectedValue(new Error('sensitive.cram'))
  await w.get(trigger).trigger('click')
  await w.get(confirm).trigger('click')
  await flushPromises()
  expect(w.get('[role=alert]').text()).toContain('No change was requested')
  expect(w.html()).not.toContain('sensitive.cram')
  expect(api.post).not.toHaveBeenCalled()
  expect(w.find(confirm).exists()).toBe(false)
  await w.get('dialog button').trigger('click')
  expect(w.find('dialog').exists()).toBe(false)
})

it('warns about shared segments and handles a checkpoint in use without retrying', async () => {
  i18n.global.locale.value = 'zh-CN'
  const j = job({ state: 'cancelled', params: shared })
  const w = button(j)
  api.get.mockResolvedValue(j)
  api.del.mockRejectedValue({ status: 409, body: { detail: 'private.fastq' } })
  await w.get(trigger).trigger('click')
  expect(w.get('dialog').text()).toContain('永久删除')
  await w.get(confirm).trigger('click')
  await flushPromises()
  expect(w.get('[role=alert]').text()).toContain('正在使用')
  expect(w.html()).not.toContain('private.fastq')
  expect(api.del).toHaveBeenCalledExactlyOnceWith('/api/v1/jobs/a%2Fb/checkpoint')
  expect(w.emitted('discarded')).toBeUndefined()
  expect(document.activeElement).toBe(w.get('dialog button').element)
})

it('allows closing after timeout without treating a late result as confirmed', async () => {
  vi.useFakeTimers()
  const j = job({ state: 'interrupted', params: shared })
  const w = button(j)
  let finish!: () => void
  api.get.mockResolvedValue(j)
  api.del.mockReturnValue(
    new Promise((resolve) => {
      finish = () => resolve({ ok: true })
    }),
  )
  await w.get(trigger).trigger('click')
  await w.get(confirm).trigger('click')
  await vi.advanceTimersByTimeAsync(20001)
  expect(w.get('[role=alert]').text()).toContain('outcome is unknown')
  await w.get('dialog button').trigger('click')
  finish()
  await nextTick()
  expect(w.emitted('discarded')).toBeUndefined()
  expect(api.del).toHaveBeenCalledTimes(1)
})

it('does not apply a late cancel response after switching to another task', async () => {
  const w = button()
  api.get.mockResolvedValue(job())
  let finish!: (result: Job) => void
  api.post.mockReturnValue(
    new Promise<Job>((resolve) => {
      finish = resolve
    }),
  )
  await w.get(trigger).trigger('click')
  await w.get(confirm).trigger('click')
  await flushPromises()
  await w.setProps({ job: job({ id: 'second', title: 'Task B' }) })
  await w.get(trigger).trigger('click')
  finish(job({ state: 'cancel_requested' }))
  await flushPromises()
  expect(w.emitted('updated')).toBeUndefined()
  expect(w.get('dialog').text()).toContain('Task B')
  expect(w.get(confirm).attributes('disabled')).toBeUndefined()
})

it('rejects a checkpoint that changed during confirmation', async () => {
  const w = button({ state: 'failed', params: shared })
  api.get.mockResolvedValue(job({ state: 'failed', params: { checkpoint_id: 'other' } }))
  await w.get(trigger).trigger('click')
  await w.get(confirm).trigger('click')
  await flushPromises()
  expect(api.del).not.toHaveBeenCalled()
  expect(w.get('[role=alert]').text()).toContain('No change was requested')
})

it('refreshes a detached checkpoint without deleting anything', async () => {
  const w = button({ state: 'failed', params: shared })
  const cleared = job({ state: 'failed', params: { request: { resumable: true } } })
  api.get.mockResolvedValue(cleared)
  await w.get(trigger).trigger('click')
  await w.get(confirm).trigger('click')
  await flushPromises()
  expect(api.del).not.toHaveBeenCalled()
  expect(w.emitted('updated')).toEqual([[cleared]])
  expect(w.find('dialog').exists()).toBe(false)
})

it('allows a pending cleanup to finish before offering a fresh retry', async () => {
  const failed = job({ kind: 'realign', state: 'failed', params: { ...shared, discard_pending: true } })
  api.get.mockImplementation(async (path: string) =>
    path.includes('?group=') ? { items: [failed] } : path.endsWith('/a%2Fb') ? failed : [],
  )
  api.del.mockResolvedValue({ ok: true })
  const w = mount(JobsView, {
    attachTo: document.body,
    global: { plugins: [createPinia(), i18n], stubs: { RouterLink: true } },
  })
  await flushPromises()
  expect(w.text()).toContain('Checkpoint cleanup is pending')
  const retry = w.findAll('button').find((b) => b.text().includes('Resume / retry'))!
  expect(retry.attributes('disabled')).toBeDefined()
  await w.get(trigger).trigger('click')
  await w.get(confirm).trigger('click')
  await flushPromises()
  expect(api.del).toHaveBeenCalledOnce()
  expect(w.text()).not.toContain('Checkpoint cleanup is pending')
  expect(retry.attributes('disabled')).toBeUndefined()
})

it('protects checkpoints in use by a retry, then removes the action for all shared tasks', async () => {
  const first = job({ id: 'first', kind: 'realign', state: 'failed', params: shared })
  const retry = job({ id: 'retry', kind: 'realign', state: 'queued', params: shared })
  api.get.mockImplementation(async (path: string) =>
    path.includes('?group=') ? { items: [first, retry] } : path.endsWith('/first') ? first : [],
  )
  api.del.mockResolvedValue({ ok: true })
  const w = mount(JobsView, {
    attachTo: document.body,
    global: { plugins: [createPinia(), i18n], stubs: { RouterLink: true } },
  })
  await flushPromises()
  expect(w.find(trigger).exists()).toBe(false)
  const live = useLive()
  live.jobs.retry = { ...retry, state: 'cancelled' }
  await nextTick()
  await w.get(trigger).trigger('click')
  await w.get(confirm).trigger('click')
  await flushPromises()
  expect(api.del).toHaveBeenCalledExactlyOnceWith('/api/v1/jobs/first/checkpoint')
  expect(w.find(trigger).exists()).toBe(false)
  await w.findAll('tbody tr')[1].trigger('click')
  expect(w.find(trigger).exists()).toBe(false)
  expect(w.text()).not.toContain('Resume / retry')
})
