// SPDX-License-Identifier: AGPL-3.0-only
import { afterEach, describe, expect, it, vi } from 'vitest'
import { mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import ArtStudio from './ArtStudio.vue'
import { artBand, artSize, framePixels, renderArtwork, webpLoop } from './artExport'
import { drawArt, type ArtOptions } from './art'

vi.mock('./art', () => ({ drawArt: vi.fn() }))

function read(file: Blob) {
  return new Promise<ArrayBuffer>((resolve, reject) => {
    const reader = new FileReader()
    reader.onload = () => resolve(reader.result as ArrayBuffer)
    reader.onerror = reject
    reader.readAsArrayBuffer(file)
  })
}

const options: ArtOptions = { theme: 'family', density: 1, palette: 'jade', members: 4, seed: 3 }
const canvas = () =>
  vi.spyOn(HTMLCanvasElement.prototype, 'getContext').mockReturnValue({} as CanvasRenderingContext2D)

afterEach(() => {
  vi.restoreAllMocks()
  vi.unstubAllGlobals()
  vi.clearAllMocks()
})

describe('offline art exports', () => {
  it('reduces only available statistics to one of five art presets', () => {
    for (const value of [undefined, null, -1, NaN, Infinity]) expect(artBand('density', value)).toBeNull()
    expect([0, 10, 25, 40, 50].map((n) => artBand('coverage', n))).toEqual([0.5, 0.75, 1, 1.25, 1.5])
    expect([0, 250, 750, 1500, 2500].map((n) => artBand('density', n))).toEqual([0.5, 0.75, 1, 1.25, 1.5])
  })

  it('never passes a source value or identifier to the renderer, and resets on a source change', async () => {
    canvas()
    vi.stubGlobal('requestAnimationFrame', () => 1)
    vi.stubGlobal('cancelAnimationFrame', () => {})
    vi.stubGlobal('matchMedia', () => ({
      matches: true,
      addEventListener: vi.fn(),
      removeEventListener: vi.fn(),
    }))
    const i18n = createI18n({ legacy: false, locale: 'en' })
    const wrapper = mount(ArtStudio, {
      props: { stats: { coverage: 74.12345, density: null } },
      global: { plugins: [i18n] },
    })
    try {
      const current = () => vi.mocked(drawArt).mock.calls.slice(-1)[0]?.[3]
      expect(wrapper.get('#art-pause').text()).toBe('Play')
      expect(current()?.density).toBe(1)
      expect(wrapper.get('[data-metric="density"]').attributes('disabled')).toBeDefined()
      await wrapper.get('[data-metric="coverage"]').trigger('click')
      expect(current()).toEqual({ theme: 'helix', density: 1.5, palette: 'aurora', members: 3, seed: 9045 })
      expect(wrapper.html()).not.toContain('74.12345')
      await wrapper.setProps({ stats: { coverage: 70, density: 20 } })
      expect(current()?.density).toBe(1)
      await wrapper.get('[data-theme-id="family"]').trigger('click')
      await wrapper.get('#art-members').setValue('4')
      await wrapper.get('[data-palette="jade"]').trigger('click')
      await wrapper.get('#art-portrait').trigger('click')
      expect(current()).toMatchObject({ theme: 'family', members: 4, palette: 'jade' })
      expect(wrapper.get('#art-preview').attributes('height')).toBe('1280')
    } finally {
      wrapper.unmount()
    }
  })

  it('renders exact portrait and landscape sizes, honors cancellation, and rejects MIME fallbacks', async () => {
    expect(artSize('4K', false)).toEqual({ width: 3840, height: 2160 })
    expect(artSize('8K', true)).toEqual({ width: 4320, height: 7680 })
    expect(artSize('motion', true)).toEqual({ width: 720, height: 1280 })
    canvas()
    vi.spyOn(HTMLCanvasElement.prototype, 'toBlob').mockImplementation((cb) =>
      cb(new Blob(['pixels'], { type: 'image/png' })),
    )
    const ctl = new AbortController()
    const file = await renderArtwork(options, 0.7, '8K', true, ctl.signal, vi.fn())
    expect(file.type).toBe('image/png')
    expect(drawArt).toHaveBeenLastCalledWith({}, 4320, 7680, options, 0.7)
    await expect(renderArtwork(options, 0, 'motion', false, ctl.signal, vi.fn())).rejects.toThrow(
      'encoding failed',
    )
    ctl.abort()
    await expect(renderArtwork(options, 0, '4K', false, ctl.signal, vi.fn())).rejects.toMatchObject({
      name: 'AbortError',
    })
    expect(drawArt).toHaveBeenCalledTimes(2)
  })

  it('keeps only the image bitstream, rejecting truncated input and incomplete exports', async () => {
    const raw = new Uint8Array([
      ...Array.from('RIFF', (s) => s.charCodeAt(0)),
      26,
      0,
      0,
      0,
      ...Array.from('WEBPVP8 ', (s) => s.charCodeAt(0)),
      1,
      0,
      0,
      0,
      5,
      0,
      ...Array.from('EXIF', (s) => s.charCodeAt(0)),
      4,
      0,
      0,
      0,
      10,
      11,
      12,
      13,
    ])
    const frame = framePixels(raw.buffer)
    expect(frame.length).toBe(10)
    expect(() => framePixels(raw.buffer.slice(0, 28))).toThrow()
    expect(() => webpLoop(720, 1280, [frame])).toThrow()
    const data = await read(webpLoop(720, 1280, Array(160).fill(frame)))
    const view = new DataView(data)
    expect(view.getUint32(4, true)).toBe(data.byteLength - 8)
    const text = new TextDecoder().decode(data)
    expect(text).not.toContain('EXIF')
    expect(text.match(/ANMF/g)).toHaveLength(160)
    expect(view.getUint8(20)).toBe(2)
    expect(view.getUint16(24, true)).toBe(719)
    expect(view.getUint16(27, true)).toBe(1279)
    expect(view.getUint8(64)).toBe(50)
    expect(view.getUint8(67)).toBe(2)
  })
})
