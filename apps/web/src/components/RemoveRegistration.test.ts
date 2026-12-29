// SPDX-License-Identifier: AGPL-3.0-only
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { createPinia } from 'pinia'
import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { i18n } from '../i18n'
import { useApp } from '../stores/app'
import { useLive } from '../stores/live'
import FileDrawer from './FileDrawer.vue'
import ReferencesView from '../views/ReferencesView.vue'

const api = vi.hoisted(() => ({ get: vi.fn(), del: vi.fn() }))
vi.mock('../api/client', () => ({ api, errorText: String, requestId: () => 'request' }))
vi.mock('vue-router', () => ({
  useRoute: () => ({ query: {} }),
  useRouter: () => ({ replace: vi.fn(), push: vi.fn() }),
}))

const original = i18n.global.locale.value
const privateData = 'private-alias/private-file.vcf'
function detail(id: string) {
  return {
    file: {
      id,
      display_name: privateData,
      path: privateData,
      path_redacted: '...',
      exists: true,
      format: 'vcf',
      byte_size: 100,
      mtime: null,
    },
  }
}
const reference = {
  id: 'ref-1',
  name: privateData,
  validation_status: 'verified',
  total_bytes: 100,
  total_length: 100,
  seq_count: 1,
  linked_files: 1,
}
function options() {
  return {
    attachTo: document.body,
    global: { plugins: [createPinia(), i18n], stubs: { RouterLink: true, VersionEvidencePanel: true } },
  }
}
function file() {
  return mount(FileDrawer, { ...options(), props: { id: 'record-1' } })
}
enableAutoUnmount(afterEach)
beforeEach(() => {
  vi.resetAllMocks()
  i18n.global.locale.value = 'en'
  api.get.mockImplementation(async (path: string) =>
    path.startsWith('/api/v1/files/')
      ? detail(path.split('/').pop()!)
      : path.endsWith('/references')
        ? [reference]
        : [],
  )
})
afterEach(() => {
  vi.useRealTimers()
  document.body.replaceChildren()
  i18n.global.locale.value = original
})

it('starts on Cancel, wraps Tab in both directions and restores focus on Escape or cancel', async () => {
  const w = file()
  await flushPromises()
  const trigger = w.get<HTMLButtonElement>('[aria-haspopup="dialog"]')
  trigger.element.focus()
  await trigger.trigger('click')
  const dialog = w.get('dialog')
  expect(dialog.text()).toContain('Original and index files stay on disk')
  expect(dialog.html()).not.toContain(privateData)
  const [cancel, remove] = dialog.findAll('button')
  expect(document.activeElement).toBe(cancel.element)
  await cancel.trigger('keydown', { key: 'Tab', shiftKey: true })
  expect(document.activeElement).toBe(remove.element)
  await remove.trigger('keydown', { key: 'Tab' })
  expect(document.activeElement).toBe(cancel.element)
  await cancel.trigger('keydown', { key: 'Escape' })
  expect(document.activeElement).toBe(trigger.element)
  expect(w.find('dialog').exists()).toBe(false)
  await trigger.trigger('click')
  await w.get('dialog button').trigger('click')
  expect(w.find('dialog').exists()).toBe(false)
  expect(api.del).not.toHaveBeenCalled()
})

it('sends only one explicit file registration deletion, even when live updates arrive first', async () => {
  let finish!: () => void
  api.del.mockReturnValueOnce(
    new Promise<void>((resolve) => {
      finish = resolve
    }),
  )
  const w = file()
  await flushPromises()
  await w.get('[aria-haspopup="dialog"]').trigger('click')
  const button = w.get('dialog .danger')
  await button.trigger('click')
  await button.trigger('click')
  await w.get('dialog').trigger('keydown', { key: 'Escape' })
  expect(w.get('dialog button').attributes('disabled')).toBeDefined()
  api.get.mockRejectedValueOnce(new Error(privateData))
  useLive().filesTick++
  await flushPromises()
  expect(useApp().toasts).toEqual([])
  expect(api.del).toHaveBeenCalledExactlyOnceWith('/api/v1/files/record-1/registration')
  finish()
  await flushPromises()
  expect(w.emitted('removed')).toHaveLength(1)
  expect(w.find('dialog').exists()).toBe(false)
})

it('unlocks after a stalled request and never treats its late reply as a new confirmation', async () => {
  let finish!: () => void
  api.del.mockReturnValueOnce(
    new Promise<void>((resolve) => {
      finish = resolve
    }),
  )
  const w = file()
  await flushPromises()
  await w.get('[aria-haspopup="dialog"]').trigger('click')
  vi.useFakeTimers()
  await w.get('dialog .danger').trigger('click')
  await vi.advanceTimersByTimeAsync(20_000)
  expect(w.get('dialog').text()).toContain('Removal status unknown')
  await w.get('dialog button').trigger('click')
  await w.get('[aria-haspopup="dialog"]').trigger('click')
  finish()
  await vi.advanceTimersByTimeAsync(1)
  expect(w.find('dialog .danger').exists()).toBe(true)
  expect(w.emitted('removed')).toBeUndefined()
  expect(api.del).toHaveBeenCalledTimes(1)
})

it('shows only safe counts and actionable guidance after a conflict', async () => {
  i18n.global.locale.value = 'zh-CN'
  api.del.mockRejectedValueOnce({
    status: 409,
    body: { code: 'IN_USE', message_zh: privateData, detail: 'profiles=2;files=0;jobs=1;workflows=3' },
  })
  const w = file()
  await flushPromises()
  await w.get('[aria-haspopup="dialog"]').trigger('click')
  await w.get('dialog .danger').trigger('click')
  await flushPromises()
  const dialog = w.get('dialog')
  expect(dialog.findAll('dt').map((el) => el.text())).toEqual(['个人档案', '未结束的任务', '未结束的工作流'])
  expect(dialog.findAll('dd').map((el) => el.text())).toEqual(['2', '1', '3'])
  expect(dialog.text()).toContain('撤销授权')
  expect(dialog.html()).not.toContain(privateData)
  expect(document.activeElement).toBe(dialog.get('button').element)
  expect(dialog.findAll('button')).toHaveLength(1)
  expect(w.emitted('removed')).toBeUndefined()
  await dialog.get('button').trigger('click')
  await w.get('[aria-haspopup="dialog"]').trigger('click')
  expect(w.get('dialog').text()).not.toContain('撤销授权')
  expect(w.find('dialog .danger').exists()).toBe(true)
})

it.each([
  [409, 'profiles=1;files=0;jobs=1;workflows=0;' + privateData],
  [409, 'profiles=9999999999999999;files=0;jobs=1;workflows=0'],
  [503, privateData],
] as const)('suppresses raw failure details and invalid counts %#', async (status, detail) => {
  api.del.mockRejectedValueOnce({ status, body: { code: 'IN_USE', message_en: privateData, detail } })
  const w = file()
  await flushPromises()
  await w.get('[aria-haspopup="dialog"]').trigger('click')
  await w.get('dialog .danger').trigger('click')
  await flushPromises()
  const dialog = w.get('dialog')
  expect(dialog.text()).toContain(status === 409 ? 'Check linked profiles' : 'Refresh the library')
  expect(dialog.html()).not.toContain(privateData)
  expect(dialog.find('dd').exists()).toBe(false)
  expect(dialog.find('.danger').exists()).toBe(false)
  expect(useApp().toasts).toEqual([])
  expect(w.emitted('removed')).toBeUndefined()
})

it('discards stale file detail and invalidates a confirmation when selection changes', async () => {
  let resolve!: (v: unknown) => void
  api.get.mockReturnValueOnce(
    new Promise((r) => {
      resolve = r
    }),
  )
  const w = file()
  await w.setProps({ id: 'record-2' })
  await flushPromises()
  resolve(detail('record-1'))
  await flushPromises()
  await w.get('[aria-haspopup="dialog"]').trigger('click')
  expect(w.get('dialog').attributes('open')).toBeDefined()
  await w.setProps({ id: 'record-3' })
  expect(w.find('dialog').exists()).toBe(false)
  expect(api.del).not.toHaveBeenCalled()
  await flushPromises()
  await w.get('[aria-haspopup="dialog"]').trigger('click')
  await w.get('dialog .danger').trigger('click')
  expect(api.del).toHaveBeenCalledExactlyOnceWith('/api/v1/files/record-3/registration')
})

it('keeps a blocked reference registered and removes only after another confirmation', async () => {
  api.del.mockRejectedValueOnce({
    status: 409,
    body: { code: 'IN_USE', detail: 'profiles=0;files=1;jobs=0;workflows=0' },
  })
  const w = mount(ReferencesView, options())
  await flushPromises()
  const trigger = w.get('tbody .danger')
  await trigger.trigger('click')
  expect(api.del).not.toHaveBeenCalled()
  expect(w.get('dialog').text()).toContain('FASTA and index files stay on disk')
  await w.get('dialog .danger').trigger('click')
  await flushPromises()
  expect(w.get('dialog').text()).toContain('Linked files')
  expect(w.get('dialog').html()).not.toContain(privateData)
  await w.get('dialog button').trigger('click')
  await trigger.trigger('click')
  api.get.mockResolvedValue([])
  await w.get('dialog .danger').trigger('click')
  await flushPromises()
  expect(api.del.mock.calls).toEqual([['/api/v1/references/ref-1'], ['/api/v1/references/ref-1']])
  expect(w.find('dialog').exists()).toBe(false)
  expect(w.text()).not.toContain(privateData)
  expect(document.activeElement).toBe(w.get('.tabs button.active').element)
  expect(useApp().toasts[0].text).toContain('FASTA and indexes kept')
})
