// SPDX-License-Identifier: AGPL-3.0-only
import { expect, it, vi, afterEach } from 'vitest'
import { mount, flushPromises } from '@vue/test-utils'
import { i18n } from '../../i18n'
import ArtStudio from './ArtStudio.vue'
import { design, frameTime, openDesign, type Draft } from './artDraft'
import { drawArt } from './art'

vi.mock('./art', () => ({ drawArt: vi.fn() }))
afterEach(() => {
  vi.restoreAllMocks()
  vi.unstubAllGlobals()
  vi.clearAllMocks()
})

const draft: Draft = {
  version: 1,
  seed: 12,
  density: 0.65,
  portrait: true,
  resolution: '8K',
  phase: 0.345,
  theme: 'family',
  palette: 'jade',
  members: 5,
}
function file(data: string) {
  return { size: data.length, text: async () => data } as File
}
it('allows only rendering fields and round trips all seek positions', async () => {
  const extra = { ...draft, metric: 'coverage', path: 'private', stats: 1.234 }
  expect(design(extra)).toEqual(draft)
  expect(await openDesign(file(JSON.stringify(draft)))).toEqual(draft)
  for (let ms = 0; ms < 8000; ms++) if (frameTime(ms / 8000) !== ms) throw Error('seek changed ' + ms)
})
it('rejects oversized or invalid input before applying any draft', async () => {
  const text = vi.fn()
  await expect(openDesign({ size: 2049, text } as unknown as File)).rejects.toThrow()
  expect(text).not.toHaveBeenCalled()
  for (const raw of [
    '',
    '{',
    'null',
    '[]',
    '{}',
    ...[
      { extra: 'x' },
      { seed: -1 },
      { density: 1.23 },
      { phase: 1 },
      { portrait: 'true' },
      { theme: 'unknown' },
      { members: 2.5 },
      { palette: null },
      { resolution: '9K' },
      { version: 2 },
      { seed: undefined },
    ].map((x) => JSON.stringify({ ...draft, ...x })),
  ]) {
    await expect(openDesign(file(raw))).rejects.toThrow()
  }
})
function studio(onLeave = vi.fn()) {
  vi.spyOn(HTMLCanvasElement.prototype, 'getContext').mockReturnValue({} as CanvasRenderingContext2D)
  vi.stubGlobal('requestAnimationFrame', () => 1)
  vi.stubGlobal('cancelAnimationFrame', () => {})
  vi.stubGlobal('matchMedia', () => ({
    matches: true,
    addEventListener: vi.fn(),
    removeEventListener: vi.fn(),
  }))
  return mount(ArtStudio, {
    props: { stats: { coverage: 75.13, density: null }, onLeave },
    global: { plugins: [i18n] },
  })
}
it('freezes edits while importing and restores manual settings after undo and redo', async () => {
  const view = studio()
  try {
    const input = view.get('#art-open-file')
    let finish!: (val: string) => void
    const pending = new Promise<string>((resolve) => {
      finish = resolve
    })
    Object.defineProperty(input.element, 'files', { value: [{ size: 180, text: () => pending }] })
    await input.trigger('change')
    expect(view.get('#art-remix').attributes('disabled')).toBeDefined()
    expect(view.get('#art-time').attributes('disabled')).toBeDefined()
    finish(JSON.stringify(draft))
    await flushPromises()
    const current = () => vi.mocked(drawArt).mock.calls.slice(-1)[0]
    expect(current()[3]).toMatchObject({ seed: 12, theme: 'family', density: 0.65, members: 5 })
    expect(current()[4]).toBe(draft.phase)
    await view.get('#art-undo').trigger('click')
    expect(current()[3].theme).toBe('helix')
    await view.get('#art-redo').trigger('click')
    expect(current()[3].theme).toBe('family')
    await view.get('#art-undo').trigger('click')
    await view.get('[data-palette=sunset]').trigger('click')
    expect(view.get('#art-redo').attributes('disabled')).toBeDefined()
  } finally {
    view.unmount()
  }
})
it('does not save local statistics or transfer a statistics preset across tabs', async () => {
  const leave = vi.fn()
  const view = studio(leave)
  await view.get('[data-metric=coverage]').trigger('click')
  expect(view.get('#art-save').attributes('disabled')).toBeDefined()
  expect(vi.mocked(drawArt).mock.calls.slice(-1)[0][3].density).toBe(1.5)
  view.unmount()
  expect(leave).toHaveBeenCalledTimes(1)
  expect(leave).toHaveBeenCalledWith({
    version: 1,
    theme: 'helix',
    palette: 'aurora',
    seed: 9045,
    density: 1,
    members: 3,
    portrait: false,
    resolution: '4K',
    phase: 0,
  })
})
