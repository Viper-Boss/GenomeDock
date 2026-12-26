// SPDX-License-Identifier: AGPL-3.0-only
import { mount, flushPromises } from '@vue/test-utils'
import TraitChina from './TraitChina.vue'
import { i18n } from '../i18n'
import { expect, it } from 'vitest'
import { calibrate, template } from './TraitChina'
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
it('does not fill gaps or extrapolate, includes the last endpoint', () => {
  const d = demo()
  d.bins[5] = { ...d.bins[1], lo: 95, test_sse: 9.5 }
  d.bins[1] = template().bins[1]
  const x = calibrate(JSON.stringify(d))
  expect(x.apply([0.04, 0.1, 0.86])).toBeUndefined()
  expect(x.apply([0, 0, 1])?.n).toBe(200)
})
it('refuses incomplete, sparse, wrong-model or impossible statistics', () => {
  for (const patch of [{ country: 'XX' }, { top: 'other' }, { model: 'v2' }, { id: 'x' }, { source: '' }, template()])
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
