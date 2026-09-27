// SPDX-License-Identifier: AGPL-3.0-only
// Scenes 1–4: first light, four letters, the double helix, the cost counter.
import React, { useCallback } from 'react'
import { AbsoluteFill, useCurrentFrame } from 'remotion'
import { COPY } from './copy'
import { Callout, Eyebrow, Subtitle, groupDigits } from './hud'
import { axisPoint, drawHelix, makeHelix, type HelixView } from './helix'
import { BAR_H, Canvas, FONT_MONO, FONT_SERIF, H, W, drawStars, easeIn, easeInOut, easeOut, gauss, glow, lerpc, makeStars, rng, smooth, withAlpha } from './lib'

// ============================================================ 1. first light
const BAND_ANGLE = (-21 * Math.PI) / 180
const band = (() => {
  const r = rng(11)
  return Array.from({ length: 1100 }, () => {
    const off = gauss(r) * 150
    const col = off < -70 ? '#c04a86' : off < 45 ? '#e8a868' : '#5b64d6'
    return { off, col, pos: (r() * 2 - 1) * 1500, len: 250 + r() * 1300, a: 0.015 + r() * 0.05, w: 0.6 + r() * 2.2, v: 0.25 + r() * 0.9 }
  })
})()
const stars1 = makeStars(260, 3)
const YOU = { x: 1150, y: 468 }

export const FirstLight: React.FC<{ dur: number }> = ({ dur }) => {
  const draw = useCallback(
    (ctx: CanvasRenderingContext2D, f: number) => {
      const reveal = smooth(f, 6, 120)
      const push = 1 + 0.07 * (f / dur) + 5 * easeIn(lerpc(f, dur - 34, dur))
      ctx.fillStyle = '#000'
      ctx.fillRect(0, 0, W, H)
      ctx.save()
      ctx.translate(YOU.x, YOU.y)
      ctx.scale(push, push)
      ctx.translate(-YOU.x, -YOU.y)
      drawStars(ctx, stars1, f, 0.55 * reveal)
      const dx = Math.cos(BAND_ANGLE), dy = Math.sin(BAND_ANGLE)
      const nx = -dy, ny = dx
      const cx = 980, cy = 560
      // soft wide glow under the streaks
      ctx.globalCompositeOperation = 'lighter'
      const g = ctx.createLinearGradient(cx + nx * -420, cy + ny * -420, cx + nx * 420, cy + ny * 420)
      g.addColorStop(0, 'rgba(0,0,0,0)')
      g.addColorStop(0.3, withAlpha('#7a2c5a', 0.22 * reveal))
      g.addColorStop(0.52, withAlpha('#a0683a', 0.3 * reveal))
      g.addColorStop(0.72, withAlpha('#2f357a', 0.26 * reveal))
      g.addColorStop(1, 'rgba(0,0,0,0)')
      ctx.fillStyle = g
      ctx.fillRect(-400, -400, W + 800, H + 800)
      ctx.lineCap = 'round'
      for (const b of band) {
        const p = b.pos + f * b.v * 1.2
        const x = cx + dx * p + nx * b.off, y = cy + dy * p + ny * b.off
        ctx.globalAlpha = b.a * reveal * 1.4
        ctx.strokeStyle = b.col
        ctx.lineWidth = b.w
        ctx.beginPath()
        ctx.moveTo(x - (dx * b.len) / 2, y - (dy * b.len) / 2)
        ctx.lineTo(x + (dx * b.len) / 2, y + (dy * b.len) / 2)
        ctx.stroke()
      }
      // the point of light
      const pt = smooth(f, 40, 80)
      const pulse = 1 + 0.12 * Math.sin(f / 9)
      const s = (26 + 90 * easeIn(lerpc(f, dur - 30, dur))) * pulse * pt
      ctx.globalAlpha = pt
      ctx.drawImage(glow('#cfe6ff', 64, 0.25), YOU.x - s / 2, YOU.y - s / 2, s, s)
      ctx.restore()
      // bloom to white at the end → warp
      const wh = easeIn(lerpc(f, dur - 18, dur))
      if (wh > 0) {
        ctx.globalCompositeOperation = 'source-over'
        ctx.globalAlpha = wh * 0.85
        const rg = ctx.createRadialGradient(YOU.x, YOU.y, 0, YOU.x, YOU.y, 900)
        rg.addColorStop(0, '#ffffff')
        rg.addColorStop(1, 'rgba(255,255,255,0)')
        ctx.fillStyle = rg
        ctx.fillRect(0, 0, W, H)
      }
    },
    [dur],
  )
  return (
    <AbsoluteFill>
      <Canvas draw={draw} />
      <Callout x={YOU.x} y={YOU.y} dx={70} dy={-86} lines={COPY.light.callout} start={78} end={dur - 34} width={470} />
      <Subtitle zh={COPY.light.line.zh} en={COPY.light.line.en} eyebrow={COPY.light.eyebrow} start={96} end={dur - 20} />
    </AbsoluteFill>
  )
}

// ============================================================ 2. four letters
const LETTERS = ['A', 'T', 'G', 'C']
const LCOL: Record<string, string> = { A: '#8fe6ff', T: '#ff9cc4', G: '#ffd08a', C: '#bda8ff' }
const letterField = (() => {
  const r = rng(21)
  return Array.from({ length: 950 }, () => ({ x: (r() * 2 - 1) * 1.7, y: (r() * 2 - 1) * 1.0, z: r(), l: LETTERS[Math.floor(r() * 4)] }))
})()
/** Camera travel S(f): fast warp in, slow drift, then accelerate at the end. */
const travel = (() => {
  const out: number[] = [0]
  for (let f = 1; f <= 300; f++) {
    const v = 0.0028 + 0.05 * Math.pow(1 - lerpc(f, 0, 70), 2.2) + 0.03 * easeIn(lerpc(f, 212, 256))
    out.push(out[f - 1] + v)
  }
  return out
})()
const STAR2 = { x: 960, y: 470 }

export const FourLetters: React.FC<{ dur: number }> = ({ dur }) => {
  const draw = useCallback(
    (ctx: CanvasRenderingContext2D, f: number) => {
      ctx.fillStyle = '#000'
      ctx.fillRect(0, 0, W, H)
      const S = travel[Math.min(300, f)]
      const Sp = travel[Math.max(0, Math.min(300, f) - 2)]
      const speed = S - Sp
      const streakiness = lerpc(speed, 0.012, 0.05)
      const FOV = 620
      ctx.globalCompositeOperation = 'lighter'
      ctx.textAlign = 'center'
      ctx.textBaseline = 'middle'
      for (const p of letterField) {
        const z = ((((p.z - S) % 1) + 1) % 1) + 0.02
        const zp = ((((p.z - Sp) % 1) + 1) % 1) + 0.02
        const x = W / 2 + (p.x / z) * FOV, y = H / 2 + (p.y / z) * FOV
        if (x < -80 || x > W + 80 || y < -80 || y > H + 80) continue
        const near = 1 - z
        const a = Math.min(1, near * 1.3) * lerpc(f, 0, 8) * lerpc(f, 100, 150, 1, 0.38)
        const col = LCOL[p.l]
        if (streakiness > 0 && zp > z) {
          const x0 = W / 2 + (p.x / zp) * FOV, y0 = H / 2 + (p.y / zp) * FOV
          ctx.globalAlpha = a * 0.55 * streakiness
          ctx.strokeStyle = col
          ctx.lineWidth = 0.8 + near * 1.8
          ctx.beginPath()
          ctx.moveTo(x0, y0)
          ctx.lineTo(x, y)
          ctx.stroke()
        }
        ctx.globalAlpha = a * (1 - streakiness * 0.7) * 0.8
        ctx.fillStyle = col
        ctx.font = `400 ${Math.max(6, Math.min(64, 15 / z))}px 'JetBrains Mono'`
        ctx.fillText(p.l, x, y)
      }
      // the forming star with a horizontal lens streak
      const st = smooth(f, 96, 150)
      const fl = easeIn(lerpc(f, dur - 44, dur))
      if (st > 0) {
        const tw = 1 + 0.08 * Math.sin(f / 5)
        const s = (40 + 30 * st + 420 * fl) * tw
        ctx.globalAlpha = st
        ctx.drawImage(glow('#ffe7c2', 64, 0.3), STAR2.x - s / 2, STAR2.y - s / 2, s, s)
        const len = (260 + 2200 * fl) * st
        const lg = ctx.createLinearGradient(STAR2.x - len, 0, STAR2.x + len, 0)
        lg.addColorStop(0, 'rgba(255,200,140,0)')
        lg.addColorStop(0.5, `rgba(255,236,210,${0.8 * st})`)
        lg.addColorStop(1, 'rgba(255,200,140,0)')
        ctx.fillStyle = lg
        ctx.globalAlpha = 1
        ctx.fillRect(STAR2.x - len, STAR2.y - 1.5 - 18 * fl, len * 2, 3 + 36 * fl)
        // spikes
        ctx.strokeStyle = `rgba(255,236,210,${0.5 * st})`
        ctx.lineWidth = 1.2
        for (const ang of [Math.PI / 2, Math.PI / 4, -Math.PI / 4]) {
          const l = (ang === Math.PI / 2 ? 70 : 34) * st
          ctx.beginPath()
          ctx.moveTo(STAR2.x - Math.cos(ang) * l, STAR2.y - Math.sin(ang) * l)
          ctx.lineTo(STAR2.x + Math.cos(ang) * l, STAR2.y + Math.sin(ang) * l)
          ctx.stroke()
        }
      }
    },
    [dur],
  )
  const f = useCurrentFrame()
  const fo = Math.min(lerpc(f, 118, 140), lerpc(f, dur - 40, dur - 26, 1, 0))
  return (
    <AbsoluteFill>
      <Canvas draw={draw} />
      <div style={{ position: 'absolute', left: STAR2.x + 34, top: STAR2.y + 44, opacity: fo, color: '#f4efe6' }}>
        <div style={{ fontFamily: FONT_SERIF, fontSize: 30, letterSpacing: '0.04em', whiteSpace: 'pre' }}>{COPY.letters.formula}</div>
        <div style={{ width: 230 * easeOut(lerpc(f, 124, 150)), height: 1, background: 'rgba(244,239,230,0.6)', margin: '8px 0 10px' }} />
        <div style={{ fontFamily: FONT_MONO, fontSize: 12, letterSpacing: '0.3em', opacity: 0.6 }}>{COPY.letters.formulaNote}</div>
      </div>
      <Subtitle zh={COPY.letters.line.zh} en={COPY.letters.line.en} eyebrow={COPY.letters.eyebrow} start={126} end={dur - 26} />
    </AbsoluteFill>
  )
}

// ============================================================ 3. the double helix
const helixParts = makeHelix(14000, 31, 0.24, 4.5)
const stars3 = makeStars(420, 7)
function helixView(f: number, dur: number): HelixView {
  // camera: arrive close (streaks) → settle → drift → pull far back at the end
  const arrive = easeOut(lerpc(f, 0, 90))
  const leave = easeIn(lerpc(f, dur - 70, dur))
  const D = 420 + 1180 * arrive + 180 * (f / dur) + 5200 * leave
  return {
    cx: 960 - 40 * leave, cy: 470, L: 2700, R: 290, turns: 4.5,
    rot: f * 0.018, yaw: -0.62 + 0.1 * (f / dur), roll: (15 * Math.PI) / 180, D,
    alpha: lerpc(f, 0, 10) * (1 - 0.3 * leave),
  }
}
export const Helix: React.FC<{ dur: number }> = ({ dur }) => {
  const draw = useCallback(
    (ctx: CanvasRenderingContext2D, f: number) => {
      ctx.fillStyle = '#000'
      ctx.fillRect(0, 0, W, H)
      drawStars(ctx, stars3, f, 0.8)
      const v = helixView(f, dur)
      v.Dprev = f < 40 ? helixView(Math.max(0, f - 2), dur).D : undefined
      drawHelix(ctx, helixParts, v)
      // bright streak carried over from the star
      const carry = 1 - easeOut(lerpc(f, 0, 26))
      if (carry > 0) {
        ctx.globalCompositeOperation = 'lighter'
        const lg = ctx.createLinearGradient(0, 0, W, 0)
        lg.addColorStop(0, 'rgba(255,220,180,0)')
        lg.addColorStop(0.5, `rgba(255,240,225,${carry})`)
        lg.addColorStop(1, 'rgba(255,220,180,0)')
        ctx.globalAlpha = 1
        ctx.fillStyle = lg
        ctx.fillRect(0, 470 - 60 * carry, W, 120 * carry)
      }
    },
    [dur],
  )
  const f = useCurrentFrame()
  const v = helixView(f, dur)
  const a = axisPoint(0.34, v)
  const tip = axisPoint(0.93, v)
  const arcIn = easeOut(lerpc(f, 120, 170)) * lerpc(f, dur - 80, dur - 60, 1, 0)
  return (
    <AbsoluteFill>
      <Canvas draw={draw} />
      <Callout x={a.x} y={a.y} dx={-170} dy={-190} lines={COPY.helix.callout} start={96} end={dur - 70} width={420} />
      <svg width={W} height={H} style={{ position: 'absolute', inset: 0, opacity: arcIn }}>
        <path
          d={`M ${tip.x - 60} ${tip.y - 330} A 420 420 0 0 1 ${tip.x + 70} ${tip.y + 250}`}
          fill="none" stroke="rgba(230,236,250,0.5)" strokeWidth={1} strokeDasharray="1600" strokeDashoffset={1600 * (1 - arcIn)}
        />
        {[0, 0.25, 0.5, 0.75, 1].map((t) => (
          <circle key={t} cx={tip.x - 60 + 130 * t + 60 * Math.sin(t * Math.PI)} cy={tip.y - 330 + 580 * t} r={1.6} fill="rgba(230,236,250,0.6)" />
        ))}
      </svg>
      <div style={{ position: 'absolute', left: Math.min(tip.x + 110, W - 560), top: Math.max(170, Math.min(tip.y - 380, 860)), opacity: arcIn, fontFamily: `${FONT_MONO}, 'Noto Sans SC'`, fontSize: 13, letterSpacing: '0.28em', color: 'rgba(230,236,250,0.7)' }}>
        {COPY.helix.arc}
      </div>
      <Subtitle zh={COPY.helix.line.zh} en={COPY.helix.line.en} eyebrow={COPY.helix.eyebrow} start={70} end={dur - 64} />
    </AbsoluteFill>
  )
}

// ============================================================ 4. the cost counter
const smallHelix = makeHelix(1800, 41, 0.18, 4)
const distant = (() => {
  const r = rng(51)
  return Array.from({ length: 14 }, () => ({ x: r() * W, y: BAR_H + 40 + r() * (H - 2 * BAR_H - 80), s: 0.12 + r() * 0.22, roll: r() * Math.PI, yaw: -0.4 - r() * 0.8 }))
})()
const stars4 = makeStars(700, 9)
const TARGET = { x: 1260, y: 610 }

export const Counter: React.FC<{ dur: number }> = ({ dur }) => {
  const draw = useCallback(
    (ctx: CanvasRenderingContext2D, f: number) => {
      ctx.fillStyle = '#000'
      ctx.fillRect(0, 0, W, H)
      const dive = easeIn(lerpc(f, dur - 60, dur))
      const zoom = 1 + 0.08 * (f / dur) + 9 * dive
      drawStars(ctx, stars4, f, 0.9, zoom, TARGET.x, TARGET.y)
      // our helix, far away, drifting left
      const hv: HelixView = {
        cx: 960 - 40 - 60 * (f / dur), cy: 470, L: 2700, R: 290, turns: 4.5, rot: (f + 320) * 0.018, yaw: -0.52, roll: (15 * Math.PI) / 180,
        D: 5580 + 600 * (f / dur), alpha: 0.7 * (1 - dive),
      }
      drawHelix(ctx, helixParts, hv)
      // distant helices ("galaxies")
      for (const [i, d] of distant.entries()) {
        const x = TARGET.x + (d.x - TARGET.x) * zoom, y = TARGET.y + (d.y - TARGET.y) * zoom
        if (x < -400 || x > W + 400 || y < -400 || y > H + 400) continue
        drawHelix(ctx, smallHelix.slice(0, 500), {
          cx: x, cy: y, L: 2200, R: 200, turns: 4, rot: f * 0.02 + i, yaw: d.yaw, roll: d.roll, D: 1400 / (d.s * 0.3 * zoom), alpha: 0.5, sizeMul: 0.8,
        })
      }
      // the one we dive into
      const tz = 1 + 40 * dive
      drawHelix(ctx, smallHelix, { cx: TARGET.x, cy: TARGET.y, L: 2200, R: 200, turns: 4, rot: f * 0.03, yaw: -0.7, roll: 0.5, D: 30000 / tz, alpha: 0.75 + 0.25 * dive })
      const wh = easeIn(lerpc(f, dur - 16, dur))
      if (wh > 0) {
        ctx.globalCompositeOperation = 'source-over'
        ctx.globalAlpha = wh
        ctx.fillStyle = '#fff'
        ctx.fillRect(0, 0, W, H)
      }
    },
    [dur],
  )
  const f = useCurrentFrame()
  const t = easeInOut(lerpc(f, 24, 150))
  const value = Math.exp(Math.log(2.7e9) + (Math.log(200) - Math.log(2.7e9)) * t)
  const year = Math.round(2003 + (2026 - 2003) * t)
  const hud = Math.min(lerpc(f, 8, 26), lerpc(f, dur - 30, dur - 14, 1, 0))
  const [l0, l1] = COPY.counter.lines
  return (
    <AbsoluteFill>
      <Canvas draw={draw} />
      <div style={{ position: 'absolute', right: 150, top: BAR_H + 70, textAlign: 'right', opacity: hud, color: '#eef1f8' }}>
        <Eyebrow text={COPY.counter.label} start={6} style={{ justifyContent: 'flex-end', fontSize: 13 }} />
        <div style={{ fontFamily: FONT_SERIF, fontSize: 92, fontWeight: 400, letterSpacing: '0.02em', marginTop: 10, fontVariantNumeric: 'tabular-nums' }}>
          ${groupDigits(value)}
        </div>
        <div style={{ fontFamily: FONT_MONO, fontSize: 14, letterSpacing: '0.34em', opacity: 0.55, marginTop: 4 }}>2003 → {year}</div>
      </div>
      <Subtitle zh={l0.zh} en={l0.en} eyebrow={COPY.counter.eyebrow} start={14} end={104} />
      <Subtitle zh={l1.zh} en={l1.en} start={108} end={dur - 12} />
    </AbsoluteFill>
  )
}
