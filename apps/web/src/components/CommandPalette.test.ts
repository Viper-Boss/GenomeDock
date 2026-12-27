// SPDX-License-Identifier: AGPL-3.0-only
import { it, expect, vi } from 'vitest'
import { mount, flushPromises } from '@vue/test-utils'
import { i18n } from '../i18n'
import CommandPalette from './CommandPalette.vue'
const mocks = vi.hoisted(() => ({ push: vi.fn(), get: vi.fn(), post: vi.fn() }))
vi.mock('../api/client', () => ({ api: mocks }))
vi.mock('vue-router', () => ({ useRouter: () => ({ push: mocks.push }) }))
it('opens archive history in either language using the keyboard', async () => {
  const lang = i18n.global.locale.value
  mocks.get.mockResolvedValue({ items: [] })
  const w = mount(CommandPalette, { global: { plugins: [i18n] } })
  try {
    for (const [locale, query] of [['zh-CN', '归档与复查'], ['en', 'Archives & checks']] as const) {
      i18n.global.locale.value = locale
      await w.get('input').setValue(query)
      expect(w.get('[role=option]').text()).toBe(query)
      await w.get('input').trigger('keydown', { key: 'Enter' })
      expect(mocks.push).toHaveBeenLastCalledWith('/jobs?group=archive')
      await w.get('input').setValue(locale==='en'?'SHA256SUMS':'换机复查')
      await w.get('input').trigger('keydown',{key:'Enter'})
      expect(mocks.push).toHaveBeenLastCalledWith('/convert?kind=pack_verify')
    }
  } finally {
    w.unmount()
    i18n.global.locale.value = lang
  }
})
it('opens study pages and jobs from the keyboard and discards stale file searches', async () => {
  vi.useFakeTimers()
  let release!: (data: unknown) => void
  const pending = new Promise((resolve) => (release = resolve))
  mocks.get.mockResolvedValue({ items: [{ title: 'simulated task', id: 'a' }] })
  mocks.post.mockReturnValueOnce(pending).mockResolvedValue({ items: [] })
  const w = mount(CommandPalette, { global: { plugins: [i18n] } })
  try {
    const box = w.get('input')
    await box.setValue('stale')
    await vi.advanceTimersByTimeAsync(220)
    expect(mocks.post).toHaveBeenCalledWith(
      '/api/v1/files/search',
      { page_size: 8, search: 'stale' },
      expect.any(AbortSignal),
    )
    expect(mocks.get.mock.calls.every(([url]) => !url.includes('stale'))).toBe(true)
    await box.setValue('GD110')
    expect(mocks.post.mock.calls[0][2].aborted).toBe(true)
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

it('distinguishes a rejected search from no results without echoing private details', async () => {
  vi.useFakeTimers()
  mocks.get.mockResolvedValue({ items: [] })
  mocks.post
    .mockRejectedValueOnce({ status: 422, body: { detail: 'secret-folder' } })
    .mockResolvedValue({ items: [] })
  const w = mount(CommandPalette, { global: { plugins: [i18n] } })
  try {
    const box = w.get('input')
    await box.setValue('secret-folder')
    expect(w.get('[role=listbox]').attributes('aria-busy')).toBe('true')
    expect(w.get('[role=status]').text()).toBe('')
    await vi.advanceTimersByTimeAsync(200)
    expect(w.get('[role=status]').text()).toMatch(/shorten|缩短/)
    expect(w.text()).not.toContain('secret-folder')
    await box.setValue('no-file-found')
    await vi.advanceTimersByTimeAsync(200)
    expect(w.get('[role=status]').text()).toBe(i18n.global.t('palette.noResult'))
    await box.setValue('')
    expect(w.get('[role=status]').text()).toBe('')
  } finally {
    w.unmount()
    vi.useRealTimers()
  }
})
