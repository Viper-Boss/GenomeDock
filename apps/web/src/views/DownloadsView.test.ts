// SPDX-License-Identifier: AGPL-3.0-only
import { flushPromises, mount } from '@vue/test-utils'
import { createPinia } from 'pinia'
import { beforeEach, expect, it, vi } from 'vitest'
import { i18n } from '../i18n'
import { useApp } from '../stores/app'
import { useLive } from '../stores/live'
import type { DownloadsView as Snapshot } from '../api/types'
import DownloadsView from './DownloadsView.vue'

const { get, post, put } = vi.hoisted(() => ({ get: vi.fn(), post: vi.fn(), put: vi.fn() }))
vi.mock('../api/client', () => ({ api: { get, post, put }, errorText: String, requestId: () => 'once' }))
vi.mock('../utils/desktop', () => ({ thunderAvailable: async () => false }))
vi.mock('vue-router', () => ({ useRouter: () => ({ push: vi.fn() }) }))

beforeEach(() => { vi.resetAllMocks() })

async function show(blocked: boolean) {
  const pinia = createPinia()
  const app = useApp(pinia)
  const live = useLive(pinia)
  app.toast = vi.fn()
  const snapshot = {
    items: ['magnet', 'torrent', 'http'].map(source_kind => ({
      id: source_kind, name: 'synthetic', source_kind, status: 'paused',
      quota_paused: source_kind === 'torrent', completed_bytes: 0, connections: 0,
    })),
    engine: { running: true, dht_enabled: false },
    speed_history: [],
    quota: {
      reached: false, bt_blocked: blocked, used_bytes: 42, quota_bytes: 16426,
      remaining_bytes: 16384, effective_upload_bps: blocked ? 1 : 400, timezone: '+08:00',
    },
  } as unknown as Snapshot
  get.mockImplementation(async (path: string) => {
    if (path.endsWith('/catalog')) return []
    if (path.endsWith('/settings/downloads')) return { daily_upload_quota: 0, auto_resume_next_day: true }
    return snapshot
  })
  const view = mount(DownloadsView, {
    global: { plugins: [pinia, i18n], stubs: { RouterLink: true, LineChart: true, Modal: true } },
  })
  await flushPromises()
  return { view, live, snapshot }
}

it('reserves the remaining margin without blocking HTTP or silently enabling resumption', async () => {
  const { view } = await show(true)
  expect(view.get('[data-test=quota-left]').text()).toContain('16.0 KiB')
  expect(view.get('[data-test=quota-blocked]').text()).toContain('16 KiB')
  expect(view.find('[data-test=quota-rate]').exists()).toBe(false)
  const rows = view.findAll('.dl')
  const buttons = rows.map(row => row.get('.da button').element as HTMLButtonElement)
  expect(buttons.map(button => button.disabled)).toEqual([true, true, false])
  expect(post).not.toHaveBeenCalled()
  await rows[1].get('.da button:not(.icon-only)').trigger('click')
  expect(post).toHaveBeenCalledWith('/api/v1/downloads/torrent/pause')
  expect(post).toHaveBeenCalledTimes(1)
  view.unmount()
})

it('displays the effective upload rate and live peer-discovery state, including upgraded engines', async () => {
  const { view, snapshot, live } = await show(false)
  expect(view.get('[data-test=quota-rate]').text()).toContain('400 B/s')
  expect(view.find('[data-test=dht-active]').exists()).toBe(false)
  live.downloads = { ...snapshot, engine: { ...snapshot.engine, dht_enabled: true } }
  await flushPromises()
  expect(view.get('[data-test=dht-active]').text()).toContain('DHT')
  expect(post).not.toHaveBeenCalled()
  view.unmount()
})

it('does not interpret an empty custom daily quota as an explicit unlimited choice', async () => {
  const { view } = await show(false)
  await view.get('.tabs button:last-child').trigger('click')
  await view.get('.grid2 select').setValue('custom')
  await view.get('input[placeholder="GiB"]').setValue('')
  await view.get('.stack > .card .btn.primary').trigger('click')
  expect(put).not.toHaveBeenCalled()
  await view.get('.grid2 select').setValue('unlimited')
  await view.get('.stack > .card .btn.primary').trigger('click')
  expect(put).toHaveBeenCalledWith('/api/v1/settings/downloads', expect.objectContaining({ daily_upload_quota: null }))
  view.unmount()
})
