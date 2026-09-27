// SPDX-License-Identifier: AGPL-3.0-only
// Scenes 5–9: step one, the road ahead, the constellation, the end card, the outro.
import React, { useCallback } from 'react'
import { AbsoluteFill, Img, staticFile, useCurrentFrame } from 'remotion'
import { COPY } from './copy'
import { Eyebrow, Subtitle } from './hud'
import { drawHelix, makeHelix } from './helix'
import { Canvas, FONT_MONO, FONT_SERIF, FONT_ZH, H, W, clamp01, drawStars, easeIn, easeInOut, easeOut, gauss, glow, lerpc, makeStars, rng, smooth } from './lib'

/** The GenomeDock mark: two strands and rungs. */
export const Mark: React.FC<{ size: number; a: string; b: string; phase?: number }> = ({ size, a, b, phase = 0 }) => {
  const n = 40
  const pts = (off: number) =>
    Array.from({ length: n + 1 }, (_, i) => {
      const t = i / n
      return `${i ? 'L' : 'M'} ${50 + 26 * Math.sin(t * Math.PI * 2 + off + phase)} ${8 + t * 84}`
    }).join(' ')
  return (
    <svg width={size} height={size} viewBox="0 0 100 100">
      <defs>
        <linearGradient id="mk" x1="0" y1="0" x2="1" y2="1">
          <stop offset="0" stopColor={a} />
          <stop offset="1" stopColor={b} />
        </linearGradient>
      </defs>
      {Array.from({ length: 7 }, (_, i) => {
        const t = (i + 0.5) / 7
        const x1 = 50 + 26 * Math.sin(t * Math.PI * 2 + phase), x2 = 50 + 26 * Math.sin(t * Math.PI * 2 + Math.PI + phase)
        return <line key={i} x1={x1} x2={x2} y1={8 + t * 84} y2={8 + t * 84} stroke="url(#mk)" strokeWidth={3.2} strokeLinecap="round" opacity={0.55} />
      })}
      <path d={pts(0)} fill="none" stroke="url(#mk)" strokeWidth={6} strokeLinecap="round" />
      <path d={pts(Math.PI)} fill="none" stroke="url(#mk)" strokeWidth={6} strokeLinecap="round" />
    </svg>
  )
}

// ============================================================ 5. step one
const CHR = [249, 242, 198, 190, 181, 171, 159, 145, 138, 134, 135, 133, 114, 107, 102, 90, 83, 80, 59, 64, 47, 51, 156]
const CHR_NAMES = [...Array.from({ length: 22 }, (_, i) => String(i + 1)), 'X']
const bands = CHR.map((len, i) => {
  const r = rng(100 + i)
  const out: { y: number; h: number; g: number }[] = []
  let y = 0
  while (y < len) {
    const h = 3 + r() * 10
    out.push({ y, h: Math.min(h, len - y), g: r() })
    y += h
  }
  return out
})
const dust5 = makeStars(240, 55)
const IDEO = { x0: 960 - 23 * 44 / 2, base: 650, k: 0.9 }

export const StepOne: React.FC<{ dur: number }> = ({ dur }) => {
  const f = useCurrentFrame()
  const draw = useCallback((ctx: CanvasRenderingContext2D, fr: number) => {
    const g = ctx.createRadialGradient(960, 420, 0, 960, 420, 1100)
    g.addColorStop(0, '#0d1830')
    g.addColorStop(1, '#010206')
    ctx.fillStyle = g
    ctx.fillRect(0, 0, W, H)
    drawStars(ctx, dust5, fr, 0.5)
  }, [])
  const scan = lerpc(f, 34, 132)
  const scanX = IDEO.x0 - 20 + scan * (23 * 44 + 40)
  const mark = easeOut(lerpc(f, 14, 44))
  const word = easeOut(lerpc(f, 22, 60))
  const tags = lerpc(f, 50, 72)
  const typed = COPY.step.tags.length
  const out = lerpc(f, dur - 16, dur, 1, 0)
  const flow = 'CRAM → BAM · INDEX · MD5 ✓ VERIFIED'
  const nflow = Math.floor(flow.length * lerpc(f, 100, 140))
  return (
    <AbsoluteFill style={{ opacity: out }}>
      <Canvas draw={draw} />
      <div style={{ position: 'absolute', left: 0, right: 0, top: 196, display: 'flex', flexDirection: 'column', alignItems: 'center', gap: 16 }}>
        <div style={{ opacity: mark, transform: `scale(${0.7 + 0.3 * mark}) rotate(${(1 - mark) * -40}deg)`, filter: 'drop-shadow(0 0 24px rgba(94,225,255,0.45))' }}>
          <Mark size={72} a="#5ee1ff" b="#a48bff" phase={f * 0.05} />
        </div>
        <div style={{ fontFamily: FONT_SERIF, fontSize: 64, color: '#f2f0ea', letterSpacing: `${0.34 + 0.4 * (1 - word)}em`, opacity: word, marginRight: '-0.34em' }}>GENOMEDOCK</div>
        <div style={{ fontFamily: FONT_MONO, fontSize: 13, letterSpacing: '0.42em', color: 'rgba(214,222,238,0.6)', opacity: tags }}>
          {COPY.step.tags.slice(0, Math.floor(typed * tags))}
          <span style={{ fontFamily: FONT_ZH, letterSpacing: '0.3em', marginLeft: 24 }}>{tags > 0.99 ? COPY.step.tagsZh : ''}</span>
        </div>
      </div>
      {/* karyotype ideogram, lit by a scanning line */}
      <svg width={W} height={H} style={{ position: 'absolute', inset: 0 }}>
        <defs>
          <linearGradient id="lit" x1="0" y1="1" x2="0" y2="0">
            <stop offset="0" stopColor="#5ee1ff" />
            <stop offset="1" stopColor="#a48bff" />
          </linearGradient>
        </defs>
        {CHR.map((len, i) => {
          const x = IDEO.x0 + i * 44
          const hgt = len * IDEO.k
          const appear = easeOut(lerpc(f, 20 + i * 1.6, 44 + i * 1.6))
          const lit = scanX > x + 10
          return (
            <g key={i} opacity={appear} transform={`translate(0 ${(1 - appear) * 20})`}>
              {[0, 11].map((dx) =>
                bands[i].map((b, k) => (
                  <rect
                    key={`${dx}-${k}`}
                    x={x + dx} y={IDEO.base - hgt + b.y * IDEO.k} width={8} height={Math.max(1, b.h * IDEO.k - 1)} rx={dx === 0 && k === 0 ? 4 : 1.5}
                    fill={lit ? 'url(#lit)' : `rgba(210,220,240,${0.14 + b.g * 0.3})`} opacity={lit ? 0.35 + b.g * 0.65 : 1}
                  />
                )),
              )}
              <text x={x + 9.5} y={IDEO.base + 26} textAnchor="middle" fontFamily="JetBrains Mono" fontSize={11} fill={lit ? '#bfefff' : 'rgba(210,220,240,0.4)'}>
                {CHR_NAMES[i]}
              </text>
            </g>
          )
        })}
        {scan > 0 && scan < 1 && (
          <g>
            <line x1={scanX} x2={scanX} y1={IDEO.base - 250} y2={IDEO.base + 10} stroke="#dff8ff" strokeWidth={1.5} />
            <rect x={scanX - 60} y={IDEO.base - 250} width={60} height={260} fill="url(#lit)" opacity={0.08} />
          </g>
        )}
      </svg>
      <div style={{ position: 'absolute', left: 0, right: 0, top: IDEO.base + 52, textAlign: 'center', fontFamily: FONT_MONO, fontSize: 14, letterSpacing: '0.3em', color: '#bfefff' }}>
        {flow.slice(0, nflow)}
        {nflow > 0 && nflow < flow.length && <span style={{ opacity: Math.floor(f / 4) % 2 }}>▍</span>}
      </div>
      <Eyebrow text={COPY.step.eyebrow} start={10} end={dur - 10} style={{ position: 'absolute', left: 150, top: 176 }} color="rgba(67,224,160,0.8)" />
      <Subtitle zh={COPY.step.line.zh} en={COPY.step.line.en} start={64} end={dur - 10} size={36} />
    </AbsoluteFill>
  )
}

// ============================================================ 6. the road ahead
const C6 = { x: 960, y: 488 }
const disk = (() => {
  const r = rng(61)
  return Array.from({ length: 5200 }, () => {
    const rad = 205 + Math.pow(r(), 1.8) * 360
    return { rad, th: r() * Math.PI * 2, w: (0.021 * Math.pow(205 / rad, 1.5)), s: Math.pow(r(), 2) * 2.4 + 0.5, h: gauss(r) * 5 }
  })
})()
const inner = makeHelix(1400, 71, 0.2, 2.5)
const stars6 = makeStars(520, 13)

function ringChars(f: number) {
  const text = COPY.road.ring.repeat(2)
  const n = text.length
  return Array.from(text).map((c, i) => {
    const th = f * 0.0045 + (i / n) * Math.PI * 2
    return { c, th, front: Math.sin(th) > 0 }
  })
}

export const Road: React.FC<{ dur: number }> = ({ dur }) => {
  const draw = useCallback(
    (ctx: CanvasRenderingContext2D, f: number) => {
      ctx.fillStyle = '#000'
      ctx.fillRect(0, 0, W, H)
      const push = 1 + 0.2 * easeInOut(f / dur)
      const glowUp = easeIn(lerpc(f, dur - 40, dur))
      ctx.save()
      ctx.translate(C6.x, C6.y)
      ctx.scale(push, push)
      ctx.translate(-C6.x, -C6.y)
      drawStars(ctx, stars6, f, 0.75)
      // nebula
      ctx.globalCompositeOperation = 'lighter'
      const neb = ctx.createRadialGradient(C6.x, C6.y, 0, C6.x, C6.y, 760)
      neb.addColorStop(0, 'rgba(255,150,110,0.16)')
      neb.addColorStop(0.5, 'rgba(160,60,110,0.08)')
      neb.addColorStop(1, 'rgba(0,0,0,0)')
      ctx.fillStyle = neb
      ctx.fillRect(0, 0, W, H)
      const tilt = -0.07
      const ct = Math.cos(tilt), st = Math.sin(tilt)
      const warm = glow('#ffc28a', 32, 0.25)
      const rose = glow('#ff8fa8', 32, 0.22)
      const white = glow('#fff3e0', 32, 0.3)
      const pass = (front: boolean) => {
        for (const p of disk) {
          const th = p.th + f * p.w
          const sn = Math.sin(th)
          if (sn > 0 !== front) continue
          const x0 = Math.cos(th) * p.rad, y0 = sn * p.rad * 0.24 + p.h
          const x = C6.x + x0 * ct - y0 * st, y = C6.y + x0 * st + y0 * ct
          const inner = p.rad < 300
          const s = p.s * 4 * (front ? 1.1 : 0.85)
          ctx.globalAlpha = (front ? 0.85 : 0.45) * (inner ? 1 : 0.7)
          ctx.drawImage(inner ? (p.s > 2 ? white : warm) : rose, x - s / 2, y - s / 2, s, s)
        }
      }
      const ring = ringChars(f)
      const text = (front: boolean) => {
        ctx.textAlign = 'center'
        ctx.textBaseline = 'middle'
        for (const ch of ring) {
          if (ch.front !== front) continue
          const a = 640, b = 210
          const x0 = Math.cos(ch.th) * a, y0 = Math.sin(ch.th) * b
          const x = C6.x + x0 * ct - y0 * st, y = C6.y + x0 * st + y0 * ct
          const ang = Math.atan2(Math.cos(ch.th) * b, -Math.sin(ch.th) * a) + tilt
          const depth = (Math.sin(ch.th) + 1) / 2
          ctx.save()
          ctx.translate(x, y)
          ctx.rotate(ang)
          ctx.globalAlpha = (0.18 + 0.7 * depth) * lerpc(f, 10, 50)
          ctx.fillStyle = '#f3e6d8'
          ctx.font = `400 ${14 + 12 * depth}px 'JetBrains Mono'`
          ctx.fillText(ch.c, 0, 0)
          ctx.restore()
        }
      }
      text(false)
      pass(false)
      // the cell: bright membrane, translucent body, a helix inside
      const R = 150 * (1 + 0.25 * glowUp)
      ctx.globalCompositeOperation = 'source-over'
      const body = ctx.createRadialGradient(C6.x, C6.y, 0, C6.x, C6.y, R)
      body.addColorStop(0, 'rgba(30,20,40,0.55)')
      body.addColorStop(0.82, 'rgba(18,10,24,0.85)')
      body.addColorStop(1, 'rgba(10,6,14,0.2)')
      ctx.fillStyle = body
      ctx.beginPath()
      ctx.arc(C6.x, C6.y, R, 0, Math.PI * 2)
      ctx.fill()
      ctx.globalCompositeOperation = 'lighter'
      drawHelix(ctx, inner, { cx: C6.x, cy: C6.y, L: 900, R: 70, turns: 2.5, rot: f * 0.05, yaw: -0.3, roll: 0.9, D: 3600, alpha: 0.9, sizeMul: 0.8 })
      const rim = ctx.createRadialGradient(C6.x, C6.y, R * 0.86, C6.x, C6.y, R * 1.32)
      rim.addColorStop(0, 'rgba(255,190,140,0)')
      rim.addColorStop(0.28, `rgba(255,214,170,${0.85 + 0.15 * Math.sin(f / 12)})`)
      rim.addColorStop(0.45, 'rgba(255,140,120,0.35)')
      rim.addColorStop(1, 'rgba(255,120,120,0)')
      ctx.fillStyle = rim
      ctx.beginPath()
      ctx.arc(C6.x, C6.y, R * 1.32, 0, Math.PI * 2)
      ctx.fill()
      // lensed arc over the top
      ctx.strokeStyle = 'rgba(255,220,180,0.55)'
      ctx.lineWidth = 2
      ctx.beginPath()
      ctx.ellipse(C6.x, C6.y + 8, R * 1.22, R * 1.12, tilt, Math.PI * 1.05, Math.PI * 1.95)
      ctx.stroke()
      pass(true)
      text(true)
      ctx.restore()
      if (glowUp > 0) {
        ctx.globalCompositeOperation = 'lighter'
        ctx.globalAlpha = glowUp
        ctx.drawImage(glow('#ffe2c4', 128, 0.2), C6.x - 900 * glowUp, C6.y - 900 * glowUp, 1800 * glowUp, 1800 * glowUp)
      }
    },
    [dur],
  )
  const f = useCurrentFrame()
  const age = 80 - 62 * easeInOut(lerpc(f, 150, 292))
  const hud = Math.min(lerpc(f, 20, 40), lerpc(f, dur - 26, dur - 10, 1, 0))
  const fade = Math.min(lerpc(f, 0, 14), lerpc(f, dur - 12, dur, 1, 0))
  const L = COPY.road.lines
  return (
    <AbsoluteFill style={{ opacity: fade }}>
      <Canvas draw={draw} />
      <div style={{ position: 'absolute', left: 150, top: 176, opacity: hud, color: '#f3ede4' }}>
        <Eyebrow text={COPY.road.ageLabel} start={20} style={{ fontSize: 13 }} />
        <div style={{ fontFamily: FONT_SERIF, fontSize: 58, marginTop: 6, fontVariantNumeric: 'tabular-nums' }}>
          <i>age</i> = {age.toFixed(1)}
        </div>
      </div>
      <Eyebrow text={COPY.road.eyebrow} start={24} end={dur - 10} style={{ position: 'absolute', right: 150, top: 190 }} />
      <Subtitle zh={L[0].zh} en={L[0].en} start={28} end={116} align="center" bottom={176} size={36} />
      <Subtitle zh={L[1].zh} en={L[1].en} start={120} end={214} align="center" bottom={176} size={36} />
      <Subtitle zh={L[2].zh} en={L[2].en} start={218} end={dur - 8} align="center" bottom={176} size={36} />
    </AbsoluteFill>
  )
}

// ============================================================ 7. the constellation
const stars7 = makeStars(900, 17)
const helixStars = (() => {
  const pts: { x: number; y: number; s: number }[][] = [[], []]
  for (let i = 0; i < 15; i++) {
    const x = 470 + i * 70
    const y = Math.sin(i * 0.62) * 118
    pts[0].push({ x, y: 460 + y, s: 1 })
    pts[1].push({ x, y: 460 - y, s: 1 })
  }
  return pts
})()
const web = (() => {
  const r = rng(77)
  const pick = () => stars7[Math.floor(r() * stars7.length)]
  const out: [number, number, number, number, number][] = []
  while (out.length < 110) {
    const a = pick()
    const b = stars7.filter((s) => Math.hypot(s.x - a.x, s.y - a.y) < 170 && s !== a)[0]
    if (b) out.push([a.x, a.y, b.x, b.y, r()])
  }
  return out
})()

export const Constellation: React.FC<{ dur: number }> = ({ dur }) => {
  const draw = useCallback(
    (ctx: CanvasRenderingContext2D, f: number) => {
      ctx.fillStyle = '#000'
      ctx.fillRect(0, 0, W, H)
      const conv = easeIn(lerpc(f, dur - 30, dur - 8))
      const burst = easeOut(lerpc(f, dur - 12, dur))
      const cx = 960, cy = 460
      const mv = (x: number, y: number) => [x + (cx - x) * conv, y + (cy - y) * conv] as const
      // background stars
      ctx.globalCompositeOperation = 'lighter'
      const w = glow('#e8eeff', 32, 0.3)
      const amber = glow('#ffc890', 32, 0.3)
      for (const s of stars7) {
        const [x, y] = mv(s.x, s.y)
        const sz = s.s * 3.4
        ctx.globalAlpha = (0.5 + 0.5 * Math.sin(f / 16 + s.tw)) * 0.8
        ctx.drawImage(s.warm > 0.75 ? amber : w, x - sz / 2, y - sz / 2, sz, sz)
      }
      // amber web
      ctx.lineWidth = 1
      for (const [x1, y1, x2, y2, t] of web) {
        const a = smooth(f, 40 + t * 40, 60 + t * 40) * (1 - conv)
        if (a <= 0) continue
        ctx.globalAlpha = a * 0.28
        ctx.strokeStyle = '#ff9d6a'
        ctx.beginPath()
        ctx.moveTo(x1, y1)
        ctx.lineTo(x2, y2)
        ctx.stroke()
      }
      // helix constellation
      const segs: [number, number, number, number, number][] = []
      for (const chain of helixStars) for (let i = 0; i < chain.length - 1; i++) segs.push([chain[i].x, chain[i].y, chain[i + 1].x, chain[i + 1].y, i])
      for (let i = 0; i < 15; i += 2) segs.push([helixStars[0][i].x, helixStars[0][i].y, helixStars[1][i].x, helixStars[1][i].y, i + 0.5])
      ctx.lineWidth = 1.3
      for (const [x1, y1, x2, y2, i] of segs) {
        const t = lerpc(f, 8 + i * 4, 18 + i * 4)
        if (t <= 0) continue
        const [a1, b1] = mv(x1, y1)
        const [a2, b2] = mv(x2, y2)
        ctx.globalAlpha = 0.75
        ctx.strokeStyle = '#dfe8ff'
        ctx.beginPath()
        ctx.moveTo(a1, b1)
        ctx.lineTo(a1 + (a2 - a1) * t, b1 + (b2 - b1) * t)
        ctx.stroke()
      }
      for (const chain of helixStars)
        for (const [i, p] of chain.entries()) {
          const on = smooth(f, 4 + i * 4, 14 + i * 4)
          const [x, y] = mv(p.x, p.y)
          const s = 16 * on * (1 + 0.15 * Math.sin(f / 7 + i))
          ctx.globalAlpha = on
          ctx.drawImage(w, x - s / 2, y - s / 2, s, s)
        }
      // starburst
      if (burst > 0) {
        ctx.globalAlpha = 1
        const r = rng(5)
        for (let k = 0; k < 90; k++) {
          const ang = r() * Math.PI * 2
          const len = (120 + r() * 520) * burst
          ctx.strokeStyle = `rgba(255,244,228,${0.5 * (1 - burst * 0.6)})`
          ctx.lineWidth = 1 + r() * 2
          ctx.beginPath()
          ctx.moveTo(cx + Math.cos(ang) * len * 0.2, cy + Math.sin(ang) * len * 0.2)
          ctx.lineTo(cx + Math.cos(ang) * len, cy + Math.sin(ang) * len)
          ctx.stroke()
        }
        const s = 1600 * burst
        ctx.drawImage(glow('#fff6ea', 128, 0.35), cx - s / 2, cy - s / 2, s, s)
      }
    },
    [dur],
  )
  const f = useCurrentFrame()
  return (
    <AbsoluteFill style={{ opacity: lerpc(f, 0, 12) }}>
      <Canvas draw={draw} />
      <Subtitle zh={COPY.stars.line.zh} en={COPY.stars.line.en} eyebrow={COPY.stars.eyebrow} start={14} end={dur - 22} />
    </AbsoluteFill>
  )
}

// ============================================================ 8. the end card
const CREAM = '#f1ede5'
const INKC = '#1c1b1f'
const QR: React.FC<{ file: string; label: string; show: number }> = ({ file, label, show }) => (
  <div style={{ opacity: show, transform: `translateY(${(1 - show) * 24}px)`, display: 'flex', flexDirection: 'column', alignItems: 'center', gap: 12 }}>
    <div style={{ background: '#fff', padding: 10, borderRadius: 16, border: '1px solid rgba(0,0,0,0.08)', boxShadow: '0 18px 50px rgba(60,40,20,0.12)' }}>
      <Img src={staticFile(file)} style={{ width: 226, height: 'auto', display: 'block', borderRadius: 8 }} />
    </div>
    <div style={{ fontFamily: `${FONT_MONO}, ${FONT_ZH}`, fontSize: 13, letterSpacing: '0.24em', color: '#6d675d' }}>{label}</div>
  </div>
)

export const Card: React.FC<{ dur: number }> = ({ dur }) => {
  const f = useCurrentFrame()
  const cx = 960, cy = 250
  const grid = easeOut(lerpc(f, 2, 48))
  const mark = easeOut(lerpc(f, 8, 40))
  const word = easeOut(lerpc(f, 16, 58))
  const tag = lerpc(f, 40, 64)
  const ask = easeOut(lerpc(f, 66, 96))
  const perk = lerpc(f, 104, 124)
  const white = 1 - easeOut(lerpc(f, 0, 18))
  const out = lerpc(f, dur - 20, dur, 1, 0)
  const c = COPY.card
  return (
    <AbsoluteFill style={{ background: CREAM, opacity: out }}>
      <svg width={W} height={H} style={{ position: 'absolute', inset: 0 }}>
        {Array.from({ length: 9 }, (_, i) => (
          <circle key={i} cx={cx} cy={cy} r={(90 + i * 125) * (0.92 + 0.08 * grid)} fill="none" stroke="rgba(60,45,30,0.09)" strokeWidth={1} opacity={clamp01(grid * 1.4 - i * 0.08)} />
        ))}
        {Array.from({ length: 24 }, (_, i) => {
          const a = (i / 24) * Math.PI * 2
          return <line key={i} x1={cx + Math.cos(a) * 90} y1={cy + Math.sin(a) * 90} x2={cx + Math.cos(a) * 1200 * grid} y2={cy + Math.sin(a) * 1200 * grid} stroke="rgba(60,45,30,0.05)" />
        })}
        {Array.from({ length: 36 }, (_, i) => {
          const r = rng(300 + i)
          const ring = 1 + Math.floor(r() * 7)
          const a = r() * Math.PI * 2 + f * 0.002 * (ring % 2 ? 1 : -1)
          return <circle key={i} cx={cx + Math.cos(a) * (90 + ring * 125)} cy={cy + Math.sin(a) * (90 + ring * 125)} r={1.6} fill="rgba(60,45,30,0.35)" opacity={grid} />
        })}
      </svg>
      <div style={{ position: 'absolute', left: 0, right: 0, top: cy - 48, display: 'flex', justifyContent: 'center', opacity: mark, transform: `scale(${0.6 + 0.4 * mark}) rotate(${(1 - mark) * -60}deg)` }}>
        <Mark size={96} a="#2458d6" b="#6a4fd8" phase={f * 0.03} />
      </div>
      <div style={{ position: 'absolute', left: 0, right: 0, top: cy + 70, textAlign: 'center' }}>
        <div style={{ fontFamily: FONT_SERIF, fontSize: 66, color: INKC, letterSpacing: `${0.34 + 0.5 * (1 - word)}em`, marginRight: '-0.34em', opacity: word }}>GENOMEDOCK</div>
        <div style={{ opacity: tag, marginTop: 14 }}>
          <div style={{ fontFamily: FONT_ZH, fontSize: 24, color: '#2d2b30', letterSpacing: '0.2em' }}>{c.tagline}</div>
          <div style={{ fontFamily: FONT_SERIF, fontStyle: 'italic', fontSize: 22, color: '#6d675d', marginTop: 6 }}>{c.taglineEn}</div>
        </div>
      </div>
      <div style={{ position: 'absolute', left: 0, right: 0, top: 520, display: 'flex', justifyContent: 'center', alignItems: 'center', gap: 100 }}>
        <QR file="alipay.png" label={c.alipay} show={ask} />
        <div style={{ textAlign: 'center', opacity: ask, transform: `translateY(${(1 - ask) * 24}px)`, width: 380 }}>
          <div style={{ fontFamily: FONT_ZH, fontSize: 28, color: '#2d2b30', letterSpacing: '0.24em' }}>{c.ask}</div>
          <div style={{ fontFamily: FONT_SERIF, fontSize: 132, color: INKC, lineHeight: 1.05, margin: '6px 0 2px' }}>{c.amount}</div>
          <div style={{ fontFamily: FONT_SERIF, fontStyle: 'italic', fontSize: 24, color: '#6d675d' }}>{c.askEn}</div>
        </div>
        <QR file="wechat.png" label={c.wechat} show={ask} />
      </div>
      <div style={{ position: 'absolute', left: 0, right: 0, top: 910, textAlign: 'center', opacity: perk, fontFamily: `${FONT_MONO}, ${FONT_ZH}`, fontSize: 13, letterSpacing: '0.26em', color: '#7a7368' }}>{c.perk}</div>
      <AbsoluteFill style={{ background: '#fff', opacity: white }} />
    </AbsoluteFill>
  )
}

// ============================================================ 9. outro
const dust9 = makeStars(160, 91)
export const Outro: React.FC<{ dur: number }> = ({ dur }) => {
  const f = useCurrentFrame()
  const draw = useCallback((ctx: CanvasRenderingContext2D, fr: number) => {
    ctx.fillStyle = '#000'
    ctx.fillRect(0, 0, W, H)
    drawStars(ctx, dust9, fr, 0.6, 1 + fr * 0.002)
  }, [])
  const o = Math.min(lerpc(f, 4, 20), lerpc(f, dur - 16, dur, 1, 0))
  return (
    <AbsoluteFill style={{ opacity: o }}>
      <Canvas draw={draw} />
      <div style={{ position: 'absolute', left: 0, right: 0, top: 470, textAlign: 'center', fontFamily: FONT_SERIF, fontStyle: 'italic', fontSize: 40, color: '#ece7de' }}>{COPY.outro.repo}</div>
      <div style={{ position: 'absolute', left: 0, right: 0, top: 560, textAlign: 'center', fontFamily: `${FONT_ZH}`, fontSize: 14, letterSpacing: '0.08em', color: 'rgba(220,220,225,0.45)' }}>{COPY.outro.note}</div>
    </AbsoluteFill>
  )
}
