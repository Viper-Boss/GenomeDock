// SPDX-License-Identifier: AGPL-3.0-only
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { createPinia } from 'pinia'
import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { i18n } from '../i18n'
import type { UsageStatus } from '../api/types'
import { useApp } from '../stores/app'
import OnboardingView from './OnboardingView.vue'
import UsagePanel from '../components/UsagePanel.vue'

const mocks = vi.hoisted(() => ({ get: vi.fn(), post: vi.fn(), put: vi.fn(), replace: vi.fn() }))
vi.mock('../api/client', () => ({ api: mocks, errorText: String }))
vi.mock('vue-router', () => ({ useRouter: () => ({ replace: mocks.replace }) }))

const original = i18n.global.locale.value
const ready = {
  samtools: { ok: true, version: '1.24' },
  minimap2: { ok: true, version: '2.31-r1302' },
  bcftools: { ok: true }, bgzip: { ok: true }, tabix: { ok: true }, aria2c: { ok: true },
}
const info = {
  engines: ready, mode: 'server', data_dir: '/test/db', public_dir: '/test/public',
  allowed_roots: ['/test/reads'], volume_total: null, volume_available: null,
}
const online = { offline: false, decided: false, enabled: true, address: 'synthetic', topics: [] } as unknown as UsageStatus
const offline = { ...online, offline: true, decided: true, enabled: false }

function render(usage: UsageStatus | null = online) {
  const pinia = createPinia()
  const app = useApp(pinia)
  app.onboardingDone = false
  app.usage = usage && { ...usage }
  const w = mount(OnboardingView, {
    attachTo: document.body,
    global: { plugins: [pinia, i18n], stubs: { WorkspaceHelix: true, Logo: true } },
  })
  const next = async (times = 1) => {
    await flushPromises()
    for (let i = 0; i < times; i++) {
      await w.get('.actions .primary').trigger('click')
      await flushPromises()
    }
  }
  return { app, w, next }
}

enableAutoUnmount(afterEach)
beforeEach(() => {
  vi.resetAllMocks()
  i18n.global.locale.value = 'en'
  mocks.get.mockResolvedValue(info)
  mocks.post.mockResolvedValue({ ok: true })
})
afterEach(() => {
  i18n.global.locale.value = original
})

it('checks the pinned tools, focuses each step and opens packing only after completion', async () => {
  const { app, w, next } = render()
  await next()
  expect(w.get('dl').text()).toContain('/test/reads')
  expect(document.activeElement).toBe(w.get('h2').element)
  await next()
  expect(w.findAll('.eng .tag.ok')).toHaveLength(6)
  expect(w.text()).toContain('2.31-r1302')
  expect(w.text()).toContain('verified local FASTA')
  await next()
  expect(w.get('select').element.value).toBe('home')
  const opt = w.get<HTMLInputElement>('.opt-in input')
  expect(opt.element.checked).toBe(false)
  await opt.setValue(true)
  await w.get('select').setValue('reads_pack')
  await w.get('.actions .btn:not(.primary)').trigger('click')
  await next()
  expect(w.get<HTMLInputElement>('.opt-in input').element.checked).toBe(true)
  expect(mocks.put).not.toHaveBeenCalled()
  expect(mocks.post).not.toHaveBeenCalled()
  expect(mocks.replace).not.toHaveBeenCalled()
  await next()
  expect(mocks.get.mock.calls.map(([p]) => p)).toEqual(['/api/v1/onboarding'])
  expect(mocks.post.mock.calls[0].slice(0, 2)).toEqual([
    '/api/v1/onboarding', { usage_stats_enabled: true, language: 'en', theme: app.theme },
  ])
  expect(app.onboardingDone).toBe(true)
  expect(app.usage?.decided).toBe(true)
  expect(mocks.replace).toHaveBeenCalledWith({ path: '/convert', query: { kind: 'reads_pack' } })
})

it.each([
  { engines: { ...ready, minimap2: undefined }, expected: '不可用' },
  { engines: { ...ready, samtools: { ok: false } }, expected: '不可用' },
  { engines: { ...ready, minimap2: { ok: true, version: '2.30' } }, expected: '版本不符' },
])('offers ZIP despite an unavailable or incompatible engine ($expected)', async ({ engines, expected }) => {
  i18n.global.locale.value = 'zh-CN'
  mocks.get.mockResolvedValueOnce({ ...info, engines })
  const { w, next } = render()
  await next(2)
  expect(w.get('.engines').text()).toContain(expected)
  expect(w.get('.archive').text()).toContain('可先用 ZIP')
  expect(w.get('.archive').text()).toContain('Minimap2 2.31-r1302')
  expect(w.get('.archive').text()).not.toContain('工具已就绪')
  await next(2)
  expect(mocks.post.mock.calls[0][1].usage_stats_enabled).toBe(false)
  expect(mocks.replace).toHaveBeenCalledWith('/')
})

it('keeps offline mode off the network and does not invite NKN sign-up', async () => {
  const { w, next } = render({ ...offline, enabled: true })
  await next(3)
  expect(w.text()).toContain('NKN statistics are off')
  expect(w.text()).not.toContain('synthetic')
  expect(w.find('.opt-in').exists()).toBe(false)
  await w.get('select').setValue('instrument_zip')
  await next()
  expect(mocks.get).toHaveBeenCalledTimes(1)
  expect(mocks.put).not.toHaveBeenCalled()
  expect(mocks.post).toHaveBeenCalledTimes(1)
  expect(mocks.post.mock.calls[0][1].usage_stats_enabled).toBe(false)
  expect(mocks.replace).toHaveBeenCalledWith({ path: '/convert', query: { kind: 'instrument_zip' } })
})

it('blocks progress through incomplete detection and retries local status without requesting a refresh', async () => {
  let resolve!: (value: unknown) => void
  mocks.get.mockReturnValueOnce(new Promise(done => { resolve = done }))
    .mockResolvedValueOnce(info)
    .mockRejectedValueOnce(Error('/private/path'))
    .mockResolvedValueOnce(info)
    .mockResolvedValueOnce(offline)
  const { w, next } = render(null)
  await next()
  expect(w.get('.actions .primary').attributes('disabled')).toBeDefined()
  expect(w.get('h2').text()).toContain('1 / 4')
  resolve({ ...info, engines: {} })
  await flushPromises()
  await w.get('[role=alert] button').trigger('click')
  await flushPromises()
  expect(w.text()).not.toContain('/private/path')
  expect(w.get('.actions .primary').attributes('disabled')).toBeDefined()
  await w.get('[role=alert] button').trigger('click')
  await next(3)
  expect(w.text()).toContain('NKN statistics are off')
  expect(mocks.get.mock.calls.map(([p]) => p)).toEqual([
    '/api/v1/onboarding', '/api/v1/onboarding', '/api/v1/usage-stats',
    '/api/v1/onboarding', '/api/v1/usage-stats',
  ])
  expect(mocks.post).not.toHaveBeenCalled()
})

it('waits for the offline switch and clears prior opt-in after an uncertain reply', async () => {
  let reject!: () => void
  mocks.put.mockReturnValueOnce(new Promise((_, fail) => { reject = fail }))
  const { w, next } = render()
  await next(3)
  await w.get('.opt-in input').setValue(true)
  await w.get('.card .card input').setValue(true)
  expect(mocks.put).toHaveBeenCalledWith('/api/v1/settings/offline', { enabled: true })
  expect(w.findAll('.actions button:disabled')).toHaveLength(2)
  reject()
  await next()
  expect(mocks.post).not.toHaveBeenCalled()
  mocks.get.mockResolvedValueOnce(offline)
  await w.get('[role=alert] button').trigger('click')
  await flushPromises()
  expect(w.text()).toContain('NKN statistics are off')
  mocks.put.mockResolvedValueOnce({ ...online, decided: true, enabled: false })
  await w.get('.card .card input').setValue(false)
  await flushPromises()
  expect(w.get<HTMLInputElement>('.opt-in input').element.checked).toBe(false)
  await next()
  expect(mocks.post.mock.calls[0][1].usage_stats_enabled).toBe(false)
})

it('prevents duplicate completion and retries navigation without saving consent twice', async () => {
  let resolve!: (value: unknown) => void
  mocks.post.mockReturnValueOnce(new Promise(done => { resolve = done }))
  mocks.replace.mockRejectedValueOnce(Error('unavailable'))
  const { w, app, next } = render()
  await next(5)
  expect(mocks.post).toHaveBeenCalledTimes(1)
  expect(w.findAll('.actions button:disabled')).toHaveLength(2)
  resolve({})
  await flushPromises()
  expect(app.onboardingDone).toBe(false)
  expect(mocks.replace).not.toHaveBeenCalled()
  expect(w.get('[role=alert]').text()).toContain('retry')
  await next()
  expect(w.get('[role=alert]').text()).toContain('Settings saved')
  await next()
  expect(mocks.post).toHaveBeenCalledTimes(2)
  expect(mocks.replace).toHaveBeenCalledTimes(2)
})

it('keeps immediate opt-in in Settings outside the wizard', async () => {
  const pinia = createPinia()
  const app = useApp(pinia)
  app.usage = { ...online, enabled: false, decided: true }
  const w = mount(UsagePanel, { global: { plugins: [pinia, i18n] } })
  mocks.put.mockResolvedValueOnce({ ...online, decided: true })
  await w.get('button.primary').trigger('click')
  await flushPromises()
  expect(mocks.put).toHaveBeenCalledWith('/api/v1/usage-stats', { enabled: true })
  expect(app.usage.enabled).toBe(true)
})
