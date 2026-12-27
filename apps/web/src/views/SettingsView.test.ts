// SPDX-License-Identifier: AGPL-3.0-only
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { createPinia } from 'pinia'
import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { i18n } from '../i18n'
import SettingsView from './SettingsView.vue'

const mocks = vi.hoisted(() => ({ get: vi.fn(), post: vi.fn() }))
vi.mock('../api/client', () => ({ api: mocks, errorText: String }))
vi.mock('vue-router', () => ({
  useRoute: () => ({ query: { tab: 'engines' } }),
  useRouter: () => ({ replace: vi.fn() }),
}))
const original = i18n.global.locale.value
const engine = (name: string, version = '1.24') => ({
  name,
  ok: true,
  version,
  source: 'bundled',
  detail: null,
  error: null,
})
const ready = {
  minimap2: engine('minimap2', '2.31-r1302'),
  bcftools: engine('bcftools'),
  samtools: engine('samtools'),
  bgzip: engine('bgzip'),
  tabix: engine('tabix'),
  aria2c: engine('aria2c'),
}
function render(data: unknown) {
  mocks.get.mockImplementation(async (url: string) => (url.endsWith('/engines') ? data : {}))
  return mount(SettingsView, {
    attachTo: document.body,
    global: {
      plugins: [createPinia(), i18n],
      stubs: { RouterLink: true, PathPicker: true, UsagePanel: true },
    },
  })
}
enableAutoUnmount(afterEach)
beforeEach(() => {
  vi.resetAllMocks()
  i18n.global.locale.value = 'en'
})
afterEach(() => {
  i18n.global.locale.value = original
})

it('flags a working but incompatible Minimap2 and drops stale engine rows on probe failures', async () => {
  const w = render({ ...ready, minimap2: { ...engine('minimap2', '2.30'), source: 'override' } })
  await flushPromises()
  expect(w.text()).toContain('GENOMEDOCK_MINIMAP2')
  expect(w.text()).toContain('2.31-r1302')
  const row = () => w.findAll('tbody tr').find((r) => r.text().includes('minimap2'))!
  expect(row().text()).toContain('2.30')
  expect(row().get('.warn').text()).toBe('Version mismatch')
  const check = w.get<HTMLButtonElement>('[data-test=settings-reprobe]')
  mocks.post.mockRejectedValueOnce(new Error('/secret/path'))
  await check.trigger('click')
  await flushPromises()
  expect(mocks.post).toHaveBeenLastCalledWith('/api/v1/engines/reprobe', {}, expect.any(AbortSignal))
  expect(w.get('[role=alert]').text()).toContain('Engine status unavailable')
  expect(w.text()).not.toContain('/secret/path')
  expect(w.find('table').exists()).toBe(false)
  mocks.post.mockResolvedValueOnce(ready)
  await check.trigger('click')
  await flushPromises()
  expect(row().find('.ok').exists()).toBe(true)
  expect(w.text()).not.toContain('GENOMEDOCK_MINIMAP2')
  expect(w.get('[role=status]').text()).toBe('Ready')
})

it('keeps keyboard focus on the recheck control while blocking duplicate probes', async () => {
  const w = render(ready)
  await flushPromises()
  expect(w.get('[role=region]').attributes('tabindex')).toBe('0')
  const check = w.get<HTMLButtonElement>('[data-test=settings-reprobe]')
  let finish!: (result: unknown) => void
  mocks.post.mockReturnValueOnce(
    new Promise((resolve) => {
      finish = resolve
    }),
  )
  check.element.focus()
  await check.trigger('click')
  expect(check.attributes('aria-disabled')).toBe('true')
  expect(check.attributes('aria-describedby')).toBe(w.get('[role=status]').attributes('id'))
  expect(check.element.disabled).toBe(false)
  await check.trigger('click')
  expect(mocks.post).toHaveBeenCalledTimes(1)
  finish(ready)
  await flushPromises()
  expect(check.attributes('aria-disabled')).toBe('false')
  expect(document.activeElement).toBe(check.element)
})

it('explains contention while a job is using the engines and allows a later retry', async () => {
  const w = render(ready)
  await flushPromises()
  const check = w.get('[data-test=settings-reprobe]')
  mocks.post.mockRejectedValueOnce({ body: { code: 'IN_USE', detail: '/private/engine' } })
  await check.trigger('click')
  await flushPromises()
  expect(w.get('[role=alert]').text()).toContain('Tools are in use')
  expect(w.text()).not.toContain('/private')
  expect(w.findAll('tbody tr')).toHaveLength(0)
  i18n.global.locale.value = 'zh-CN'
  await flushPromises()
  expect(w.get('[role=alert]').text()).toContain('任务结束')
  mocks.post.mockResolvedValueOnce(ready)
  await check.trigger('click')
  await flushPromises()
  expect(w.get('[role=status]').text()).toContain('已就绪')
  expect(w.findAll('tbody tr')).toHaveLength(6)
})

it('displays a missing Minimap2 separately from a failed request', async () => {
  i18n.global.locale.value = 'zh-CN'
  const w = render({ ...ready, minimap2: undefined })
  await flushPromises()
  expect(w.get('[role=status]').text()).toContain('Minimap2 不可用')
  expect(w.findAll('tbody tr')).toHaveLength(5)
  mocks.post.mockResolvedValueOnce({})
  await w.get('[data-test=settings-reprobe]').trigger('click')
  await flushPromises()
  expect(w.get('[role=alert]').text()).toContain('未能确认工具状态')
})
