// SPDX-License-Identifier: AGPL-3.0-only
import { it, expect } from 'vitest'
import { mount, flushPromises } from '@vue/test-utils'
import { i18n } from '../i18n'
import HeightEstimate from './HeightEstimate.vue'
import { cmTemplate, calibrate } from './HeightCalibration'
const scale = { edition: 1, assembly: 'GRCh37', model: 'PGS002803', sha256: 'a'.repeat(64) }
const moments = { n: 200, mean_score: 0, sd_score: 1, min_score: -3, max_score: 3, mean_cm: 170, sd_cm: 6, r: 0.4 }
const example = {
  ...cmTemplate(scale),
  sex: 'male',
  min_age: 25,
  max_age: 55,
  cohort: 'Synthetic',
  release: 'demo',
  source: 'simulation',
  independent: true,
  measured: true,
  fit: moments,
  test: { ...moments, n: 150, mean_cm: 170.1, r: 0.35 },
}
const run = (x: object) => calibrate(JSON.stringify({ ...example, ...x }), scale)
it('uses fit moments for adult cm and evaluates held-out error independently', () => {
  const a = run({})
  expect(a.slope).toBeCloseTo(2.4)
  expect(a.estimate(0.5, 30, 'male')).toBeCloseTo(171.2)
  expect(a.rmse ** 2).toBeCloseTo(0.01 + (149 / 150) * (36 + 2.4 ** 2 - 2 * 0.35 * 6 * 2.4))
  expect(a.estimate(3.01, 25, 'male')).toBeNull()
  expect(a.estimate(0.5, 17, 'male')).toBeNull()
  expect(a.estimate(0.5, 30, 'female')).toBeNull()
  expect(a.estimate(0.5, 56, 'male')).toBeNull()
  expect(a.estimate(NaN, 30, 'male')).toBeNull()
})
it('rejects unsupported cohorts, personal records, inconsistent snapshots and poor holdout transfer', () => {
  for (const patch of [
    { name: 'x' },
    { sha256: 'bad' },
    { sex: 'mixed' },
    { min_age: 16 },
    { population: 'other' },
    { independent: false },
    { measured: false },
    { model: 'PGS002748' },
    { edition: 2 },
    { score: 'z' },
    ...[
      { mean_cm: 179 },
      { sd_score: 0 },
      { n: 99 },
      { r: 0.01 },
      { r: 1.1 },
      { max_score: 0.01 },
      { sd_score: 0.001 },
      { sd_cm: '6' },
      { min_score: 0 },
    ].map((p) => ({ test: { ...example.test, ...p } })),
  ])
    expect(() => run(patch)).toThrow()
  expect(() => run({ fit: { ...moments, sd_score: 0 } })).toThrow()
  expect(() => run({ test: { ...example.test, mean_score: 7, min_score: 4, max_score: 10, mean_cm: 186.8 } })).toThrow()
})
it('does not export the score or identifiers and clears on change or revocation', async () => {
  const w = mount(HeightEstimate, { props: { scale, score: 0.5, disabled: false }, global: { plugins: [i18n] } })
  try {
    expect(JSON.stringify(cmTemplate({ ...scale, ...{ personal: 'private' } }))).not.toContain('private')
    await w.get('#cm-allow').setValue(true)
    const f = w.get('#cm-file')
    Object.defineProperty(f.element, 'files', {
      value: [{ size: 123, name: 'demo.json', text: async () => JSON.stringify(example) }],
    })
    await f.trigger('change')
    await flushPromises()
    await w.get('#cm-age').setValue('28')
    await w.get('#cm-sex').setValue('male')
    await w.get('#cm-confirm').setValue(true)
    expect(w.get('#cm-result').text()).toContain('171.2 cm')
    await w.get('#cm-age').setValue('17')
    expect(w.find('#cm-result').exists()).toBe(false)
    await w.get('#cm-allow').setValue(false)
    expect(w.find('#cm-age').exists()).toBe(false)
  } finally {
    w.unmount()
  }
})
