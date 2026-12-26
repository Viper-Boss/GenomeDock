// SPDX-License-Identifier: AGPL-3.0-only
import { mount, flushPromises } from '@vue/test-utils'
import TraitChina from './TraitChina.vue'
import { i18n } from '../i18n'
import { expect, it } from 'vitest'
import { calibrate, template, photoBenchmark } from './TraitChina'
function demo() {
  const d = { ...template(), cohort: 'Synthetic', source: 'test', release: 'demo' }
  Object.assign(d.bins[0], { fit_n: 100, fit_hits: 95, test_n: 100, test_hits: 90, test_sse: 12 })
  Object.assign(d.bins[1], { fit_n: 100, fit_hits: 85, test_n: 100, test_hits: 90, test_sse: 10.5 })
  return d
}
it('fits with training counts only and checks independent top-label error', () => {
  const x = calibrate(JSON.stringify(demo()))
  expect(x.raw).toBeCloseTo(0.1125)
  expect(x.fitted).toBeCloseTo(0.09)
  expect(x.apply([0.1, 0.2, 0.7])?.rate).toBe(0.9)
  expect(x.apply([0.1, 0.1, 0.8])).toBeUndefined()
  expect(x.apply([0.75, 0.1, 0.15])).toBeUndefined()
  expect(x.apply([0.1, 0.75, 0.15])).toBeUndefined()
  const d = demo()
  d.bins[0].fit_hits = 100
  d.bins[1].fit_hits = 100
  d.bins[0].test_hits = 72
  d.bins[0].test_sse = 20.2
  expect(calibrate(JSON.stringify(d)).apply([0.1, 0.2, 0.7])).toBeUndefined()
})
it('bounds count-only data without inventing winning scores', () => {
  const d = demo()
  for (const b of d.bins) b.test_sse = null
  const result = calibrate(JSON.stringify(d))
  expect(result.bounded).toBe(true)
  expect(result.raw).toBeCloseTo((90 * (0.25 ** 2 + 0.2 ** 2) + 10 * (0.7 ** 2 + 0.75 ** 2)) / 200)
  expect(result.upper).toBeCloseTo((90 * (0.3 ** 2 + 0.25 ** 2) + 10 * (0.75 ** 2 + 0.8 ** 2)) / 200)
  expect(result.apply([0.1, 0.2, 0.7])?.rate).toEqual(0.9)
  // A gain against a midpoint or upper bound alone is insufficient.
  d.bins[0].fit_hits = d.bins[0].test_hits = 80
  d.bins[1] = template().bins[1]
  const ambiguous = calibrate(JSON.stringify(d))
  expect(ambiguous.raw).toBeLessThan(ambiguous.fitted)
  expect(ambiguous.upper).toBeGreaterThan(ambiguous.fitted)
  expect(ambiguous.apply([0.1, 0.2, 0.7])).toBeUndefined()
  d.bins[0].test_sse = 17
  expect(calibrate(JSON.stringify(d)).apply([0.1, 0.2, 0.7])?.rate).toEqual(0.8)
})
it('withholds a worsening cell even when pooled holdout error improves', () => {
  const d = demo()
  Object.assign(d.bins[0], { test_hits: 72, test_sse: 20 })
  Object.assign(d.bins[1], { test_hits: 100, test_sse: 6 })
  const x = calibrate(JSON.stringify(d))
  expect(x.bands).toHaveLength(1)
  expect(x.raw).toBeGreaterThan(x.fitted)
  expect(x.apply([0.1, 0.2, 0.7])).toBeUndefined()
  expect(x.apply([0.1, 0.15, 0.75])?.rate).toBe(0.9)
  expect(x.bins.map((b) => b.improved)).toEqual([false, true])
})
it('displays observed eye counts separately without fabricating a model calibration', async () => {
  expect(photoBenchmark.eyes).toBe(2239 * 2)
  expect(photoBenchmark.grades.map((g) => g.n)).toEqual([212, 687, 1079, 1636, 864])
  expect(photoBenchmark.grades.reduce((s, g) => s + g.share, 0)).toBeCloseTo(1)
  const w = mount(TraitChina, { props: { scores: [0.1, 0.2, 0.7] }, global: { plugins: [i18n] } })
  try {
    expect(w.get('#cn-photo').text()).toContain('10.3389/fcell.2021.713209')
    expect(w.get('#cn-photo').text()).toContain('36.5%')
    expect(w.findAll('#cn-photo .grade')).toHaveLength(5)
    expect(w.find('#cn-current').exists()).toBe(false)
    await w.get('#cn-consent').setValue(true)
    const d = demo()
    d.bins[0].test_sse = null
    const input = w.get('#cn-file')
    Object.defineProperty(input.element, 'files', { value: [{ size: 600, text: async () => JSON.stringify(d) }] })
    await input.trigger('change')
    await flushPromises()
    expect(w.findAll('#cn-bins .bin')).toHaveLength(2)
    expect(w.get('#cn-result').text()).toContain('[0.10512 – 0.12113]')
    expect(w.find('#cn-current').exists()).toBe(true)
    const previous = i18n.global.locale.value
    try {
      i18n.global.locale.value = 'en'
      await flushPromises()
      expect(w.get('#cn-photo').text()).toContain('4,478 eyes')
      expect(w.get('#cn-result').text()).toContain('Brackets bound the original error')
      i18n.global.locale.value = 'zh-CN'
      await flushPromises()
      expect(w.get('#cn-photo').text()).toContain('4,478 只眼')
    } finally {
      i18n.global.locale.value = previous
    }
  } finally {
    w.unmount()
  }
})
it('does not fill gaps or extrapolate, includes the last endpoint', () => {
  const d = demo()
  d.bins[5] = { ...d.bins[1], lo: 95, test_sse: 9.5 }
  d.bins[1] = template().bins[1]
  const x = calibrate(JSON.stringify(d))
  expect(x.apply([0.04, 0.1, 0.86])).toBeUndefined()
  expect(x.apply([0, 0, 1])?.n).toBe(200)
})
it('refuses incomplete, sparse, wrong-model or impossible statistics', () => {
  for (const patch of [
    { country: 'XX' },
    { top: 'other' },
    { model: 'v2' },
    { id: 'x' },
    { source: '' },
    template(),
  ])
    expect(() => calibrate(JSON.stringify({ ...demo(), ...patch }))).toThrow()
  for (const patch of [
    { lo: 71 },
    { fit_n: 29 },
    { test_n: 29 },
    { test_hits: 101 },
    { fit_hits: -1 },
    { fit_hits: 1.2 },
    { test_sse: 0 },
    { test_sse: 22 },
    { test_sse: undefined },
    { test_sse: 'null' },
    { test_sse: false },
  ]) {
    const d = demo()
    Object.assign(d.bins[0], patch)
    expect(() => calibrate(JSON.stringify(d))).toThrow()
  }
})

it('discards late file reads after withdrawal and clears on score changes', async () => {
  const w = mount(TraitChina, { props: { scores: [0.1, 0.2, 0.7] }, global: { plugins: [i18n] } })
  try {
    const input = w.get('#cn-file')
    expect(input.attributes('disabled')).toBeDefined()
    const agree = w.get('#cn-consent')
    await agree.setValue(true)
    let resolve!: (s: string) => void
    const data = new Promise<string>((r) => {
      resolve = r
    })
    Object.defineProperty(input.element, 'files', { value: [{ size: 512, text: () => data }] })
    await input.trigger('change')
    await agree.setValue(false)
    resolve(JSON.stringify(demo()))
    await flushPromises()
    expect(w.find('#cn-result').exists()).toBe(false)
    await agree.setValue(true)
    await input.trigger('change')
    await flushPromises()
    expect(w.find('#cn-current').exists()).toBe(true)
    await w.setProps({ scores: [0.2, 0.1, 0.7] })
    expect(w.find('#cn-result').exists()).toBe(false)
    expect(input.attributes('disabled')).toBeDefined()
  } finally {
    w.unmount()
  }
})
