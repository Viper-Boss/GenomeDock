// SPDX-License-Identifier: AGPL-3.0-only
import { describe, expect, it } from 'vitest'
import { drawArt, type ArtOptions, type ArtTheme } from './art'
const themes: ArtTheme[] = ['helix', 'galaxy', 'ring', 'minimal', 'family', 'stars']
const defaults: ArtOptions = { theme: 'helix', palette: 'aurora', seed: 9045, density: 1, members: 3 }

// jsdom has no GPU. Record the drawing instructions in model units and compare
// the whole stream rather than relying on platform-specific antialiasing.
function record(overrides: Partial<ArtOptions> = {}, phase = 0, width = 960, height = 540) {
  let depth = 0,
    hash = 17,
    calls = 0,
    markers = 0
  const transforms: number[][] = []
  const mix = (n: number) => {
    if (!Number.isFinite(n)) throw new Error('Non-finite geometry')
    hash = Math.imul(hash ^ Math.round(n * 10000), 16777619)
  }
  function arg(value: unknown) {
    if (typeof value === 'number') mix(value)
    if (typeof value === 'string') {
      for (let i = 0; i < value.length; i++) mix(value.charCodeAt(i))
    }
  }
  function event(...values: unknown[]) {
    calls++
    values.forEach(arg)
  }
  function gradient(...values: number[]) {
    event('gradient', ...values)
    return { addColorStop: event }
  }
  const methods = {
    createLinearGradient: gradient,
    createRadialGradient: gradient,
    setTransform(...values: number[]) {
      transforms.push(values)
    },
    save() {
      depth++
    },
    restore() {
      if (--depth < 0) throw Error('Unbalanced canvas')
    },
    setLineDash(values: number[]) {
      event(...values)
    },
    beginPath: event,
    arc(...values: number[]) {
      if (values[2] < 0) throw Error('Negative radius')
      if (values[2] >= 19 && values[2] <= 29 && values[2] % 2 === 1) markers++
      event(...values)
    },
    moveTo: event,
    lineTo: event,
    bezierCurveTo: event,
    fill: event,
    stroke: event,
    fillRect: event,
    translate: event,
    rotate: event,
    scale: event,
  }
  const ctx = new Proxy(methods, {
    set(_target, key, value) {
      event(key, value)
      return true
    },
  }) as unknown as CanvasRenderingContext2D
  drawArt(ctx, width, height, Object.freeze({ ...defaults, ...overrides }), phase)
  expect(depth).toBe(0)
  return { hash, calls, transforms, markers }
}
describe('offline art', () => {
  it.each(themes)('keeps %s deterministic and loops without a discontinuity', (theme) => {
    const frame = record({ theme })
    expect(frame.calls).toBeGreaterThan(500)
    expect(record({ theme }, 1)).toEqual(frame)
    expect(record({ theme }, 0.25)).toEqual(record({ theme }, -0.75))
    expect(record({ theme }, 0.25).hash).not.toBe(frame.hash)
    expect(record({ theme, seed: 35791 }).hash).not.toBe(frame.hash)
    expect(record({ theme, palette: 'sunset' }).hash).not.toBe(frame.hash)
    expect(record({ theme, density: 0.5 }).calls).toBeLessThan(record({ theme, density: 1.5 }).calls)
  })
  it('renders six different artworks and keeps members local to the family theme', () => {
    const values = themes.map((theme) => record({ theme }).hash)
    expect(new Set(values).size).toBe(themes.length)
    for (const theme of themes.filter((theme) => theme !== 'family')) {
      expect(record({ theme, members: 6 }).hash).toBe(record({ theme, members: 2 }).hash)
    }
    for (let members = 2; members <= 6; members++) {
      expect(record({ theme: 'family', members }).markers).toBe(members)
    }
  })
  it.each(themes)('preserves %s composition at 8K and portrait 4K', (theme) => {
    const landscape = record({ theme }, 0.5, 7680, 4320)
    expect(landscape.transforms[0]).toEqual([4.32, 0, 0, 4.32, 3840, 2160])
    expect(landscape.hash).toBe(record({ theme }, 0.5, 960, 540).hash)
    const portrait = record({ theme }, 0.5, 2160, 3840)
    expect(portrait.transforms[0]).toEqual([2.16, 0, 0, 2.16, 1080, 1920])
    expect(portrait.hash).toBe(record({ theme }, 0.5, 540, 960).hash)
    expect(portrait.hash).not.toBe(landscape.hash)
  })
  it('clamps controls and skips hidden canvases', () => {
    expect(record({ theme: 'family', members: 100, density: 10 })).toEqual(
      record({ theme: 'family', members: 6, density: 1.5 }),
    )
    expect(record({}, 0, 0, 1).calls).toBe(0)
    expect(record({}, 0, 1, NaN).calls).toBe(0)
  })
})
