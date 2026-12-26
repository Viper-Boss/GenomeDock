// SPDX-License-Identifier: AGPL-3.0-only
import { it, expect, vi } from 'vitest'
import { mount, flushPromises } from '@vue/test-utils'
import { i18n } from '../i18n'
import TraitHeight from './TraitHeight.vue'
const post = vi.hoisted(() => vi.fn())
vi.mock('../api/client', () => ({ api: { post }, ApiError: class extends Error {} }))
const model = 'PGS002803'
const sha256 = '7f058628b955c385d37bad89eb3531233e6d257cdfe282970d01a69676b56cb7'
const status = { model, sha256, bytes: 23972101, ready: true, offline: true }
const full = {
  model,
  sha256,
  variants: 990792,
  zero: 34986,
  assembly: 'GRCh37',
  edition: 1,
  called: 955806,
  total: 955806,
  weight_coverage: 1,
  score: -0.123,
  min_score: -0.123,
  max_score: -0.123,
  missing: 0,
  quality: 0,
  genotype: 0,
  duplicate: 0,
  mismatch: 0,
  contig: 0,
}
function open() {
  post.mockReset()
  return mount(TraitHeight, { props: { profile: 'demo', disabled: false }, global: { plugins: [i18n] } })
}
it('separates model access from profile use and clears stale results', async () => {
  const w = open()
  try {
    expect(post).not.toHaveBeenCalled()
    post.mockResolvedValueOnce({ ...status, ready: false })
    await w.get('#pgs-check').trigger('click')
    await flushPromises()
    expect(w.find('#pgs-download').exists()).toBe(false)
    post.mockResolvedValueOnce({ ...status, offline: false, ready: false })
    await w.get('#pgs-check').trigger('click')
    await flushPromises()
    expect(w.get('#pgs-download').attributes('disabled')).toBeDefined()
    post.mockResolvedValueOnce(status)
    await w.get('#pgs-terms').setValue(true)
    await w.get('#pgs-download').trigger('click')
    await flushPromises()
    expect(post.mock.calls[2][1]).toEqual({ model, action: 'download', accept_terms: true })
    expect(w.get('#pgs-run').attributes('disabled')).toBeDefined()
    await w.get('#pgs-consent').setValue(true)
    post.mockResolvedValueOnce(full)
    await w.get('#pgs-run').trigger('click')
    await flushPromises()
    expect(post.mock.calls[3][1]).toEqual({
      action: 'height_pgs',
      model,
      id: 'demo',
      consent: true,
      research_only: true,
    })
    expect(w.get('#pgs-result').text()).toContain('-0.123')
    await w.setProps({ profile: 'another' })
    expect(w.find('#pgs-result').exists()).toBe(false)
  } finally {
    w.unmount()
  }
})
it('rejects bad hashes and any score shown despite missing sites', async () => {
  const w = open()
  try {
    post.mockResolvedValueOnce({ ...status, sha256: '0'.repeat(64) }).mockResolvedValueOnce(status)
    await w.get('#pgs-check').trigger('click')
    await flushPromises()
    expect(w.find('#pgs-ready').exists()).toBe(false)
    await w.get('#pgs-check').trigger('click')
    await flushPromises()
    const incomplete = { ...full, missing: 1, called: 955805, weight_coverage: 0.99, max_score: 1 }
    for (const val of [incomplete, { ...incomplete, score: null }]) {
      post.mockResolvedValueOnce(val)
      await w.get('#pgs-consent').setValue(true)
      await w.get('#pgs-run').trigger('click')
      await flushPromises()
      expect(w.find('#pgs-result').exists()).toBe(val.score === null)
    }
  } finally {
    w.unmount()
  }
})
