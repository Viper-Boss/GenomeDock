// SPDX-License-Identifier: AGPL-3.0-only
import { flushPromises, mount } from '@vue/test-utils'
import { expect, it, vi } from 'vitest'
import { i18n } from '../i18n'
import ChipMarkers from './ChipMarkers.vue'

const post = vi.hoisted(() => vi.fn())
vi.mock('../api/client', () => ({ api: { post } }))
it('requires opt-in, clears calls and discards a stale response on consent change', async () => {
  const chip = { format: 'wegene', path: 'fixture.txt', assembly: 'GRCh37', forward: true, measured: true, token: 'a'.repeat(64) } as const
  const view = mount(ChipMarkers, { props: { chip, minor: 'none' }, global: { plugins: [i18n] } })
  const button = view.get('#chip-markers')
  const calls = [{ topic: 'eyes', rs: 'rs12913832', status: 'observed', genotype: 'A/G' }]
  expect(post).not.toHaveBeenCalled()
  post.mockResolvedValueOnce(calls)
  await button.trigger('click')
  await flushPromises()
  expect(post).toHaveBeenCalledWith('/api/v1/kinship/chip/markers', {
    chip, minor: 'none', consent: true, research_only: true, show_genotypes: true,
  }, expect.anything())
  expect(view.text()).toContain('A/G')
  await button.trigger('click')
  expect(view.text()).not.toContain('A/G')
  let finish!: () => void
  post.mockReturnValueOnce(new Promise(resolve => { finish = () => resolve(calls) }))
  await button.trigger('click')
  await view.setProps({ minor: 'authorized' })
  expect(post.mock.calls[1][2].aborted).toBe(true)
  finish()
  await flushPromises()
  expect(view.find('details').exists()).toBe(false)
  view.unmount()
})
