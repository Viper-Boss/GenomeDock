// SPDX-License-Identifier: AGPL-3.0-only
import { expect, it, vi } from 'vitest'
import { mount, flushPromises } from '@vue/test-utils'
import { i18n } from '../i18n'
import TraitReport from './TraitReport.vue'
import { summarize, type TraitResult } from './TraitSummary'
const post = vi.hoisted(() => vi.fn())
const render = vi.hoisted(() => vi.fn())
vi.mock('../api/client', () => ({ api: { post } }))
vi.mock('./TraitPdf', () => ({ traitPdf: render }))

function fixture(): TraitResult[] {
  const markers = {
    blood: [8176746, 8176747, 8176719],
    eyes: [12913832, 1800407, 12896399, 16891982, 1393350, 12203592],
    hair: [1805007, 1805008, 1805009, 16891982, 1426654, 12913832],
    texture: [3827760, 11803731],
    earwax: [17822931],
    lactose: [4988235],
    height: [724016, 1042725, 4896582, 10946808],
    skin: [16891982, 1426654, 2424984],
    alcohol: [671, 1229984],
  }
  return Object.entries(markers).map(([topic, ids]) => ({
    topic,
    assembly: 'GRCh38',
    edition: topic === 'eyes' ? 3 : ['height', 'skin'].includes(topic) ? 4 : 2,
    alias: 'secret',
    prediction:
      topic === 'blood'
        ? { candidate: 'A', reason: null }
        : topic === 'eyes'
          ? { scores: [0.45, 0.35, 0.2] }
          : topic === 'hair'
            ? { pigment: 5678, red: null }
            : {
                ...(topic === 'height'
                  ? { model: 'height4-lettre-2008-v1', min: -2.44, max: 0.73, score: -0.855 }
                  : topic === 'skin'
                    ? { model: 'skin3-valenzuela-2011-v1', min: 49, max: 67.1, score: 61 }
                    : {}),
                reason: null,
                summary_en: 'Example',
                summary_zh: '示例',
              },
    rows: ids.map((rs) => ({ rs: 'rs' + rs, status: 'called', genotype: 'A/A', dp: 11, gq: 40, qual: 50 })),
  }))
}
it('counts shared markers once, withholds incomplete estimates and strips private fields', () => {
  const batch = fixture()
  const report = summarize(batch, true)
  expect(report.usable).toBe(24)
  expect(report.cards).toHaveLength(9)
  expect(JSON.stringify(report)).not.toMatch(/secret|A\/A|rs8176746/)
  expect(JSON.stringify(report)).toContain('Inconclusive')
  Object.assign(batch[0].rows[0], { status: 'missing', genotype: null })
  expect(() => summarize(batch, true)).toThrow()
  batch[0].prediction = { candidate: null, reason: 'insufficient' }
  expect(summarize(batch, false).usable).toBe(23)
  expect(summarize(batch, false).cards[0].summary).toBe('资料不足')
})
it('blocks mismatched assemblies, unknown model editions, inconsistent duplicates and bad quality', () => {
  const b = fixture()
  b[1].assembly = 'GRCh37'
  expect(() => summarize(b, true)).toThrow()
  b[1].assembly = 'GRCh38'
  b[1].edition = 2
  expect(() => summarize(b, true)).toThrow()
  b[1].edition = 3
  b[1].rows[0].dp = 30
  expect(() => summarize(b, true)).toThrow(/Inconsistent/)
  const bad = fixture()
  bad[4].rows[0].gq = 29
  expect(() => summarize(bad, true)).toThrow()
  expect(() => summarize([...b.slice(0, 1), ...b.slice(0, 8)], true)).toThrow()
})
it('requires explicit profile and consent and discards late responses on cancellation', async () => {
  post.mockResolvedValueOnce([
    { id: 'a', alias: 'authorized', active: true },
    { id: 'b', alias: 'revoked', active: false },
  ])
  const w = mount(TraitReport, { global: { plugins: [i18n], stubs: { RouterLink: true } } })
  try {
    await flushPromises()
    expect(w.text()).not.toContain('revoked')
    expect(w.get('#report-consent').attributes('disabled')).toBeDefined()
    await w.get('#report-profile').setValue('a')
    expect(w.get('#report-save').attributes('disabled')).toBeDefined()
    await w.get('#report-consent').setValue(true)
    let finish!: (v: TraitResult[]) => void
    post.mockReturnValueOnce(
      new Promise((r) => {
        finish = r
      }),
    )
    await w.get('#report-save').trigger('click')
    expect(post.mock.calls[1][1]).toEqual({
      action: 'trait_report',
      extended: true,
      polygenic: true,
      id: 'a',
      consent: true,
      predict: true,
    })
    await w.get('#report-consent').setValue(false)
    expect(post.mock.calls[1][2].aborted).toBe(true)
    finish(fixture())
    await flushPromises()
    expect(render).not.toHaveBeenCalled()
    expect(w.find('[role=status]').exists()).toBe(false)
  } finally {
    w.unmount()
  }
})

it('checks shared skin calls and keeps external cohort rates distinct from predicted scores', () => {
  const b = fixture()
  b[1].prediction.scores = [0.95, 0.03, 0.02]
  const report = summarize(b, true)
  expect(report.cards[2].detail).toContain('95.0%')
  expect(report.cards[2].detail).toContain('904/913')
  b[7].rows[1].dp = 22
  expect(() => summarize(b, false)).toThrow(/Inconsistent/)
})

it('rejects wrong weights, missing sites or out of range polygenic results', () => {
  const b = fixture()
  b[6].prediction.score = 2
  expect(() => summarize(b, true)).toThrow()
  b[6].prediction.score = 0
  b[7].prediction.model = 'unknown'
  expect(() => summarize(b, true)).toThrow()
  b[7].prediction.model = 'skin3-valenzuela-2011-v1'
  b[6].rows.pop()
  expect(() => summarize(b, true)).toThrow()
})
