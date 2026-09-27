// SPDX-License-Identifier: AGPL-3.0-only
import React from 'react'
import { AbsoluteFill, useCurrentFrame } from 'remotion'
import { BAR_H, FONT_MONO, FONT_SERIF, FONT_ZH, H, W, clamp01, easeOut, lerpc } from './lib'

const INK = '#eef1f8'
const SOFT = 'rgba(214, 222, 238, 0.62)'
const FAINT = 'rgba(214, 222, 238, 0.45)'

/** Tiny mono label with a leading rule: "—— PALE BLUE DOT · 暗淡蓝点". */
export const Eyebrow: React.FC<{ text: string; start: number; end?: number; style?: React.CSSProperties; color?: string }> = ({ text, start, end = 1e9, style, color = FAINT }) => {
  const f = useCurrentFrame()
  const o = Math.min(lerpc(f, start, start + 18), lerpc(f, end - 14, end, 1, 0))
  const rule = easeOut(lerpc(f, start, start + 24))
  return (
    <div style={{ display: 'flex', alignItems: 'center', gap: 18, opacity: o, fontFamily: `${FONT_MONO}, ${FONT_ZH}`, fontSize: 15, letterSpacing: '0.34em', color, ...style }}>
      <span style={{ width: 54 * rule, height: 1, background: color }} />
      <span>{text}</span>
    </div>
  )
}

/** Chinese line revealed character by character (blur → sharp), English italic below. */
export const Subtitle: React.FC<{
  zh: string
  en: string
  start: number
  end: number
  eyebrow?: string
  x?: number
  bottom?: number
  size?: number
  align?: 'left' | 'center'
}> = ({ zh, en, start, end, eyebrow, x = 150, bottom = BAR_H + 64, size = 40, align = 'left' }) => {
  const f = useCurrentFrame()
  const out = lerpc(f, end - 14, end, 1, 0)
  const outBlur = lerpc(f, end - 14, end, 0, 8)
  const chars = Array.from(zh)
  const enT = lerpc(f, start + 10 + chars.length * 1.1, start + 34 + chars.length * 1.1)
  const box: React.CSSProperties =
    align === 'center' ? { left: 0, right: 0, textAlign: 'center', alignItems: 'center' } : { left: x, right: 120, alignItems: 'flex-start' }
  return (
    <div style={{ position: 'absolute', bottom, display: 'flex', flexDirection: 'column', gap: 12, opacity: out, filter: `blur(${outBlur}px)`, ...box }}>
      {eyebrow && <Eyebrow text={eyebrow} start={start - 12} end={end} />}
      <div style={{ fontFamily: FONT_ZH, fontSize: size, fontWeight: 400, color: INK, letterSpacing: '0.06em', whiteSpace: 'pre' }}>
        {chars.map((c, i) => {
          const t = lerpc(f, start + i * 1.1, start + i * 1.1 + 14)
          return (
            <span key={i} style={{ display: 'inline-block', opacity: t, filter: `blur(${(1 - t) * 10}px)`, transform: `translateX(${(1 - easeOut(t)) * 8}px)` }}>
              {c}
            </span>
          )
        })}
      </div>
      <div style={{ fontFamily: FONT_SERIF, fontStyle: 'italic', fontSize: size * 0.6, color: SOFT, letterSpacing: '0.01em', opacity: enT, filter: `blur(${(1 - enT) * 6}px)` }}>
        {en}
      </div>
    </div>
  )
}

/** Circle marker + leader line + two-line label, drawn in over time. */
export const Callout: React.FC<{ x: number; y: number; dx: number; dy: number; lines: string[]; start: number; end?: number; width?: number; color?: string }> = ({
  x, y, dx, dy, lines, start, end = 1e9, width = 360, color = 'rgba(230,236,250,0.75)',
}) => {
  const f = useCurrentFrame()
  const ring = easeOut(lerpc(f, start, start + 14))
  const lead = easeOut(lerpc(f, start + 8, start + 30))
  const rule = easeOut(lerpc(f, start + 26, start + 46))
  const text = lerpc(f, start + 34, start + 52)
  const out = lerpc(f, end - 14, end, 1, 0)
  const len = Math.hypot(dx, dy)
  const ux = dx / len, uy = dy / len
  const lx = x + ux * 12, ly = y + uy * 12
  const ex = lx + (dx - ux * 12) * lead, ey = ly + (dy - uy * 12) * lead
  const right = dx >= 0
  return (
    <AbsoluteFill style={{ opacity: out }}>
      <svg width={W} height={H} style={{ position: 'absolute', inset: 0 }}>
        <circle cx={x} cy={y} r={11 * ring} fill="none" stroke={color} strokeWidth={1.2} opacity={ring} />
        <circle cx={x} cy={y} r={2.2} fill={color} opacity={ring} />
        <line x1={lx} y1={ly} x2={ex} y2={ey} stroke={color} strokeWidth={1} />
        <line x1={x + dx} y1={y + dy} x2={x + dx + (right ? 1 : -1) * width * rule} y2={y + dy} stroke={color} strokeWidth={1} opacity={0.8} />
      </svg>
      <div
        style={{
          position: 'absolute', top: y + dy - 30, left: right ? x + dx : undefined, right: right ? undefined : W - (x + dx), width,
          textAlign: right ? 'left' : 'right', fontFamily: `${FONT_MONO}, ${FONT_ZH}`, fontSize: 14, letterSpacing: '0.28em', color, opacity: text,
          filter: `blur(${(1 - text) * 4}px)`,
        }}
      >
        <div style={{ color: '#fff', marginBottom: 20 }}>{lines[0]}</div>
        {lines[1] && <div style={{ fontSize: 12.5, opacity: 0.7 }}>{lines[1]}</div>}
      </div>
    </AbsoluteFill>
  )
}

export const Letterbox: React.FC = () => (
  <AbsoluteFill style={{ pointerEvents: 'none' }}>
    <div style={{ position: 'absolute', left: 0, right: 0, top: 0, height: BAR_H, background: '#000' }} />
    <div style={{ position: 'absolute', left: 0, right: 0, bottom: 0, height: BAR_H, background: '#000' }} />
  </AbsoluteFill>
)

/** Film grain + vignette. */
export const Grain: React.FC<{ strength?: number; vignette?: number }> = ({ strength = 0.07, vignette = 1 }) => {
  const f = useCurrentFrame()
  return (
    <AbsoluteFill style={{ pointerEvents: 'none' }}>
      <AbsoluteFill style={{ opacity: vignette, background: 'radial-gradient(ellipse 75% 70% at 50% 50%, transparent 55%, rgba(0,0,0,0.55) 100%)' }} />
      <svg width={W} height={H} style={{ position: 'absolute', inset: 0, opacity: strength, mixBlendMode: 'overlay' }}>
        <filter id="grain">
          <feTurbulence type="fractalNoise" baseFrequency="0.9" numOctaves="2" seed={f % 17} stitchTiles="stitch" />
          <feColorMatrix type="saturate" values="0" />
        </filter>
        <rect width="100%" height="100%" filter="url(#grain)" />
      </svg>
    </AbsoluteFill>
  )
}

/** Full-screen flash (white) with a quick attack and slow release. */
export const Flash: React.FC<{ at: number; color?: string; hold?: number; release?: number }> = ({ at, color = '#fff', hold = 4, release = 22 }) => {
  const f = useCurrentFrame()
  const o = f < at - 6 ? 0 : f < at ? lerpc(f, at - 6, at) : Math.max(0, 1 - clamp01((f - at - hold) / release))
  return <AbsoluteFill style={{ background: color, opacity: o, pointerEvents: 'none' }} />
}

/** Group digits with thin spaces: 2 700 000 000. */
export const groupDigits = (n: number) => Math.round(n).toString().replace(/\B(?=(\d{3})+(?!\d))/g, ' ')
