// SPDX-License-Identifier: AGPL-3.0-only
import { mount } from '@vue/test-utils'
import { expect, it, vi } from 'vitest'
import { i18n } from '../../i18n'
import ChromosomeScene from './ChromosomeScene.vue'
import { color, home, renderScene, type SceneItem } from './chromosomeProjection'

const items: SceneItem[] = Array.from({ length: 24 }, (_, i) => ({
  label: ['X', 'Y'][i - 22] || String(i + 1),
  id: 'local-' + i,
  length: 250 - i * 8,
  value: i / 24,
  marks: [],
}))
const selected = items[3].id
it('fits all 24 labels and renders two homologs only on the autosomes', () => {
  for (const [w, h, columns] of [
    [900, 490, 8],
    [640, 435, 6],
    [320, 450, 4],
  ]) {
    const scene = renderScene(items, selected, 'structure', home(), w, h)
    expect(scene.columns).toBe(columns)
    expect(scene.cells.every((c) => c.x > 0 && c.y > 0 && c.x < w && c.y < h)).toBe(true)
    const xml = new DOMParser().parseFromString(scene.svg, 'image/svg+xml')
    expect(xml.querySelector('parsererror')).toBeNull()
    const labels = Array.from(xml.querySelectorAll('text')).map((t) => t.textContent)
    expect(labels).toEqual([...items.map((x) => x.label), 'GenomeDock · schematic'])
    expect(xml.querySelectorAll('[fill="url(#m0)"]')).toHaveLength(8)
    expect(xml.querySelectorAll('[fill="url(#m22)"]')).toHaveLength(4)
    expect(xml.querySelectorAll('[fill="url(#m23)"]')).toHaveLength(4)
    expect(xml.documentElement.getAttribute('width')).toBe(String(w * 2))
    expect(xml.documentElement.getAttribute('height')).toBe(String(h * 2))
  }
})

it('keeps zero distinct from unavailable values and excludes all free text from exports', () => {
  expect(color('density', 2, 0)).toBe('#2dd4bf')
  expect(color('coverage', 2, 1)).toBe('#ffa45e')
  expect(color('coverage', 2, null)).toBe('#78899f')
  const unsafe = {
    ...items[0],
    id: 'private.vcf',
    label: '<script>alert(1)</script>',
    value: NaN,
    length: NaN,
    marks: [
      { position: NaN, favorite: false },
      { position: 0, favorite: true },
      { position: 1, favorite: false },
    ],
  }
  const { svg } = renderScene([unsafe], unsafe.id, 'density', home(), 320, 450)
  expect(svg).not.toMatch(/private|vcf|script|alert|NaN|Infinity|href=/)
  expect(svg).toContain('#ffd16a')
  expect(svg).toContain('#91fff3')
  expect(svg).toContain('#78899f')
})

it('supports selection, reversible camera changes and stable labelling while rotating', async () => {
  const host = document.body.appendChild(document.createElement('div'))
  const wrapper = mount(ChromosomeScene, {
    attachTo: host,
    props: { items, selected, mode: 'structure' },
    global: { plugins: [i18n] },
  })
  try {
    const vm = wrapper.vm
    const original = vm.svg()
    await wrapper.trigger('keydown', { key: 'ArrowRight' })
    expect(wrapper.emitted('select')).toEqual([[items[4].id]])
    await wrapper.findAll('[role=option]')[22].trigger('click')
    expect(wrapper.emitted('select')?.[1]).toEqual([items[22].id])
    vm.zoom(2)
    expect(vm.svg()).not.toBe(original)
    vm.reset()
    expect(vm.svg()).toBe(original)
    // Synthetic pointer events have no physical capture target in jsdom.
    const capture = vi.fn()
    Object.defineProperty(wrapper.element, 'setPointerCapture', { value: capture })
    const send = (name: string, x: number, id = 1) => {
      const e = new MouseEvent(name, { clientX: x, clientY: 50, button: 0 })
      Object.defineProperty(e, 'pointerId', { value: id })
      wrapper.element.dispatchEvent(e)
    }
    send('pointerdown', 30)
    send('pointermove', 100)
    send('pointerup', 100)
    expect(vm.svg()).not.toBe(original)
    expect(wrapper.emitted('select')).toHaveLength(2)
    vm.reset()
    send('pointerdown', 30)
    send('pointerdown', 60, 2)
    send('pointermove', 90, 2)
    send('pointerup', 90, 2)
    send('pointerup', 30)
    expect(capture.mock.calls).toEqual([[1], [1], [2]])
    expect(vm.svg()).toBe(renderScene(items, selected, 'structure', { ...home(), scale: 2 }, 900, 490).svg)
    expect(wrapper.emitted('select')).toHaveLength(2)
  } finally {
    wrapper.unmount()
    host.remove()
  }
})

it('keeps the selected chromosome visible when zoomed into a corner', () => {
  for (const index of [0, 7, 16, 23]) {
    const camera = { yaw: 1.3, pitch: -0.6, scale: 3 }
    const { cells, cellW, cellH } = renderScene(items, items[index].id, 'structure', camera, 900, 490)
    expect(cells[index].x).toBeGreaterThan(cellW / 2)
    expect(cells[index].x).toBeLessThan(900 - cellW / 2)
    expect(cells[index].y).toBeGreaterThan(cellH / 2)
    expect(cells[index].y).toBeLessThan(490 - cellH / 2)
  }
})
