// SPDX-License-Identifier: AGPL-3.0-only
import React, { useLayoutEffect, useRef } from 'react'
import { useCurrentFrame, useVideoConfig } from 'remotion'

export const W = 1920
export const H = 1080
/** 2.39:1 letterbox inside 16:9. */
export const BAR_H = Math.round((H - W / 2.39) / 2)

export const FONT_ZH = "'Noto Sans SC', sans-serif"
export const FONT_SERIF = "'EB Garamond', 'Noto Serif', serif"
export const FONT_MONO = "'JetBrains Mono', monospace"

export const clamp01 = (x: number) => Math.max(0, Math.min(1, x))
/** Linear map with clamping. */
export const lerpc = (x: number, a: number, b: number, c = 0, d = 1) => c + (d - c) * clamp01((x - a) / (b - a))
export const easeInOut = (t: number) => (t < 0.5 ? 4 * t * t * t : 1 - Math.pow(-2 * t + 2, 3) / 2)
export const easeOut = (t: number) => 1 - Math.pow(1 - t, 3)
export const easeIn = (t: number) => t * t * t
export const smooth = (x: number, a: number, b: number) => easeInOut(clamp01((x - a) / (b - a)))

/** Deterministic PRNG (mulberry32). */
export function rng(seed: number) {
  let s = seed >>> 0
  return () => {
    s = (s + 0x6d2b79f5) >>> 0
    let t = s
    t = Math.imul(t ^ (t >>> 15), t | 1)
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61)
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296
  }
}
export const gauss = (r: () => number) => {
  const u = Math.max(1e-9, r())
  return Math.sqrt(-2 * Math.log(u)) * Math.cos(2 * Math.PI * r())
}

const spriteCache = new Map<string, HTMLCanvasElement>()
/** Soft round glow sprite with a white core. */
export function glow(color: string, size = 64, core = 0.16): HTMLCanvasElement {
  const key = `${color}|${size}|${core}`
  const hit = spriteCache.get(key)
  if (hit) return hit
  const c = document.createElement('canvas')
  c.width = c.height = size
  const g = c.getContext('2d')!
  const grd = g.createRadialGradient(size / 2, size / 2, 0, size / 2, size / 2, size / 2)
  grd.addColorStop(0, 'rgba(255,255,255,1)')
  grd.addColorStop(core, color)
  grd.addColorStop(0.45, withAlpha(color, 0.28))
  grd.addColorStop(1, withAlpha(color, 0))
  g.fillStyle = grd
  g.fillRect(0, 0, size, size)
  spriteCache.set(key, c)
  return c
}

export function withAlpha(hex: string, a: number): string {
  const n = parseInt(hex.slice(1), 16)
  return `rgba(${(n >> 16) & 255},${(n >> 8) & 255},${n & 255},${a})`
}

export type Draw = (ctx: CanvasRenderingContext2D, f: number) => void

/** Full-frame canvas redrawn on every frame. */
export const Canvas: React.FC<{ draw: Draw; style?: React.CSSProperties }> = ({ draw, style }) => {
  const ref = useRef<HTMLCanvasElement>(null)
  const f = useCurrentFrame()
  const { width, height } = useVideoConfig()
  useLayoutEffect(() => {
    const ctx = ref.current!.getContext('2d')!
    ctx.setTransform(1, 0, 0, 1, 0, 0)
    ctx.globalAlpha = 1
    ctx.globalCompositeOperation = 'source-over'
    ctx.clearRect(0, 0, width, height)
    draw(ctx, f)
  }, [f, draw, width, height])
  return <canvas ref={ref} width={width} height={height} style={{ position: 'absolute', inset: 0, ...style }} />
}

/** A starfield of fixed stars (deterministic). */
export function makeStars(n: number, seed: number) {
  const r = rng(seed)
  return Array.from({ length: n }, () => ({
    x: r() * W,
    y: r() * H,
    s: Math.pow(r(), 3) * 2.6 + 0.4,
    tw: r() * Math.PI * 2,
    warm: r(),
  }))
}
export function drawStars(ctx: CanvasRenderingContext2D, stars: ReturnType<typeof makeStars>, f: number, alpha = 1, zoom = 1, cx = W / 2, cy = H / 2) {
  ctx.globalCompositeOperation = 'lighter'
  const white = glow('#dfe8ff', 32, 0.3)
  const warm = glow('#ffd9a8', 32, 0.3)
  for (const s of stars) {
    const x = cx + (s.x - cx) * zoom
    const y = cy + (s.y - cy) * zoom
    if (x < -10 || x > W + 10 || y < -10 || y > H + 10) continue
    const tw = 0.65 + 0.35 * Math.sin(f / 18 + s.tw)
    const size = s.s * 3.2 * Math.sqrt(zoom)
    ctx.globalAlpha = alpha * tw * Math.min(1, 0.35 + s.s / 2)
    ctx.drawImage(s.warm > 0.8 ? warm : white, x - size / 2, y - size / 2, size, size)
  }
  ctx.globalAlpha = 1
}
