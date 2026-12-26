// SPDX-License-Identifier: AGPL-3.0-only
import { expect, it, vi } from 'vitest'
import { mount } from '@vue/test-utils'
import { nextTick } from 'vue'
import { i18n } from '../i18n'
import TraitsView from './TraitsView.vue'

const push = vi.hoisted(() => vi.fn())
vi.mock('vue-router', () => ({ useRouter: () => ({ push }) }))

it('keeps the guide offline, resets each illustration and quiz and passes only a public gene on click', async () => {
  const original = i18n.global.locale.value
  i18n.global.locale.value = 'zh-CN'
  const fetch = vi.fn()
  vi.stubGlobal('fetch', fetch)
  const wrapper = mount(TraitsView, { global: { plugins: [i18n] } })
  try {
    expect(wrapper.text()).toContain('默认不读取个人样本')
    expect(wrapper.text()).toContain('专业检测')
    expect(new Set(wrapper.findAll('svg text').map((node) => node.text()))).toEqual(new Set(['A', 'B']))
    await wrapper.findAll('.trait-example')[3].trigger('click')
    expect(wrapper.find('svg text').exists()).toBe(false)
    await wrapper.get('.trait-answer').trigger('click')
    expect(wrapper.get('[role="status"]').text()).toContain('再想想')
    for (const id of ['hair', 'eyes', 'texture', 'earwax', 'lactose', 'skin', 'alcohol', 'height', 'blood']) {
      await wrapper.get('[data-trait="' + id + '"]').trigger('click')
      expect(wrapper.get('[role="status"]').text()).toBe('')
      const examples = wrapper.findAll('.trait-example')
      expect(examples[0].attributes('aria-pressed')).toBe('true')
      for (const example of examples) {
        await example.trigger('click')
        expect(wrapper.get('.illustration p').text().length).toBeGreaterThan(3)
      }
      const sources = wrapper.findAll('details code').map((node) => new URL(node.text()).origin)
      expect(sources).toEqual(
        id === 'blood'
          ? ['https://www.ncbi.nlm.nih.gov', 'https://www.nhs.uk']
          : id === 'skin'
            ? ['https://doi.org', 'https://pmc.ncbi.nlm.nih.gov']
            : id === 'alcohol'
              ? Array(2).fill('https://pubmed.ncbi.nlm.nih.gov')
              : id === 'height'
                ? ['https://pmc.ncbi.nlm.nih.gov', 'https://pubmed.ncbi.nlm.nih.gov']
                : id === 'earwax'
                  ? ['https://pubmed.ncbi.nlm.nih.gov']
                  : id === 'lactose'
                    ? [
                        'https://www.niddk.nih.gov',
                        'https://pubmed.ncbi.nlm.nih.gov',
                        'https://pubmed.ncbi.nlm.nih.gov',
                      ]
                    : ['https://medlineplus.gov'],
      )
      expect(wrapper.find('a, [src], input').exists()).toBe(false)
      await wrapper.findAll('.trait-answer')[1].trigger('click')
      expect(wrapper.get('[role="status"]').text().length).toBeGreaterThan(5)
    }
    i18n.global.locale.value = 'en'
    await nextTick()
    expect(wrapper.text()).toContain('Clinical typing requires lab confirmation')
    expect(wrapper.get('[role="status"]').text()).toContain('Correct')
    expect(push).not.toHaveBeenCalled()
    expect(fetch).not.toHaveBeenCalled()
    await wrapper.get('.trait-gene').trigger('click')
    expect(push).toHaveBeenCalledExactlyOnceWith({ path: '/profiles', state: { gene: 'ABO' } })
  } finally {
    wrapper.unmount()
    vi.unstubAllGlobals()
    i18n.global.locale.value = original
  }
})
