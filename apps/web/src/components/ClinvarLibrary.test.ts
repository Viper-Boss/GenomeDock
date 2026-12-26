// SPDX-License-Identifier: AGPL-3.0-only
import { expect, it, vi } from 'vitest'
import { createApp, nextTick } from 'vue'
import { createPinia } from 'pinia'
import ClinvarLibrary from './ClinvarLibrary.vue'
import { useApp } from '../stores/app'
import { i18n } from '../i18n'
import type { UsageStatus } from '../api/types'

const mocks = vi.hoisted(() => ({ get: vi.fn(), post: vi.fn(), push: vi.fn() }))
vi.mock('../api/client', () => ({ api: { get: mocks.get, post: mocks.post }, requestId: () => 'test-id' }))
vi.mock('vue-router', () => ({ useRouter: () => ({ push: mocks.push }) }))

it('only asks for a public release after an explicit click while online', async () => {
  mocks.get.mockResolvedValue([])
  mocks.post.mockResolvedValue({ id:'update-id' })
  const pinia = createPinia()
  const app = createApp(ClinvarLibrary).use(pinia).use(i18n)
  const state = useApp(pinia)
  const host = document.createElement('div')
  app.mount(host)
  try {
    const button = host.querySelector<HTMLButtonElement>('.update .primary')!
    expect(button.disabled).toBe(true)
    state.usage = { offline:true } as UsageStatus
    await nextTick()
    expect(button.disabled).toBe(true)
    button.click()
    state.usage.offline = false
    await nextTick()
    const select = host.querySelector<HTMLSelectElement>('.update select')!
    select.value = 'GRCh37'
    select.dispatchEvent(new Event('change'))
    expect(mocks.get).toHaveBeenCalledExactlyOnceWith('/api/v1/clinvar')
    expect(mocks.post).not.toHaveBeenCalled()
    button.click()
    button.click()
    await nextTick()
    expect(mocks.post).toHaveBeenCalledExactlyOnceWith('/api/v1/jobs', {
      kind:'clinvar_update', clinvar_assembly:'GRCh37', client_request_id:'test-id',
    })
    expect(mocks.push).toHaveBeenCalledWith('/jobs?id=update-id')
  } finally {
    app.unmount()
  }
})
