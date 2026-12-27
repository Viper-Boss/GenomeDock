// SPDX-License-Identifier: AGPL-3.0-only
import { createApp, nextTick } from 'vue'
import { createMemoryHistory, createRouter } from 'vue-router'
import { expect, it, vi } from 'vitest'
import { i18n } from '../i18n'
import PersonalView from './PersonalView.vue'
vi.mock('../components/personal/LocusCard.vue', () => ({
  default: {
    emits: ['compare'],
    template: `<button id="send" @click="$emit('compare',{assembly:'GRCh38',chr:'chr12',pos:6789,reference:'A',alt:'G',alias:'private',gt:'1/1'})">send</button>`,
  },
}))
vi.mock('../components/personal/EvidenceChanges.vue', () => ({
  default: { props: ['locus'], template: '<output>{{ JSON.stringify(locus) }}</output>' },
}))
vi.mock('../components/personal/DeliveryCheck.vue', () => ({ default: { template: '<div id="delivery"/>' } }))
it('hands only locus fields to the next panel, keeps them out of URLs, and forgets them on reset or departure', async () => {
  const router = createRouter({
    history: createMemoryHistory(),
    routes: [{ path: '/personal', component: PersonalView }],
  })
  await router.push('/personal?tab=invalid')
  const app = createApp(PersonalView).use(router).use(i18n)
  const host = document.createElement('div')
  app.mount(host)
  try {
    expect(host.querySelector('#delivery')).toBeTruthy()
    for (const reset of [true, false]) {
      await router.replace('/personal?tab=locus')
      await nextTick()
      host.querySelector<HTMLButtonElement>('#send')!.click()
      await vi.waitFor(() => expect(host.querySelector('output')?.textContent).toBeTruthy())
      expect(router.currentRoute.value.fullPath).toBe('/personal?tab=changes')
      expect(JSON.parse(host.querySelector('output')!.textContent!)).toEqual({
        assembly: 'GRCh38',
        chr: 'chr12',
        pos: 6789,
        reference: 'A',
        alt: 'G',
      })
      if (reset) host.querySelector<HTMLButtonElement>('#personal-clear')!.click()
      else {
        await router.replace('/personal')
        await router.replace('/personal?tab=changes')
      }
      await nextTick()
      expect(host.querySelector('output')!.textContent).toBe('')
    }
  } finally {
    app.unmount()
  }
})

vi.mock('../components/personal/CoverageGaps.vue', () => ({
  default: { template: '<div id="coverage"><input /></div>' },
}))
vi.mock('../components/personal/WatchReview.vue', () => ({
  default: { template: '<div id="watch"><input /></div>' },
}))
vi.mock('../components/personal/YearReview.vue', () => ({
  default: { template: '<div id="annual"><input /></div>' },
}))
it('resets each panel on leaving, and never mounts the annual view for an unknown tab', async () => {
  const router = createRouter({
    history: createMemoryHistory(),
    routes: [{ path: '/personal', component: PersonalView }],
  })
  await router.push('/personal')
  const app = createApp(PersonalView).use(i18n).use(router)
  const host = document.createElement('div')
  app.mount(host)
  try {
    for (const id of ['annual', 'coverage', 'watch', 'coverage', 'annual']) {
      await router.replace({ path: '/personal', query: { tab: id } })
      await nextTick()
      const input = host.querySelector<HTMLInputElement>('#' + id + ' input')!
      expect(input.value).toBe('')
      input.value = 'sensitive'
      expect(host.querySelector('nav a[aria-current]')?.id).toBe('personal-' + id)
      expect(host.querySelectorAll('.panel input')).toHaveLength(1)
    }
    await router.replace('/personal?tab=not-a-page')
    await nextTick()
    expect(host.querySelector('#delivery')).toBeTruthy()
    expect(host.querySelector('input')).toBeNull()
  } finally {
    app.unmount()
  }
})
