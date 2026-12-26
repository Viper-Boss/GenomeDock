// SPDX-License-Identifier: AGPL-3.0-only
import { it, expect, vi } from 'vitest'
import { mount, flushPromises } from '@vue/test-utils'
import { i18n } from '../i18n'
import CommandPalette from './CommandPalette.vue'
const mocks = vi.hoisted(() => ({ push: vi.fn(), get: vi.fn() }))
vi.mock('../api/client', () => ({ api: mocks }))
vi.mock('vue-router', () => ({ useRouter: () => ({ push: mocks.push }) }))
it('opens study pages and jobs from the keyboard and discards stale file searches', async () => {
  vi.useFakeTimers()
  let release!: (data: unknown) => void
  const pending = new Promise((resolve) => (release = resolve))
  mocks.get.mockImplementation(async (url: string) =>
    url.includes('/jobs?')
      ? { items: [{ title: 'simulated task', id: 'a' }] }
      : url.includes('stale')
        ? pending
        : { items: [] },
  )
  const w = mount(CommandPalette, { global: { plugins: [i18n] } })
  try {
    const box = w.get('input')
    await box.setValue('stale')
    await vi.advanceTimersByTimeAsync(220)
    await box.setValue('GD110')
    release({ items: [{ display_name: 'expired', id: 'old' }] })
    await flushPromises()
    expect(w.text()).not.toContain('expired')
    await box.trigger('keydown', { key: 'Enter' })
    expect(mocks.push).toHaveBeenCalledWith('/kinship')
    await box.setValue('simulated')
    await box.trigger('keydown', { key: 'Enter' })
    expect(mocks.push).toHaveBeenCalledWith('/jobs?id=a')
    await box.setValue('height')
    await box.trigger('keydown', { key: 'Enter' })
    expect(mocks.push).toHaveBeenCalledWith('/traits')
  } finally {
    w.unmount()
    vi.useRealTimers()
  }
})
