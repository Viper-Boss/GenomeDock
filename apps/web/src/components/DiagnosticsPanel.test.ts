// SPDX-License-Identifier: AGPL-3.0-only
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { createPinia, setActivePinia } from 'pinia'
import { createMemoryHistory, createRouter } from 'vue-router'
import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import type { About, UsageStatus } from '../api/types'
import { i18n } from '../i18n'
import { useApp } from '../stores/app'
import { useLive } from '../stores/live'
import SettingsView from '../views/SettingsView.vue'
import { diagnosticBundle } from './diagnosticBundle'

const api = vi.hoisted(() => ({ get: vi.fn(), post: vi.fn(), put: vi.fn() }))
vi.mock('../api/client', () => ({ api, errorText: String }))
const original = i18n.global.locale.value
const secret = 'never-include/血样.vcf?api_key=private'
const test = (id: string) => '[data-test="diagnostics-' + id + '"]'

function sample() {
  const engine = (name: string, version: string) => ({
    ok: true, name, source: 'managed', version, detail: secret, error: secret, path: secret,
  })
  return {
    name: secret, source_url: secret, version: '0.1.5', mode: 'server', platform: 'fnOS aarch64',
    schema_version: 14, license: secret, copyright: secret, log: secret,
    engines: {
      samtools: engine('samtools', '1.24'),
      bcftools: { ...engine('bcftools', secret), source: secret },
      minimap2: engine('minimap2', '2.31-r1302'),
      tabix: { ...engine('tabix', '1.22'), ok: false },
      bgzip: engine(secret, '1.0'),
      aria2c: engine('aria2c', '1.37.0'),
      ...{ private: engine(secret, secret) },
    },
  } satisfies About & Record<string, unknown>
}

async function render() {
  const store = createPinia()
  setActivePinia(store)
  const app = useApp()
  app.auth = { mode: 'server', username: secret, setup_required: false, authenticated: true }
  app.about = sample()
  app.usage = { address: secret, rpc_node: secret, public_key: secret, offline: true } as UsageStatus
  const router = createRouter({
    history: createMemoryHistory(),
    routes: [{ path: '/settings', component: SettingsView }],
  })
  await router.push('/settings?tab=diagnostics')
  const w = mount(SettingsView, {
    global: { plugins: [store, router, i18n], stubs: { PathPicker: true, UsagePanel: true } },
  })
  await flushPromises()
  return { app, w, live: useLive() }
}

enableAutoUnmount(afterEach)
beforeEach(() => {
  vi.resetAllMocks()
  i18n.global.locale.value = 'en'
  api.get.mockResolvedValue({})
})
afterEach(() => {
  vi.useRealTimers()
  vi.restoreAllMocks()
  vi.unstubAllGlobals()
  i18n.global.locale.value = original
})

it('only projects explicit fields and approved tools, never raw payloads or custom labels', () => {
  const input = sample()
  const expanded = diagnosticBundle(input, true, false, 'engines')
  expect(expanded).not.toContain('private')
  expect(expanded).not.toContain(secret)
  const bundle = JSON.parse(expanded)
  expect(bundle.platform).toBe('fnOS aarch64')
  expect(bundle.engines).toHaveLength(6)
  expect(bundle.engines[0]).toEqual({ name: 'samtools', ok: true, version: '1.24', source: 'managed' })
  expect(bundle.engines[1]).toEqual({ name: 'bcftools', ok: true, version: null, source: null })
  expect(bundle.engines[2].version).toBe('2.31-r1302')
  expect(bundle.engines[3].ok).toBeNull()
  expect(bundle.engines[4].ok).toBe(false)
  const basic = JSON.parse(diagnosticBundle(input, true, false, 'basic'))
  expect(basic).toEqual({
    format: 'GenomeDock.Diagnostics.1', app_version: '0.1.5', mode: 'server', database_schema: 14,
    offline_mode: true, event_stream_connected: false,
  })
})

it('fails closed on unexpected types, executable values, custom platform labels and missing engines', () => {
  const unsafe = { toJSON: () => secret, valueOf: () => 5, toString: () => '1.23' }
  const input = {
    ...sample(), mode: unsafe, platform: 'Docker ' + secret, version: unsafe, schema_version: unsafe,
    engines: { samtools: { name: 'samtools', ok: 'true', version: unsafe }, minimap2: null },
  } as unknown as About
  const text = diagnosticBundle(input, 'true', 1, 'engines')
  expect(text).not.toContain(secret)
  const data = JSON.parse(text)
  expect(data).toMatchObject({
    app_version: null, mode: null, database_schema: null, platform: null, offline_mode: null,
    event_stream_connected: null,
  })
  expect(data.engines.every((e: { ok: unknown }) => e.ok === null)).toBe(true)
  const minimal = { ...sample(), get engines(): never { throw Error('unexpected access') } }
  expect(diagnosticBundle(minimal, true, true, 'basic')).not.toContain('engines')
  expect(diagnosticBundle(minimal, true, true, 'other' as 'engines')).not.toContain('engines')
})

it('opens from a direct link without fetching settings, sessions, probes or export data', async () => {
  const { w, live, app } = await render()
  const preview = () => w.get(test('preview')).text()
  const save = () => w.get<HTMLButtonElement>(test('save')).element
  const check = () => w.get<HTMLInputElement>(test('check'))
  expect(w.get('.tabs .active').text()).toBe('Diagnostics')
  expect(w.get<HTMLInputElement>(test('basic')).element.checked).toBe(true)
  expect(save().disabled).toBe(true)
  expect(preview()).not.toContain('engines')
  await check().setValue(true)
  expect(save().disabled).toBe(false)
  await w.get(test('engines')).setValue()
  expect(save().disabled).toBe(true)
  expect(preview()).toContain('minimap2')
  expect(w.html()).not.toContain(secret)
  await check().setValue(true)
  live.connected = false
  await flushPromises()
  expect(save().disabled).toBe(true)
  expect(w.text()).toContain('Preview changed')
  await check().setValue(true)
  app.about!.engines.samtools.ok = false
  await flushPromises()
  expect(save().disabled).toBe(true)
  i18n.global.locale.value = 'zh-CN'
  await flushPromises()
  expect(w.text()).toContain('本地诊断包')
  expect(w.get(test('save')).text()).toBe('导出 JSON')
  expect(api.get).not.toHaveBeenCalled()
  expect(api.post).not.toHaveBeenCalled()
  expect(api.put).not.toHaveBeenCalled()
  await w.findAll('.tabs button').find(b => b.text() === '存储')!.trigger('click')
  await flushPromises()
  expect(api.get).toHaveBeenCalledWith('/api/v1/settings/storage')
  expect(api.get).toHaveBeenCalledWith('/api/v1/account/sessions')
})

it('drops the preview on session loss and never carries consent to another session', async () => {
  const { w, app } = await render()
  await w.get(test('engines')).setValue()
  await w.get(test('check')).setValue(true)
  app.auth = null
  await flushPromises()
  expect(w.find(test('preview')).exists()).toBe(false)
  expect(w.find(test('save')).exists()).toBe(false)
  app.auth = { mode: 'server', setup_required: false, authenticated: true }
  await flushPromises()
  expect(w.get<HTMLInputElement>(test('basic')).element.checked).toBe(true)
  expect(w.get<HTMLInputElement>(test('check')).element.checked).toBe(false)
})

it('saves the exact reviewed JSON to one local file and releases the blob URL', async () => {
  const { w } = await render()
  vi.useFakeTimers()
  const create = vi.fn(() => 'blob:local')
  const revoke = vi.fn()
  vi.stubGlobal('URL', class extends URL {
    static createObjectURL = create
    static revokeObjectURL = revoke
  })
  const click = vi.spyOn(HTMLAnchorElement.prototype, 'click').mockImplementation(() => {})
  await w.get(test('engines')).setValue()
  await w.get(test('check')).setValue(true)
  expect(create).not.toHaveBeenCalled()
  const expected = w.get(test('preview')).element.textContent
  await w.get(test('save')).trigger('click')
  expect(click).toHaveBeenCalledTimes(1)
  const anchor = click.mock.instances[0] as unknown as HTMLAnchorElement
  expect(anchor.download).toBe('GenomeDock-Diagnostics.json')
  expect(anchor.href).toBe('blob:local')
  expect(w.text()).toContain('Save requested')
  expect(w.get<HTMLButtonElement>(test('save')).element.disabled).toBe(true)
  vi.advanceTimersByTime(1000)
  expect(revoke).toHaveBeenCalledExactlyOnceWith('blob:local')
  vi.useRealTimers()
  const file = vi.mocked(URL.createObjectURL).mock.calls[0][0] as Blob
  expect(file.type).toBe('application/json;charset=utf-8')
  const text = await new Promise((resolve, reject) => {
    const reader = new FileReader()
    reader.onload = () => resolve(reader.result)
    reader.onerror = reject
    reader.readAsText(file)
  })
  expect(text).toBe(expected)
  expect(api.get).not.toHaveBeenCalled()
  expect(api.post).not.toHaveBeenCalled()
})

it('cleans up failed downloads and reports a generic local error', async () => {
  const { w } = await render()
  vi.useFakeTimers()
  const revoke = vi.fn()
  vi.stubGlobal('URL', class extends URL {
    static createObjectURL = () => 'blob:local'
    static revokeObjectURL = revoke
  })
  vi.spyOn(HTMLAnchorElement.prototype, 'click').mockImplementation(() => { throw Error(secret) })
  await w.get(test('check')).setValue(true)
  await w.get(test('save')).trigger('click')
  expect(w.get('[role=alert]').text()).toContain('Could not start')
  expect(w.html()).not.toContain(secret)
  vi.advanceTimersByTime(1000)
  expect(revoke).toHaveBeenCalledExactlyOnceWith('blob:local')
})
