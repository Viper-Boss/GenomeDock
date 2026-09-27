// SPDX-License-Identifier: AGPL-3.0-only
// A 3D particle double helix, projected onto a 2D canvas.
import { clamp01, gauss, glow, rng } from './lib'

export interface HelixParticle {
  t: number // position along the axis, -1..1
  s: number // strand 0/1 (rungs: interpolation 0..1 between strands)
  rung: boolean
  ox: number
  oy: number
  oz: number
  size: number
}

export function makeHelix(n: number, seed: number, rungFrac = 0.22, turns = 5): HelixParticle[] {
  const r = rng(seed)
  const pairs = Math.round(turns * 10)
  return Array.from({ length: n }, () => {
    const rung = r() < rungFrac
    const halo = r() < 0.1
    const sigma = halo ? 22 : 5
    const t = rung ? (Math.floor(r() * pairs) + 0.5) / pairs * 2 - 1 : r() * 2 - 1
    return {
      t,
      s: rung ? r() : r() < 0.5 ? 0 : 1,
      rung,
      ox: gauss(r) * (rung ? 2 : sigma),
      oy: gauss(r) * (rung ? 2 : sigma),
      oz: gauss(r) * (rung ? 2 : sigma),
      size: rung ? 0.6 + r() * 0.9 : Math.pow(r(), 3) * 2.8 + 0.55,
    }
  })
}

export interface HelixView {
  cx: number
  cy: number
  L: number // axis length (px, world)
  R: number // radius
  turns: number
  rot: number // spin around the axis (rad)
  yaw: number // turn the axis towards the viewer (rad)
  roll: number // screen rotation (rad)
  D: number // camera distance
  F?: number // focal length
  alpha?: number
  sizeMul?: number
  /** Previous camera distance, for motion streaks. */
  Dprev?: number
}

export function project(p: HelixParticle, v: HelixView, D = v.D) {
  const F = v.F ?? 1400
  const ph0 = p.t * v.turns * Math.PI * 2 + v.rot
  const X = (p.t * v.L) / 2 + p.ox
  let Y: number, Z: number
  if (p.rung) {
    const y0 = Math.cos(ph0) * v.R, z0 = Math.sin(ph0) * v.R
    const y1 = Math.cos(ph0 + Math.PI) * v.R, z1 = Math.sin(ph0 + Math.PI) * v.R
    Y = y0 + (y1 - y0) * p.s + p.oy
    Z = z0 + (z1 - z0) * p.s + p.oz
  } else {
    const ph = ph0 + p.s * Math.PI
    Y = Math.cos(ph) * v.R + p.oy
    Z = Math.sin(ph) * v.R + p.oz
  }
  const cy = Math.cos(v.yaw), sy = Math.sin(v.yaw)
  const X1 = X * cy + Z * sy
  const Z1 = -X * sy + Z * cy
  const cr = Math.cos(v.roll), sr = Math.sin(v.roll)
  const x2 = X1 * cr - Y * sr
  const y2 = X1 * sr + Y * cr
  const zc = D + Z1
  const k = F / zc
  return { x: v.cx + x2 * k, y: v.cy + y2 * k, k, zc, depth: v.R ? (Z1 - X * -sy) / v.R : 0 }
}

/** Screen position of a point on the axis (for HUD callouts). */
export function axisPoint(t: number, v: HelixView) {
  return project({ t, s: 0, rung: true, ox: 0, oy: 0, oz: 0, size: 0 }, { ...v, R: 0 })
}

export function drawHelix(ctx: CanvasRenderingContext2D, parts: HelixParticle[], v: HelixView) {
  const cool = glow('#cfdcff', 32, 0.22)
  const white = glow('#f4f1ff', 32, 0.3)
  const warm = glow('#ffd6a0', 32, 0.22)
  const violet = glow('#a98cff', 32, 0.2)
  const alpha = v.alpha ?? 1
  const sizeMul = v.sizeMul ?? 1
  const streak = v.Dprev !== undefined && Math.abs(v.Dprev - v.D) > 4
  ctx.globalCompositeOperation = 'lighter'
  if (streak) ctx.lineCap = 'round'
  for (const p of parts) {
    const q = project(p, v)
    if (q.zc < 60) continue
    if (q.x < -200 || q.x > 2120 || q.y < -200 || q.y > 1280) continue
    const ends = Math.sin(((p.t + 1) / 2) * Math.PI)
    const depthA = 0.45 + 0.55 * (1 - clamp01((q.depth + 1) / 2))
    const a = alpha * depthA * (0.25 + 0.75 * ends) * (p.rung ? 0.35 : 1)
    if (a < 0.01) continue
    const img = p.rung ? violet : Math.abs(p.t) < 0.16 ? warm : p.size > 2.6 ? white : cool
    if (streak) {
      const q0 = project(p, v, v.Dprev)
      ctx.globalAlpha = a * 0.5
      ctx.strokeStyle = p.rung ? '#8f7bd8' : Math.abs(p.t) < 0.16 ? '#ffd6a0' : '#cfdcff'
      ctx.lineWidth = Math.max(0.6, p.size * q.k * 0.5)
      ctx.beginPath()
      ctx.moveTo(q0.x, q0.y)
      ctx.lineTo(q.x, q.y)
      ctx.stroke()
    }
    const s = p.size * q.k * 4.2 * sizeMul
    ctx.globalAlpha = a
    ctx.drawImage(img, q.x - s / 2, q.y - s / 2, s, s)
  }
  ctx.globalAlpha = 1
}
