// SPDX-License-Identifier: AGPL-3.0-only
import { drawArt, type ArtOptions } from './art'

export type ArtMetric = 'coverage' | 'density'
export type ArtSize = '4K' | '8K' | 'motion'
export const cycleMs = 8000
const frameMs = 50
const frameCount = cycleMs / frameMs

/** Fixed visual presets, not quality thresholds. No source value enters the renderer. */
export function artBand(metric: ArtMetric, value: number | null | undefined): number | null {
  if (value == null || !Number.isFinite(value) || value < 0) return null
  const stops = metric === 'coverage' ? [10, 20, 35, 50] : [250, 750, 1500, 2500]
  return 0.5 + stops.filter((cut) => value >= cut).length / 4
}

export function artSize(size: ArtSize, portrait: boolean) {
  const w = size === '8K' ? 7680 : size === '4K' ? 3840 : 1280
  const h = (w * 9) / 16
  return portrait ? { width: h, height: w } : { width: w, height: h }
}

// WebP RIFF container. Only opaque VP8/VP8L frame pixels are retained. Never
// serialize options or embed HTML, script, source IDs or canvas metadata.
// https://developers.google.com/speed/webp/docs/riff_container#animation
function little(n: number, bytes = 3) {
  return Array.from({ length: bytes }, (_, i) => (n >>> (8 * i)) & 255)
}
function chunk(code: string, length: number) {
  return new Uint8Array([...Array.from(code, (s) => s.charCodeAt(0)), ...little(length, 4)])
}
function fourCC(b: Uint8Array, pos: number) {
  return String.fromCharCode(...b.subarray(pos, pos + 4))
}
export function framePixels(input: ArrayBuffer): Uint8Array<ArrayBuffer> {
  const b = new Uint8Array(input)
  const view = new DataView(input)
  if (fourCC(b, 0) !== 'RIFF' || fourCC(b, 8) !== 'WEBP' || view.getUint32(4, true) !== b.length - 8) {
    throw Error('WebP unavailable')
  }
  let pixels: Uint8Array<ArrayBuffer> | undefined
  for (let i = 12; i < b.length; ) {
    if (i + 8 > b.length) throw Error('Invalid image')
    const name = fourCC(b, i)
    const len = view.getUint32(i + 4, true)
    const end = i + 8 + len + (len & 1)
    if (end > b.length || name === 'ALPH' || name === 'ANMF') throw Error('Invalid image')
    if (name === 'VP8 ' || name === 'VP8L') {
      if (pixels || !len) throw Error('Invalid image')
      pixels = b.slice(i, end)
    }
    i = end
  }
  if (!pixels) throw Error('Missing frame')
  return pixels
}

export function webpLoop(width: number, height: number, frames: Uint8Array<ArrayBuffer>[]) {
  if (frames.length !== frameCount) throw Error('Incomplete animation')
  const dims = [...little(width - 1), ...little(height - 1)]
  const parts: BlobPart[] = [
    'WEBP',
    chunk('VP8X', 10),
    new Uint8Array([2, 0, 0, 0, ...dims]),
    chunk('ANIM', 6),
    new Uint8Array([0, 0, 0, 255, 0, 0]),
  ]
  const full = new Uint8Array([0, 0, 0, 0, 0, 0, ...dims, ...little(frameMs), 2])
  for (const frame of frames) parts.push(chunk('ANMF', 16 + frame.length), full, frame)
  const body = new Blob(parts)
  return new Blob([chunk('RIFF', body.size), body], { type: 'image/webp' })
}

function encode(canvas: HTMLCanvasElement, type: 'image/webp' | 'image/png') {
  return new Promise<Blob>((resolve, reject) => {
    canvas.toBlob(
      (file) => {
        if (file?.size && file.type === type) resolve(file)
        else reject(Error('Canvas encoding failed'))
      },
      type,
      0.88,
    )
  })
}

export async function renderArtwork(
  opts: ArtOptions,
  phase: number,
  size: ArtSize,
  portrait: boolean,
  signal: AbortSignal,
  progress: (n: number) => void,
): Promise<Blob> {
  const check = () => {
    if (signal.aborted) throw new DOMException('Cancelled', 'AbortError')
  }
  check()
  const canvas = document.createElement('canvas')
  const { width, height } = artSize(size, portrait)
  canvas.width = width
  canvas.height = height
  try {
    const ctx = canvas.getContext('2d', { alpha: false })
    if (!ctx) throw Error('No canvas')
    if (size !== 'motion') {
      drawArt(ctx, width, height, opts, phase)
      const png = await encode(canvas, 'image/png')
      check()
      return png
    }
    const frames: Uint8Array<ArrayBuffer>[] = []
    for (let i = 0; i < frameCount; i++) {
      check()
      drawArt(ctx, width, height, opts, (phase + i / frameCount) % 1)
      const frame = await encode(canvas, 'image/webp')
      check()
      frames.push(framePixels(await frame.arrayBuffer()))
      progress(Math.round((100 * frames.length) / frameCount))
    }
    check()
    return webpLoop(width, height, frames)
  } finally {
    canvas.width = canvas.height = 0
  }
}

export function downloadArt(file: Blob, size: ArtSize, portrait: boolean) {
  const url = URL.createObjectURL(file)
  try {
    const a = document.createElement('a')
    a.href = url
    a.download =
      'GenomeDock-art-' +
      (portrait ? 'portrait-' : 'landscape-') +
      (size === 'motion' ? 'loop.webp' : size + '.png')
    a.click()
  } finally {
    window.setTimeout(() => URL.revokeObjectURL(url), 30000)
  }
}
