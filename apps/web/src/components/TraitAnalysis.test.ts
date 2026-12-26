// SPDX-License-Identifier: AGPL-3.0-only
import { expect, it, vi } from 'vitest'
import { mount, flushPromises } from '@vue/test-utils'
import { i18n } from '../i18n'
import TraitAnalysis from './TraitAnalysis.vue'
const post = vi.hoisted(() => vi.fn())
vi.mock('../api/client', () => ({ api: { post }, ApiError: class extends Error {} }))
it('requires opt-in, clears earlier calls on profile change and treats missing records as unknown', async () => {
  post.mockResolvedValueOnce([
    { id: 'off', alias: 'revoked', active: false },
    { id: 'a', alias: 'A', active: true },
    { id: 'b', alias: 'B', active: true },
  ])
  const wrapper = mount(TraitAnalysis, {
    props: { topic: 'eyes', title: 'eyes' },
    global: { plugins: [i18n], stubs: { RouterLink: true } },
  })
  try {
    expect(post).not.toHaveBeenCalled()
    await wrapper.get('#trait-open').trigger('click')
    await flushPromises()
    expect(wrapper.text()).not.toContain('revoked')
    await wrapper.get('#trait-profile').setValue('a')
    expect(wrapper.get('#trait-run').attributes('disabled')).toBeDefined()
    await wrapper.get('#trait-consent').setValue(true)
    let done!: (x: unknown) => void
    post.mockReturnValueOnce(
      new Promise((r) => {
        done = r
      }),
    )
    await wrapper.get('#trait-run').trigger('click')
    expect(post.mock.calls[1][1]).toEqual({ action: 'traits', id: 'a', topic: 'eyes', consent: true })
    await wrapper.get('#trait-profile').setValue('b')
    expect(post.mock.calls[1][2].aborted).toBe(true)
    const result = {
      topic: 'eyes',
      assembly: 'GRCh38',
      edition: 1,
      rows: [
        { rs: 'rs1', status: 'called', genotype: 'G/G' },
        { rs: 'rs2', status: 'missing', genotype: null },
      ],
    }
    done(result)
    await flushPromises()
    expect(wrapper.find('#trait-result').exists()).toBe(false)
    await wrapper.get('#trait-consent').setValue(true)
    post.mockResolvedValueOnce(result)
    await wrapper.get('#trait-run').trigger('click')
    await flushPromises()
    expect(wrapper.get('#trait-result').text()).toContain('G/G')
    expect(wrapper.get('.unknown').text()).toMatch(/未知|Unknown/)
    await wrapper.get('#trait-consent').setValue(false)
    expect(wrapper.find('#trait-result').exists()).toBe(false)
  } finally {
    wrapper.unmount()
  }
})

it('requests estimates separately and removes results on opt-out', async () => {
  post.mockResolvedValueOnce([{ id: 'a', alias: 'A', active: true }])
  const wrapper = mount(TraitAnalysis, {
    props: { topic: 'eyes', title: 'eyes' },
    global: { plugins: [i18n], stubs: { RouterLink: true } },
  })
  try {
    await wrapper.get('#trait-open').trigger('click')
    await flushPromises()
    await wrapper.get('#trait-profile').setValue('a')
    expect(wrapper.get('#trait-predict').attributes('disabled')).toBeDefined()
    await wrapper.get('#trait-consent').setValue(true)
    expect((wrapper.get('#trait-predict').element as HTMLInputElement).checked).toBe(false)
    await wrapper.get('#trait-predict').setValue(true)
    const answer = {
      topic: 'eyes',
      assembly: 'GRCh38',
      edition: 2,
      rows: Array.from({ length: 6 }, (_, i) => ({ rs: 'rs' + i, status: 'called', genotype: 'G/G' })),
      prediction: { scores: [0.48, 0.31, 0.21] },
    }
    post.mockResolvedValueOnce(answer)
    await wrapper.get('#trait-run').trigger('click')
    await flushPromises()
    expect(post.mock.calls[post.mock.calls.length - 1][1].predict).toBe(true)
    expect(wrapper.get('#trait-estimate').text()).toMatch(/没有明显倾向|Inconclusive/)
    expect(wrapper.get('#trait-estimate').text()).toContain('48.0%')
    await wrapper.get('#trait-predict').setValue(false)
    expect(wrapper.find('#trait-result').exists()).toBe(false)
    await wrapper.get('#trait-predict').setValue(true)
    post.mockResolvedValueOnce({ ...answer, prediction: { scores: [0.7, 0.4, 0.3] } })
    await wrapper.get('#trait-run').trigger('click')
    await flushPromises()
    expect(wrapper.find('#trait-estimate').exists()).toBe(false)
    expect(wrapper.find('[role=alert]').exists()).toBe(true)
  } finally {
    wrapper.unmount()
  }
})
