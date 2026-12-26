// SPDX-License-Identifier: AGPL-3.0-only
import { expect, it, vi } from 'vitest'
import { mount } from '@vue/test-utils'
import { nextTick } from 'vue'
import ChromosomeMap from './ChromosomeMap.vue'
import GenomeRing from './GenomeRing.vue'
import { arcPath, layout, minimumArc, point, position, ringLimit } from './GenomeRing'
import { i18n } from '../i18n'
import { api } from '../api/client'

vi.mock('../api/client', () => ({ api: { post: vi.fn() } }))

const rows = ['chr1', 'chr2', 'chrM'].map((name, i) => ({
  name,
  end: [250000, 100000, 500][i],
  mean_depth: 20,
  coverage_pct: 95,
  cov_bases: 0,
}))

it('reserves a minimum angle and preserves ratios and inclusive coordinates for the other chromosomes', () => {
  const arcs = layout(rows.map((r) => r.end))
  expect(arcs[2].span).toBe(minimumArc)
  expect(arcs[0].span / arcs[1].span).toBeCloseTo(2.5)
  for (const [i, arc] of arcs.entries()) {
    const n = rows[i].end
    expect(position(arc, n, ...pointAt(arc.start))).toBe(1)
    expect(position(arc, n, ...pointAt(arc.start + arc.span))).toBe(n)
  }
  const one = layout([1])[0]
  expect(one.span).toBeGreaterThan(350)
  expect(one.start + one.span).toBeLessThan(360)
  expect(arcPath(one, 100)).toContain(' 0 1 1 ')
  expect(layout([])).toEqual([])
  expect(layout([1, 0])).toEqual([])
  expect(layout(Array(ringLimit + 1).fill(1))).toEqual([])
})
function pointAt(angle: number): [number, number] {
  const [x, y] = point(angle, 180)
  return [x, y]
}

it('switches from the bar view, selects a position and browses the bounded interval without starting a scan', async () => {
  const wrapper = mount(ChromosomeMap, {
    props: { rows, file: 'a', reference: 'r', vcfs: [] },
    global: { plugins: [i18n] },
  })
  try {
    await wrapper.get('button').trigger('click')
    expect(wrapper.findAll('.strip')).toHaveLength(3)
    await wrapper.get('.ring-toggle').trigger('click')
    expect(wrapper.findAll('.ring-segment')).toHaveLength(3)
    await wrapper.get('.ring-segment').trigger('keydown', { key: 'ArrowRight' })
    expect(wrapper.get('.ring-segment[aria-pressed=true]').attributes('data-chr')).toBe('chr2')
    await wrapper.get('.ring-position').setValue('99000')
    expect((wrapper.get('.region input').element as HTMLInputElement).value).toBe('99000')
    await wrapper.get('.ring-open').trigger('click')
    expect(wrapper.emitted('open')).toEqual([['chr2', [99000, 100000]]])
    await wrapper.get('[data-chr=chrM]').trigger('keydown', { key: 'Enter' })
    expect((wrapper.get('.region input').element as HTMLInputElement).value).toBe('1')
    await wrapper.get('.ring-open').trigger('click')
    expect(wrapper.emitted('open')?.[1]).toEqual(['chrM', [1, 500]])
    expect(api.post).not.toHaveBeenCalled()
    const extra = Array.from({ length: 100 }, (_, i) => ({ ...rows[0], name: 'contig' + i }))
    await wrapper.setProps({ rows: [...rows, ...extra] })
    await wrapper.get('input[type=checkbox]').setValue(true)
    await nextTick()
    expect(wrapper.find('.ring-segment').exists()).toBe(false)
    expect(wrapper.findAll('.strip')).toHaveLength(96)
    expect(wrapper.get('.ring-toggle').attributes('disabled')).toBeDefined()
  } finally {
    wrapper.unmount()
  }
})
it('distinguishes missing density from zero and scales pointer coordinates to the SVG', async () => {
  const wrapper = mount(GenomeRing, {
    props: { rows, active: rows[0], start: 1, ready: true, density: { chr1: 0, chr2: 200 } },
    global: { plugins: [i18n] },
  })
  try {
    expect(wrapper.findAll('.track')).toHaveLength(3)
    expect(wrapper.get('[data-chr=chr1]').attributes('aria-label')).toContain('0 / Mb')
    expect(wrapper.get('[data-chr=chr2]').attributes('aria-label')).toContain('2,000 / Mb')
    expect(wrapper.get('[data-chr=chrM]').attributes('aria-label')).toContain('—')
    const svg = wrapper.get('svg').element
    vi.spyOn(svg, 'getBoundingClientRect').mockReturnValue(new DOMRect(40, 20, 300, 300))
    const arc = layout(rows.map((row) => row.end))[1]
    const [dx, dy] = pointAt(arc.start + arc.span / 2)
    wrapper
      .get('[data-chr=chr2]')
      .element.dispatchEvent(new MouseEvent('click', { detail: 1, clientX: 190 + dx / 2, clientY: 170 + dy / 2 }))
    expect(wrapper.emitted('pick')?.[0][0]).toBe('chr2')
    expect(Math.abs(Number(wrapper.emitted('pick')?.[0][1]) - 50000)).toBeLessThan(900)
  } finally {
    wrapper.unmount()
  }
})
