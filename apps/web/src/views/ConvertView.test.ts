// SPDX-License-Identifier: AGPL-3.0-only
import { expect, it, vi } from 'vitest'
import { createApp, nextTick } from 'vue'
import { createPinia } from 'pinia'
import ConvertView from './ConvertView.vue'
import { useApp } from '../stores/app'
import { i18n } from '../i18n'
import type { About } from '../api/types'

const mocks = vi.hoisted(() => ({ get: vi.fn(), post: vi.fn(), push: vi.fn() }))
vi.mock('../api/client', () => ({ api: { get: mocks.get, post: mocks.post }, requestId: () => 'id', errorText: String }))
vi.mock('vue-router', () => ({ useRouter: () => ({push:mocks.push}), useRoute: () => ({ query:{file:'sample',kind:'realign'} }) }))
it('opens on the selected alignment and requires a different target plus confirmation', async () => {
  const file = { id:'sample', display_name:'sample.bam', format:'bam', exists:true, byte_size:42, reference_id:'src' }
  mocks.get.mockImplementation(async (url:string) => {
    if (url.endsWith('/references')) return ['src','dst'].map(id => ({id,name:id,validation_status:'verified'}))
    if (url.includes('page_size')) return {items:[file],total:1}
    return {file, matches:[{reference_id:'src',report:{status:'exact',md5_verified:true}}]}
  })
  mocks.post.mockResolvedValue({id:'job'})
  const pinia = createPinia()
  const vue = createApp(ConvertView).use(pinia).use(i18n)
  useApp(pinia).about = {engines:{minimap2:{ok:true,version:'2.31-r1302'}}} as About
  const host=document.createElement('div')
  vue.component('RouterLink', { render: () => null })
  document.body.appendChild(host)
  vue.mount(host)
  try {
    await new Promise(resolve => setTimeout(resolve,0))
    const target=host.querySelector<HTMLSelectElement>('#realign-target')!
    const submit=host.querySelector<HTMLButtonElement>('.cols button.primary')!
    expect([...target.options].map(o=>o.value)).toEqual(['','dst'])
    expect(submit.disabled).toBe(true)
    target.value='dst'
    target.dispatchEvent(new Event('change'))
    await nextTick()
    expect(submit.disabled).toBe(true)
    const confirm = host.querySelector<HTMLInputElement>('[data-test=confirm-realign]')!
    const keep = host.querySelector<HTMLInputElement>('[data-test=save-shards]')!
    expect(keep.checked).toBe(false)
    confirm.click()
    await nextTick()
    expect(submit.disabled).toBe(false)
    expect(host.querySelector('[data-test=shard-space]')).toBeNull()
    keep.click()
    await nextTick()
    expect(host.querySelector('[data-test=shard-space]')?.textContent).toContain('84')
    expect(submit.disabled).toBe(true)
    confirm.click()
    await nextTick()
    expect(submit.disabled).toBe(false)
    submit.click()
    await nextTick()
    expect(mocks.post).toHaveBeenCalledWith('/api/v1/jobs',expect.objectContaining({
      kind:'realign', file_id:'sample', reference_id:'src', target_reference_id:'dst',
      resumable:true, create_index:true, quickcheck_after:true,
    }))
  } finally { vue.unmount(); host.remove() }
})
