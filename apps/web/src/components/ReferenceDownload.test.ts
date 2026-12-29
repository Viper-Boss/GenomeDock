// SPDX-License-Identifier: AGPL-3.0-only
import { mount, flushPromises } from '@vue/test-utils'
import { createPinia } from 'pinia'
import { beforeEach, expect, it, vi } from 'vitest'
import type { CatalogEntry, UsageStatus } from '../api/types'
import { i18n } from '../i18n'
import { useApp } from '../stores/app'
import ReferenceDownload from './ReferenceDownload.vue'

const { get, post } = vi.hoisted(() => ({ get: vi.fn(), post: vi.fn() }))
vi.mock('../api/client', () => ({ api: { get, post }, errorText: String, requestId: () => 'once' }))

function show(torrent = true) {
  const pinia = createPinia()
  const app = useApp(pinia)
  app.auth = { mode: 'server', authenticated: true, setup_required: false }
  app.toast = vi.fn()
  const entry = { id: 'ref', name: 'test', has_torrent: torrent,
    checksum: { algo: 'sha256', value: 'a'.repeat(64), source_url: null } } as CatalogEntry
  const view = mount(ReferenceDownload, {
    props: { entry },
    global: {
      plugins: [pinia, i18n],
      stubs: { Modal: { template: '<div><slot/><slot name="footer"/><button id="close" @click="$emit(\'close\')" /></div>' } },
    },
  })
  const click = async (selector = 'button') => { await view.get(selector).trigger('click'); await flushPromises() }
  return { app, view, click, entry }
}

const bt = '[data-test="reference-bt"]'
const confirm = '[data-test="reference-confirm"]'
const expected = (allow = false) => ({
  resource_id: 'ref', client_request_id: 'once', allow_reference_bt: allow, force_http: !allow,
})
beforeEach(() => {
  vi.resetAllMocks()
  get.mockImplementation(async (path: string) => path.endsWith('today') ? { bt_blocked: false } : { prefer_bt: true })
  post.mockResolvedValue({})
})

it('requires manual import when the catalog has no checksum, including after opening consent', async () => {
  const { click, view, entry } = show()
  await click()
  expect(view.find(confirm).exists()).toBe(true)
  await view.setProps({ entry: { ...entry, checksum: null } })
  expect(view.find(confirm).exists()).toBe(false)
  expect(view.get('button').attributes('disabled')).toBeDefined()
  await click()
  expect(post).not.toHaveBeenCalled()
})

it('never requests BT when there is no published torrent', async () => {
  const { click, view } = show(false)
  await click()
  expect(get).not.toHaveBeenCalled()
  expect(post).toHaveBeenCalledWith('/api/v1/references/download', expected(), expect.any(AbortSignal))
  view.unmount()
})

it.each(['allowed', 'disabled', 'failed', 'quota', 'unknown'])('requires explicit consent even with settings %s', async mode => {
  if (mode === 'quota') get.mockResolvedValueOnce({ prefer_bt: true }).mockResolvedValueOnce({ bt_blocked: true, reached: false })
  if (mode === 'unknown') get.mockResolvedValueOnce({ prefer_bt: true }).mockResolvedValueOnce({})
  if (mode === 'disabled') get.mockResolvedValue({ prefer_bt: false })
  if (mode === 'failed') get.mockRejectedValue(new Error('do not display'))
  const { click, view } = show()
  await click()
  expect(view.find(bt).exists()).toBe(mode === 'allowed')
  expect(view.text()).not.toContain('do not display')
  expect(post).not.toHaveBeenCalled()
  await click(confirm)
  expect(post.mock.calls[0][1]).toEqual(expected())
  view.unmount()
})

it('grants permission only once and keeps cancellation local', async () => {
  const { click, view } = show()
  await click()
  await view.get(bt).setValue(true)
  await click('#close')
  expect(post).not.toHaveBeenCalled()
  await click()
  expect((view.get(bt).element as HTMLInputElement).checked).toBe(false)
  await view.get(bt).setValue(true)
  await click(confirm)
  expect(post.mock.calls[0][1]).toEqual(expected(true))
  await click()
  await click(confirm)
  expect(post.mock.calls[1][1]).toEqual(expected())
  expect(view.emitted('started')).toHaveLength(2)
  view.unmount()
})

it.each(['offline', 'switch', 'signout'])('revokes the pending choice on %s', async state => {
  const { app, click, entry, view } = show()
  await click()
  await view.get(bt).setValue(true)
  if (state === 'offline') app.usage = { offline: true } as UsageStatus
  if (state === 'switch') await view.setProps({ entry: { ...entry, id: 'other' } })
  if (state === 'signout') app.auth = null
  await flushPromises()
  expect(view.find(confirm).exists()).toBe(false)
  expect(post).not.toHaveBeenCalled()
  view.unmount()
})
