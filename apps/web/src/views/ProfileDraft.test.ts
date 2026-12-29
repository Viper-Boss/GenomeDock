// SPDX-License-Identifier: AGPL-3.0-only
import { mount, flushPromises } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import { createRouter, createMemoryHistory, RouterView } from 'vue-router'
import { beforeEach, expect, it, vi } from 'vitest'
import ProfilesView from './ProfilesView.vue'
import { profileError, profileMessage } from '../components/profileError'

const api = vi.hoisted(() => ({ post: vi.fn(), get: vi.fn() }))
vi.mock('../api/client', () => ({ api }))
const sample = {
  target: { kind: 'variant', chr: 'chr1', pos: 1, reference: 'A', alt: 'T' },
  body: 'saved note',
  favorite: true,
  updated: '2025-01-03',
}
const journal = { target: { kind: 'journal' }, body: 'entry', favorite: false, updated: '2025-01-01' }
const failure = {
  status: 500,
  body: { message_en: 'LEAK_RAW', message_zh: 'LEAK_TEXT', detail: 'LEAK_PATH', code: 'LEAK_CODE' },
}
beforeEach(() => {
  vi.resetAllMocks()
  api.get.mockImplementation(async (url: string) => (url.includes('/files?') ? { items: [], total: 0 } : []))
  api.post.mockImplementation(async (_url: string, q: { action: string; id: string }) => {
    if (q.action === 'list') return ['a', 'b'].map((id) => ({ id, alias: id, active: true }))
    if (q.action === 'open')
      return {
        reference_id: 'ref',
        sequences: [{ chr: 'chr1', length: 8, clinical: false }],
        notes: q.id === 'a' ? [sample, journal] : [],
      }
    throw Error('Unexpected action')
  })
})
async function openDesk(lang = 'en') {
  const i18n = createI18n({
    legacy: false,
    locale: lang,
    messages: { [lang]: { nav: { watch: 'Review', locus: 'Locus' } } },
  })
  const view = mount(ProfilesView, { global: { plugins: [i18n], stubs: { RouterLink: true } } })
  await flushPromises()
  await view.get('#profile-choice').setValue('a')
  await flushPromises()
  return view
}
it('locks notebook changes and profile transitions during writes, then isolates the next profile', async () => {
  const view = await openDesk()
  try {
    const choice = view.get('#profile-choice')
    await view.get('#note-journal').trigger('click')
    const text = view.get('#research-note')
    await text.setValue('kept')
    expect(choice.attributes('disabled')).toBeDefined()
    expect(view.get('.journal article button').attributes('disabled')).toBeDefined()
    const attemptLeave = new Event('beforeunload', { cancelable: true })
    window.dispatchEvent(attemptLeave)
    expect(attemptLeave.defaultPrevented).toBe(true)
    let finish!: (notes: unknown) => void
    api.post.mockImplementationOnce(
      () =>
        new Promise((resolve) => {
          finish = resolve
        }),
    )
    await view.get('.journal form').trigger('submit')
    expect(text.attributes('disabled')).toBeDefined()
    expect(view.get('#note-cancel').attributes('disabled')).toBeDefined()
    const el = choice.element as HTMLSelectElement
    el.value = 'b'
    el.dispatchEvent(new Event('change'))
    expect(el.value).toBe('a')
    await view.get('.journal form').trigger('submit')
    expect(api.post).toHaveBeenCalledTimes(3)
    expect(api.post.mock.calls[2][1]).toEqual({
      action: 'save',
      id: 'a',
      target: journal.target,
      body: 'kept',
      favorite: false,
    })
    finish([sample, { ...journal, body: 'kept' }])
    await flushPromises()
    expect(view.find('#research-note').exists()).toBe(false)
    expect(choice.attributes('disabled')).toBeUndefined()
    expect(view.text()).toContain('kept')
    await choice.setValue('b')
    await flushPromises()
    expect(view.get('.desk h2').text()).toBe('b')
    expect(view.text()).not.toContain('kept')
    const after = new Event('beforeunload', { cancelable: true })
    window.dispatchEvent(after)
    expect(after.defaultPrevented).toBe(false)
  } finally {
    view.unmount()
  }
})
it('preserves text and bookmark on a failed save, and requires deliberate discard', async () => {
  const view = await openDesk('zh-CN')
  try {
    await view.get('#note-journal').trigger('click')
    const editor = view.get('#research-note')
    const favorite = view.get('.journal form input')
    await editor.setValue('修改未保存')
    await favorite.setValue(true)
    api.post.mockRejectedValueOnce(failure)
    await view.get('.journal form').trigger('submit')
    await flushPromises()
    expect(view.get('[role=alert]').text()).toContain('本地服务')
    expect(view.text()).not.toContain('LEAK')
    expect((editor.element as HTMLTextAreaElement).value).toBe('修改未保存')
    expect((favorite.element as HTMLInputElement).checked).toBe(true)
    expect(editor.attributes('disabled')).toBeUndefined()
    await view.get('#note-cancel').trigger('click')
    expect(view.get('#note-cancel').text()).toContain('确认放弃')
    await editor.setValue('编辑后重新确认')
    expect(view.get('#note-cancel').text()).toBe('取消')
    await view.get('#note-cancel').trigger('click')
    await view.get('#note-cancel').trigger('click')
    expect(view.find('#research-note').exists()).toBe(false)
    expect(view.get('#profile-choice').attributes('disabled')).toBeUndefined()
  } finally {
    view.unmount()
  }
})
it('blocks leaving during deletion and requires fresh confirmation after failure', async () => {
  const view = await openDesk()
  try {
    await view.get('#note-journal').trigger('click')
    const remove = view.get('.journal form button:last-child')
    await remove.trigger('click')
    expect(remove.text()).toBe('Confirm delete')
    let fail!: (reason: unknown) => void
    api.post.mockImplementationOnce(
      () =>
        new Promise((_, reject) => {
          fail = reject
        }),
    )
    await remove.trigger('click')
    expect(api.post.mock.calls[2][1]).toEqual({ action: 'remove', target: journal.target, id: 'a' })
    expect(view.get('#profile-choice').attributes('disabled')).toBeDefined()
    expect(view.get('#note-journal').attributes('disabled')).toBeDefined()
    fail(failure)
    await flushPromises()
    expect(remove.text()).toBe('Delete')
    expect((view.get('#research-note').element as HTMLTextAreaElement).value).toBe('entry')
    expect(view.text()).not.toContain('LEAK')
    expect(view.get('[role=alert]').text()).toContain('local service')
  } finally {
    view.unmount()
  }
})
it.each([401, 403])('clears protected contents when access expires (%i)', async (status) => {
  const view = await openDesk()
  try {
    await view.get('#note-journal').trigger('click')
    await view.get('#research-note').setValue('private draft')
    api.post.mockRejectedValueOnce({ ...failure, status })
    await view.get('.journal form').trigger('submit')
    await flushPromises()
    expect(view.find('.desk').exists()).toBe(false)
    expect(view.text()).not.toMatch(/LEAK|private draft|saved note/)
    expect(view.get('[role=alert]').text()).toContain('access denied')
    expect(view.get('#profile-choice').attributes('disabled')).toBeUndefined()
  } finally {
    view.unmount()
  }
})
it('keeps alias input on profile mutation failure and only exposes allowlisted advice', async () => {
  const view = await openDesk()
  try {
    await view.get('.manager button').trigger('click')
    await view.get('#profile-alias').setValue('new alias')
    api.post.mockRejectedValueOnce({ ...failure, status: 409 })
    await view.get('.manager form').trigger('submit')
    await flushPromises()
    expect(view.get('[role=alert]').text()).toContain('alias')
    expect(view.text()).not.toContain('LEAK')
    expect((view.get('#profile-alias').element as HTMLInputElement).value).toBe('new alias')
    expect(profileMessage(profileError(new Error('LEAK')), 'en')).not.toContain('LEAK')
  } finally {
    view.unmount()
  }
})
it('blocks in-app navigation while dirty, except logout', async () => {
  const router = createRouter({
    history: createMemoryHistory(),
    routes: [
      { path: '/profiles', component: ProfilesView },
      { path: '/login', component: { template: '<p>Login</p>' } },
      { path: '/personal', component: { template: '<p>Personal</p>' } },
    ],
  })
  const i18n = createI18n({
    legacy: false,
    locale: 'en',
    messages: { en: { nav: { watch: 'Review', locus: 'Locus' } } },
  })
  await router.push('/profiles')
  const app = mount(RouterView, { global: { plugins: [router, i18n] } })
  try {
    await flushPromises()
    await app.get('#profile-choice').setValue('a')
    await flushPromises()
    await app.get('#note-journal').trigger('click')
    await app.get('#research-note').setValue('keep me')
    await router.push('/personal')
    await flushPromises()
    expect(router.currentRoute.value.path).toBe('/profiles')
    expect(app.get('[role=alert]').text()).toContain('before leaving')
    expect((app.get('#research-note').element as HTMLTextAreaElement).value).toBe('keep me')
    await router.push('/login')
    await flushPromises()
    expect(app.find('.desk').exists()).toBe(false)
    expect(router.currentRoute.value.path).toBe('/login')
  } finally {
    app.unmount()
  }
})
