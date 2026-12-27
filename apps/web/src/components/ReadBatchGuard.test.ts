// SPDX-License-Identifier: AGPL-3.0-only
import { afterEach, beforeEach, expect, it } from 'vitest'
import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { createMemoryHistory, createRouter, isNavigationFailure } from 'vue-router'
import { i18n } from '../i18n'
import ReadBatchGuard from './ReadBatchGuard.vue'

enableAutoUnmount(afterEach)
const previous = i18n.global.locale.value
beforeEach(() => {
  i18n.global.locale.value = 'en'
})
afterEach(() => {
  i18n.global.locale.value = previous
})

async function screen() {
  const router = createRouter({
    history: createMemoryHistory(),
    routes: ['/convert', '/jobs', '/login'].map((path) => ({ path, component: { template: '<div/>' } })),
  })
  await router.push('/convert?kind=reads_pack')
  const w = mount(ReadBatchGuard, {
    props: { pending: true, sending: true },
    global: { plugins: [router, i18n] },
  })
  return { w, router }
}
it('preserves an in-flight list on stay and discards it only when explicitly leaving', async () => {
  const { w, router } = await screen()
  const first = router.push('/jobs')
  await flushPromises()
  expect(w.text()).toContain('Submission is in progress')
  await w.get('#batch-leave-stay').trigger('click')
  expect(isNavigationFailure(await first)).toBe(true)
  expect(router.currentRoute.value.path).toBe('/convert')
  expect(w.emitted('discard')).toBeUndefined()
  const next = router.push('/convert?kind=instrument_zip')
  await flushPromises()
  await w.get('#batch-leave-confirm').trigger('click')
  await next
  expect(router.currentRoute.value.query.kind).toBe('instrument_zip')
  expect(w.emitted('discard')).toHaveLength(1)
})
it('does not hold up a session logout when another navigation is awaiting confirmation', async () => {
  const { w, router } = await screen()
  const first = router.push('/jobs')
  await flushPromises()
  expect(w.find('#batch-leave-confirm').exists()).toBe(true)
  await router.replace('/login')
  expect(isNavigationFailure(await first)).toBe(true)
  expect(router.currentRoute.value.path).toBe('/login')
  expect(w.find('#batch-leave-confirm').exists()).toBe(false)
})
it('unblocks the page when the list is settled or the view disappears', async () => {
  const { w, router } = await screen()
  const unload = () => window.dispatchEvent(new Event('beforeunload', { cancelable: true }))
  expect(unload()).toBe(false)
  await w.setProps({ pending: false, sending: false })
  expect(unload()).toBe(true)
  await router.push('/jobs')
  expect(router.currentRoute.value.path).toBe('/jobs')
  await w.setProps({ pending: true })
  const moving = router.push('/convert')
  await flushPromises()
  w.unmount()
  expect(unload()).toBe(true)
  expect(isNavigationFailure(await moving)).toBe(true)
})
