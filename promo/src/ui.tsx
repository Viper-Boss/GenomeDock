// SPDX-License-Identifier: AGPL-3.0-only
import React from 'react'
import { AbsoluteFill, interpolate, random, spring, useCurrentFrame, useVideoConfig } from 'remotion'

export const FONT = "'Noto Sans SC', 'Noto Sans CJK SC', sans-serif"
export const C = {
  text: '#eef4ff',
  soft: '#a9b8d6',
  cyan: '#4fd8ff',
  violet: '#9b7bff',
  pink: '#ff6fae',
  gold: '#ffd166',
  green: '#3ddc97',
  red: '#ff4d5e',
}

/** Deep-space background; `hue` shifts the two glows (0..1). */
export const Background: React.FC<{ a?: string; b?: string }> = ({ a = '#2b1e6b', b = '#0c4a6e' }) => {
  const f = useCurrentFrame()
  const dx = Math.sin(f / 90) * 60
  const dy = Math.cos(f / 110) * 80
  return (
    <AbsoluteFill
      style={{
        background: `radial-gradient(900px 900px at ${820 + dx}px ${180 + dy}px, ${a} 0%, transparent 65%), radial-gradient(900px 900px at ${160 - dx}px ${1780 - dy}px, ${b} 0%, transparent 65%), #04060e`,
      }}
    />
  )
}

export const Stars: React.FC<{ n?: number; speed?: number; seed?: string }> = ({ n = 140, speed = 0, seed = 's' }) => {
  const f = useCurrentFrame()
  const { width, height } = useVideoConfig()
  return (
    <AbsoluteFill>
      {Array.from({ length: n }, (_, i) => {
        const x = random(`${seed}x${i}`) * width
        const y0 = random(`${seed}y${i}`) * height
        const size = 1.5 + random(`${seed}s${i}`) * 3
        const y = (((y0 + f * speed * (0.4 + size / 3)) % height) + height) % height
        const tw = 0.25 + 0.75 * Math.abs(Math.sin(f / 25 + i))
        const streak = speed > 4 ? speed * size * 1.5 : size
        return (
          <div
            key={i}
            style={{ position: 'absolute', left: x, top: y, width: size, height: streak, borderRadius: size, background: '#fff', opacity: tw * 0.8 }}
          />
        )
      })}
    </AbsoluteFill>
  )
}

/** 3D-looking rotating DNA double helix. */
export const Helix: React.FC<{ rungs?: number; gap?: number; radius?: number; speed?: number; style?: React.CSSProperties }> = ({
  rungs = 22,
  gap = 62,
  radius = 190,
  speed = 0.06,
  style,
}) => {
  const f = useCurrentFrame()
  return (
    <div style={{ position: 'absolute', width: radius * 2 + 40, height: rungs * gap, ...style }}>
      {Array.from({ length: rungs }, (_, i) => {
        const ph = f * speed + i * 0.42
        const x = Math.sin(ph) * radius
        const z = Math.cos(ph)
        const cx = radius + 20
        const y = i * gap
        const dot = (xx: number, zz: number, color: string) => {
          const s = 16 + 10 * ((zz + 1) / 2)
          return (
            <div
              style={{
                position: 'absolute', left: cx + xx - s / 2, top: y - s / 2, width: s, height: s, borderRadius: s,
                background: color, boxShadow: `0 0 ${18 + 14 * zz}px ${color}`, opacity: 0.45 + 0.55 * ((zz + 1) / 2), zIndex: zz > 0 ? 2 : 0,
              }}
            />
          )
        }
        return (
          <React.Fragment key={i}>
            <div
              style={{
                position: 'absolute', left: cx - Math.abs(x), top: y - 1.5, width: Math.abs(x) * 2, height: 3,
                background: `linear-gradient(90deg, ${C.cyan}, ${C.violet}, ${C.pink})`, opacity: 0.35, zIndex: 1,
              }}
            />
            {dot(x, z, C.cyan)}
            {dot(-x, -z, C.pink)}
          </React.Fragment>
        )
      })}
    </div>
  )
}

/** Text with `**gold**` highlights. */
export const Rich: React.FC<{ text: string; gold?: string }> = ({ text, gold = C.gold }) => (
  <>
    {text.split('**').map((part, i) =>
      i % 2 ? (
        <span key={i} style={{ color: gold, textShadow: `0 0 30px ${gold}88` }}>{part}</span>
      ) : (
        <React.Fragment key={i}>{part}</React.Fragment>
      ),
    )}
  </>
)

/** Fade + rise in at `start` (frames). */
export const useIn = (start: number, dist = 40) => {
  const f = useCurrentFrame()
  const { fps } = useVideoConfig()
  const s = spring({ frame: f - start, fps, config: { damping: 18, stiffness: 120 } })
  return { opacity: interpolate(f - start, [0, 10], [0, 1], { extrapolateLeft: 'clamp', extrapolateRight: 'clamp' }), transform: `translateY(${(1 - s) * dist}px)` }
}

/** Fade the whole scene in and out. */
export const Scene: React.FC<{ dur: number; children: React.ReactNode; fadeIn?: number; fadeOut?: number }> = ({ dur, children, fadeIn = 10, fadeOut = 10 }) => {
  const f = useCurrentFrame()
  const cl = { extrapolateLeft: 'clamp', extrapolateRight: 'clamp' } as const
  const o = Math.min(
    fadeIn > 0 ? interpolate(f, [0, fadeIn], [0, 1], cl) : 1,
    fadeOut > 0 ? interpolate(f, [dur - fadeOut, dur], [1, 0], cl) : 1,
  )
  return <AbsoluteFill style={{ opacity: o, fontFamily: FONT, color: C.text }}>{children}</AbsoluteFill>
}

/** Characters (zh) or words (en) popping in one by one. */
export const Typewriter: React.FC<{ text: string; start: number; per?: number; style?: React.CSSProperties }> = ({ text, start, per = 2, style }) => {
  const f = useCurrentFrame()
  const parts: { s: string; gold: boolean }[] = []
  text.split('**').forEach((seg, i) => {
    const units = /[一-鿿]/.test(seg) ? Array.from(seg) : seg.split(/(?<=\s)/)
    units.forEach((u) => parts.push({ s: u, gold: i % 2 === 1 }))
  })
  return (
    <div style={style}>
      {parts.map((p, i) => {
        const t = f - start - i * per
        const o = interpolate(t, [0, 6], [0, 1], { extrapolateLeft: 'clamp', extrapolateRight: 'clamp' })
        const y = interpolate(t, [0, 8], [24, 0], { extrapolateLeft: 'clamp', extrapolateRight: 'clamp' })
        return (
          <span
            key={i}
            style={{
              display: 'inline-block', whiteSpace: 'pre', opacity: o, transform: `translateY(${y}px)`,
              color: p.gold ? C.gold : undefined, textShadow: p.gold ? `0 0 30px ${C.gold}88` : undefined,
            }}
          >
            {p.s}
          </span>
        )
      })}
    </div>
  )
}

export const Chip: React.FC<{ color: string; children: React.ReactNode; size?: number }> = ({ color, children, size = 34 }) => (
  <span
    style={{
      display: 'inline-flex', alignItems: 'center', gap: 10, padding: `${size * 0.25}px ${size * 0.7}px`, borderRadius: 999,
      fontSize: size, fontWeight: 700, color, background: `${color}22`, border: `2px solid ${color}66`,
    }}
  >
    {children}
  </span>
)
