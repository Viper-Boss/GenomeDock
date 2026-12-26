// SPDX-License-Identifier: AGPL-3.0-only
import { createApp, h, nextTick } from 'vue'
import { expect, it, vi } from 'vitest'
import { i18n } from '../i18n'
import ProfilesView from './ProfilesView.vue'
const mocks = vi.hoisted(() => ({ post: vi.fn(), get: vi.fn() }))
vi.mock('../api/client', () => ({ api: mocks, errorText: () => 'error' }))

it('does not reopen a profile by default or leak a late response into another notebook', async () => {
  const d = { reference_id: 'r', sequences: [{ chr: 'chr1', length: 42, clinical: false }], notes: [] }
  let release!: (v: unknown) => void
  const pending = new Promise((resolve) => {
    release = resolve
  })
  mocks.get.mockImplementation(async (path: string) => (path.includes('/files?') ? { items: [], total: 0 } : []))
  mocks.post.mockImplementation(async (_url: string, q: { id: string; action: string }) => {
    if (q.action === 'list') return ['a', 'b'].map((id) => ({ id, alias: id, active: true }))
    if (q.action === 'open') return q.id === 'a' ? pending : d
    throw Error('Unexpected action')
  })
  const app = createApp(ProfilesView).use(i18n)
  app.component('RouterLink', () => h('a'))
  const host = document.createElement('div')
  app.mount(host)
  try {
    const choose = async (id: string) => {
      const el = host.querySelector<HTMLSelectElement>('#profile-choice')!
      el.value = id
      el.dispatchEvent(new Event('change'))
      await nextTick()
    }
    await vi.waitFor(() => expect(host.querySelector<HTMLSelectElement>('#profile-choice')?.disabled).toBe(false))
    expect(mocks.post).toHaveBeenCalledTimes(1)
    await choose('a')
    await choose('b')
    await vi.waitFor(() => expect(host.querySelector('h2')?.textContent).toBe('b'))
    release({ ...d, notes: [{ target: { kind: 'journal' }, body: 'PRIVATE_A', favorite: true }] })
    await new Promise((r) => setTimeout(r, 1))
    expect(host.textContent).not.toContain('PRIVATE_A')
    await choose('')
    expect(host.querySelector('.desk')).toBeNull()
  } finally {
    app.unmount()
  }
})
