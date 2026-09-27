// SPDX-License-Identifier: AGPL-3.0-only
import React from 'react'
import { AbsoluteFill, Easing, Img, interpolate, spring, staticFile, useCurrentFrame, useVideoConfig } from 'remotion'
import { AlertTriangle, Bus, Check, MousePointerClick, Dna, Droplet, Gift, Heart, HeartPulse, Infinity as InfinityIcon, PersonStanding, Rocket, ScanFace, Sparkles } from 'lucide-react'
import { C, Chip, Helix, Rich, Scene, Stars, Typewriter, useIn, Background } from './ui'
import { REPO, type Copy } from './content'

const clamp = { extrapolateLeft: 'clamp', extrapolateRight: 'clamp' } as const
const center: React.CSSProperties = { position: 'absolute', left: 80, right: 80, textAlign: 'center' }

// ------------------------------------------------------------------ 1. hook
export const Hook: React.FC<{ c: Copy; dur: number }> = ({ c, dur }) => {
  const f = useCurrentFrame()
  const zoom = interpolate(f, [0, dur], [1, 1.15])
  return (
    <Scene dur={dur} fadeIn={0}>
      <Background />
      <Stars seed="hook" />
      <AbsoluteFill style={{ alignItems: 'center', justifyContent: 'center', transform: `scale(${zoom})` }}>
        <Helix rungs={24} radius={220} style={{ top: 600, left: 290, transform: 'rotate(14deg)', opacity: 0.9 }} />
      </AbsoluteFill>
      <Typewriter text={c.hook[0]} start={6} per={3} style={{ ...center, top: 250, fontSize: 76, fontWeight: 700, color: C.soft }} />
      <Typewriter text={c.hook[1]} start={32} per={3} style={{ ...center, top: 360, fontSize: 104, fontWeight: 900, lineHeight: 1.2 }} />
    </Scene>
  )
}

// --------------------------------------------------------- 2. the developer
export const Developer: React.FC<{ c: Copy; dur: number }> = ({ c, dur }) => {
  const f = useCurrentFrame()
  const { fps } = useVideoConfig()
  const pct = interpolate(f, [75, 150], [100, 3], { ...clamp, easing: Easing.inOut(Easing.cubic) })
  const low = f > 150
  const barColor = pct > 50 ? C.green : pct > 20 ? C.gold : C.red
  const beat = 1 + 0.14 * Math.max(0, Math.sin((f / fps) * Math.PI * 2.2)) ** 6
  const shake = low ? Math.sin(f * 1.7) * 6 * interpolate(f, [150, 175], [1, 0], clamp) : 0
  return (
    <Scene dur={dur}>
      <Background a="#3a1650" b="#10244a" />
      <Stars seed="dev" n={90} />
      <div style={{ ...center, top: 300, fontSize: 60, fontWeight: 700, color: C.soft, ...useIn(4) }}>{c.dev1}</div>
      <div style={{ ...center, top: 400, display: 'flex', justifyContent: 'center', alignItems: 'center', gap: 30, ...useIn(18, 60) }}>
        <Heart size={c.dev2.length > 6 ? 100 : 130} color={C.pink} fill={C.pink} style={{ transform: `scale(${beat})`, filter: `drop-shadow(0 0 30px ${C.pink})` }} />
        <span
          style={{
            fontSize: c.dev2.length > 6 ? 100 : 170, fontWeight: 900, lineHeight: 1.1, whiteSpace: 'nowrap',
            background: `linear-gradient(90deg, #fff, ${C.pink})`, WebkitBackgroundClip: 'text', color: 'transparent',
          }}
        >
          {c.dev2}
        </span>
      </div>
      {/* token battery */}
      <div style={{ position: 'absolute', left: 140, right: 140, top: 800, ...useIn(62), transform: `translateX(${shake}px)` }}>
        <div style={{ display: 'flex', justifyContent: 'space-between', fontSize: 38, fontWeight: 700, color: C.soft, marginBottom: 18 }}>
          <span>{c.tokenLabel}</span>
          <span style={{ color: barColor, fontVariantNumeric: 'tabular-nums' }}>{Math.round(pct)}%</span>
        </div>
        <div style={{ position: 'relative', height: 110, borderRadius: 26, border: '5px solid #ffffff55', padding: 10 }}>
          <div style={{ height: '100%', width: `${pct}%`, borderRadius: 16, background: barColor, boxShadow: `0 0 40px ${barColor}` }} />
          <div style={{ position: 'absolute', right: -26, top: 32, width: 16, height: 36, borderRadius: 6, background: '#ffffff55' }} />
        </div>
        <div style={{ textAlign: 'center', marginTop: 30, fontSize: 56, fontWeight: 900, color: C.red, opacity: low ? (Math.floor(f / 8) % 2 ? 1 : 0.35) : 0 }}>
          <AlertTriangle size={56} strokeWidth={3} style={{ verticalAlign: '-8px', marginRight: 12 }} />
          {c.tokenLow}
        </div>
      </div>
      <div style={{ ...center, top: 1200, display: 'flex', flexDirection: 'column', gap: 18 }}>
        {c.dev3.map((line, i) => (
          <div key={i} style={{ fontSize: 44, fontWeight: 500, lineHeight: 1.4, ...useIn(165 + i * 14) }}>
            <Rich text={line} />
          </div>
        ))}
      </div>
    </Scene>
  )
}

// ------------------------------------------------------- 3. step 1 is done
export const StepOne: React.FC<{ c: Copy; dur: number }> = ({ c, dur }) => {
  const f = useCurrentFrame()
  const { fps } = useVideoConfig()
  const stamp = spring({ frame: f - 55, fps, config: { damping: 11, stiffness: 180 } })
  return (
    <Scene dur={dur}>
      <Background a="#12306b" b="#0b3d3a" />
      <Stars seed="one" n={80} />
      <Rail index={0} total={8} from={0} />
      <div style={{ ...center, left: 180, top: 360, fontSize: 50, fontWeight: 700, color: C.green, ...useIn(0) }}>{c.step1Kicker}</div>
      <div
        style={{
          position: 'absolute', left: 190, right: 90, top: 480, height: 600, borderRadius: 44, padding: 56,
          background: 'linear-gradient(160deg, #ffffff18, #ffffff08)', border: '2px solid #ffffff22', boxShadow: '0 40px 120px #0008',
          display: 'flex', flexDirection: 'column', alignItems: 'center', gap: 26, ...useIn(8, 80),
        }}
      >
        <div style={{ width: 170, height: 170, borderRadius: 44, background: 'linear-gradient(135deg, #2f7bff, #7b5cff)', display: 'grid', placeItems: 'center', boxShadow: '0 0 60px #2f7bff99' }}>
          <Dna size={110} color="#fff" strokeWidth={2.2} />
        </div>
        <div style={{ fontSize: 96, fontWeight: 900, letterSpacing: -1 }}>GenomeDock</div>
        <div style={{ fontSize: 44, color: C.soft }}>{c.step1Sub}</div>
        <div style={{ display: 'flex', gap: 16, flexWrap: 'wrap', justifyContent: 'center', marginTop: 10 }}>
          {c.step1Chips.map((x, i) => (
            <span key={i} style={{ opacity: interpolate(f, [30 + i * 6, 40 + i * 6], [0, 1], clamp) }}>
              <Chip color={C.cyan}>{x}</Chip>
            </span>
          ))}
        </div>
      </div>
      <div
        style={{
          position: 'absolute', right: 70, top: 440, padding: '14px 34px', borderRadius: 18, border: `7px solid ${C.green}`,
          color: C.green, fontSize: 64, fontWeight: 900, display: 'flex', alignItems: 'center', gap: 12,
          transform: `rotate(-12deg) scale(${interpolate(stamp, [0, 1], [2.6, 1])})`, opacity: interpolate(f, [55, 60], [0, 1], clamp),
          background: '#04060ecc', boxShadow: `0 0 40px ${C.green}66`,
        }}
      >
        <Check size={64} strokeWidth={4} /> {c.done}
      </div>
    </Scene>
  )
}

// ------------------------------------------------ progress rail on the left
const RAIL_TOP = 360
const RAIL_H = 1100
export const Rail: React.FC<{ index: number; total: number; from: number }> = ({ index, total, from }) => {
  const f = useCurrentFrame()
  const p = interpolate(f, [0, 24], [from, index], { ...clamp, easing: Easing.out(Easing.cubic) })
  const step = RAIL_H / (total - 1)
  return (
    <div style={{ position: 'absolute', left: 70, top: RAIL_TOP, width: 40, height: RAIL_H }}>
      <div style={{ position: 'absolute', left: 18, top: 0, width: 4, height: RAIL_H, background: '#ffffff22', borderRadius: 4 }} />
      <div
        style={{
          position: 'absolute', left: 18, top: 0, width: 4, height: p * step, borderRadius: 4,
          background: `linear-gradient(${C.green}, ${C.cyan}, ${C.violet}, ${C.pink}, ${C.gold})`, boxShadow: `0 0 16px ${C.cyan}`,
        }}
      />
      {Array.from({ length: total }, (_, i) => {
        const on = i <= p + 0.01
        const cur = Math.abs(i - index) < 0.01
        return (
          <div
            key={i}
            style={{
              position: 'absolute', left: cur ? 2 : 8, top: i * step - (cur ? 18 : 12), width: cur ? 36 : 24, height: cur ? 36 : 24, borderRadius: 40,
              background: on ? (i === 0 ? C.green : C.cyan) : '#1a2236', border: `3px solid ${on ? '#fff' : '#ffffff33'}`,
              boxShadow: cur ? `0 0 30px ${C.cyan}` : undefined,
            }}
          />
        )
      })}
    </div>
  )
}

// ------------------------------------------------------ 4. one roadmap stage
const STAGE_ICONS = [ScanFace, HeartPulse, Droplet, Heart, PersonStanding, InfinityIcon, Rocket]
const STAGE_BG: [string, string][] = [
  ['#123a7a', '#0b3550'],
  ['#2d1f78', '#0f3a5c'],
  ['#5a1030', '#2a1450'],
  ['#5a1846', '#1d2a66'],
  ['#4b1d7a', '#6a1e4a'],
  ['#2a2a70', '#5a3a10'],
  ['#1a1040', '#051a3a'],
]
const STATUS_COLOR = { next: C.cyan, plan: C.violet, dream: '#d69cff' }

export const StageScene: React.FC<{ c: Copy; i: number; dur: number }> = ({ c, i, dur }) => {
  const f = useCurrentFrame()
  const { fps } = useVideoConfig()
  const s = c.stages[i]
  const Icon = STAGE_ICONS[i]
  const col = STATUS_COLOR[s.status]
  const pop = spring({ frame: f - 4, fps, config: { damping: 12, stiffness: 140 } })
  const rocket = i === 6
  const lift = rocket ? interpolate(f, [55, dur], [0, -620], { ...clamp, easing: Easing.in(Easing.cubic) }) : 0
  const n = String(i + 2).padStart(2, '0')
  const longTitle = s.t.length > 16
  return (
    <Scene dur={dur} fadeIn={8} fadeOut={8}>
      <Background a={STAGE_BG[i][0]} b={STAGE_BG[i][1]} />
      <Stars seed={`st${i}`} n={rocket ? 160 : 100} speed={rocket ? interpolate(f, [55, dur], [0, 26], clamp) : 0} />
      <Rail index={i + 1} total={8} from={i} />
      <div
        style={{
          position: 'absolute', left: 180, right: 60, top: 250, textAlign: 'center', fontSize: 250, fontWeight: 900, lineHeight: 1,
          color: 'transparent', WebkitTextStroke: `3px ${col}55`, opacity: interpolate(f, [0, 14], [0, 1], clamp),
          transform: `translateY(${interpolate(f, [0, dur], [20, -30])}px)`,
        }}
      >
        {n}
      </div>
      <div
        style={{
          position: 'absolute', left: 180 + (780 - 320) / 2, top: 540, width: 320, height: 320, borderRadius: 400,
          display: 'grid', placeItems: 'center', background: `radial-gradient(circle, ${col}33, transparent 70%)`,
          border: `4px ${s.status === 'dream' ? 'dashed' : 'solid'} ${col}`, boxShadow: `0 0 80px ${col}66, inset 0 0 60px ${col}33`,
          transform: `scale(${pop}) translateY(${lift}px) rotate(${s.status === 'dream' ? f * 0.3 : 0}deg)`,
        }}
      >
        <div style={{ transform: `rotate(${s.status === 'dream' ? -f * 0.3 : 0}deg)`, display: 'grid', placeItems: 'center' }}>
          <Icon size={170} color="#fff" strokeWidth={1.6} style={{ filter: `drop-shadow(0 0 20px ${col})` }} />
          {rocket && f > 55 && (
            <div
              style={{
                position: 'absolute', top: 250, width: 70, height: interpolate(f, [55, dur], [0, 520], clamp), borderRadius: 40,
                background: `linear-gradient(${C.gold}, ${C.pink}88, transparent)`, filter: 'blur(6px)',
              }}
            />
          )}
        </div>
      </div>
      <div style={{ position: 'absolute', left: 180, right: 60, top: 920, display: 'flex', flexDirection: 'column', alignItems: 'center', gap: 26 }}>
        <div style={useIn(10)}>
          <Chip color={col}>
            <Sparkles size={30} /> {c.status[s.status]}
          </Chip>
        </div>
        <div style={{ fontSize: longTitle ? 80 : 96, fontWeight: 900, textAlign: 'center', lineHeight: 1.15, ...useIn(16, 50) }}>{s.t}</div>
        <div style={{ display: 'flex', flexDirection: 'column', gap: 10, alignItems: 'center', marginTop: 10 }}>
          {s.d.map((line, k) => (
            <div key={k} style={{ fontSize: 46, fontWeight: 500, color: '#dfe7f7', textAlign: 'center', lineHeight: 1.35, ...useIn(30 + k * 12) }}>
              <Rich text={line} />
            </div>
          ))}
        </div>
      </div>
    </Scene>
  )
}

// ------------------------------------------------------------ 5. the ask
export const Ask: React.FC<{ c: Copy; dur: number }> = ({ c, dur }) => {
  const f = useCurrentFrame()
  const { fps } = useVideoConfig()
  const slamAt = 62
  const slam = spring({ frame: f - slamAt, fps, config: { damping: 9, stiffness: 160 } })
  const shake = interpolate(f, [slamAt + 4, slamAt + 22], [1, 0], clamp) * Math.sin(f * 2.3) * 16
  const flash = interpolate(f, [slamAt + 2, slamAt + 5, slamAt + 14], [0, 0.3, 0], clamp)
  const busX = interpolate(f, [20, dur], [-320, 1200])
  return (
    <Scene dur={dur}>
      <Background a="#5a3a08" b="#2b1e6b" />
      <Stars seed="ask" n={90} />
      <div style={{ ...center, top: 380, fontSize: 60, fontWeight: 700, color: C.soft, ...useIn(0) }}>{c.ask1}</div>
      <div style={{ ...center, top: 520, fontSize: 84, fontWeight: 900, ...useIn(28) }}>{c.ask2}</div>
      <div style={{ ...center, top: 640, transform: `translateX(${shake}px)` }}>
        <span
          style={{
            display: 'inline-block', fontSize: 400, fontWeight: 900, lineHeight: 1, letterSpacing: -10,
            background: 'linear-gradient(180deg, #fff6c4, #ffd166 55%, #ff9f43)', WebkitBackgroundClip: 'text', color: 'transparent',
            filter: 'drop-shadow(0 20px 60px rgba(255,190,70,.55))',
            transform: `scale(${interpolate(slam, [0, 1], [3.2, 1])})`, opacity: interpolate(f, [slamAt, slamAt + 4], [0, 1], clamp),
          }}
        >
          {c.amount}
        </span>
      </div>
      {/* sparks */}
      {Array.from({ length: 26 }, (_, k) => {
        const a = (k / 26) * Math.PI * 2
        const t = interpolate(f, [slamAt + 3, slamAt + 40], [0, 1], clamp)
        const r = 120 + t * 520
        return (
          <div
            key={k}
            style={{
              position: 'absolute', left: 540 + Math.cos(a) * r - 7, top: 840 + Math.sin(a) * r * 0.8 - 7, width: 14, height: 14, borderRadius: 14,
              background: k % 2 ? C.gold : '#fff', opacity: (1 - t) * (f > slamAt + 3 ? 1 : 0), boxShadow: `0 0 18px ${C.gold}`,
            }}
          />
        )
      })}
      <div style={{ ...center, top: 1080, fontSize: 72, fontWeight: 900, ...useIn(slamAt + 20) }}>{c.ask3}</div>
      <div style={{ position: 'absolute', left: 0, right: 0, top: 1400, height: 6, background: 'repeating-linear-gradient(90deg, #ffffff44 0 60px, transparent 60px 110px)' }} />
      <div style={{ position: 'absolute', top: 1220, left: busX }}>
        <Bus size={190} color={C.gold} strokeWidth={1.8} style={{ filter: `drop-shadow(0 0 24px ${C.gold})` }} />
      </div>
      <AbsoluteFill style={{ background: '#fff', opacity: flash }} />
    </Scene>
  )
}

// --------------------------------------------------------------- 6. end card
export const End: React.FC<{ c: Copy; dur: number; qr: boolean }> = ({ c, dur, qr }) => {
  const f = useCurrentFrame()
  const pulse = 1 + 0.04 * Math.sin(f / 6)
  return (
    <Scene dur={dur} fadeOut={20}>
      <Background a="#3b1a6b" b="#0b3a5a" />
      <Stars seed="end" n={110} />
      <Helix rungs={30} gap={66} radius={120} speed={0.04} style={{ top: -40, left: 820, opacity: 0.25, transform: 'rotate(8deg)' }} />
      {c.end1.map((line, i) => (
        <div key={i} style={{ ...center, top: 200 + i * 118, fontSize: i === 0 ? 104 : 64, fontWeight: 900, lineHeight: 1.2, ...useIn(i * 12) }}>
          <Rich text={line} />
        </div>
      ))}
      {qr ? (
        <>
          <div style={{ position: 'absolute', left: 90, right: 90, top: 520, display: 'flex', justifyContent: 'center', gap: 50, ...useIn(24, 60) }}>
            {[
              ['alipay.png', c.alipay, '#1677ff'],
              ['wechat.png', c.wechat, '#07c160'],
            ].map(([file, label, color]) => (
              <div
                key={file}
                style={{
                  width: 400, borderRadius: 36, background: '#fff', padding: 26, display: 'flex', flexDirection: 'column', alignItems: 'center', gap: 16,
                  boxShadow: `0 0 0 6px ${color}, 0 20px 80px ${color}88`, transform: `scale(${pulse})`,
                }}
              >
                <Img src={staticFile(file)} style={{ width: 348, height: 348, objectFit: 'contain' }} />
                <div style={{ fontSize: 44, fontWeight: 900, color: '#17243a' }}>{label}</div>
              </div>
            ))}
          </div>
          <div style={{ ...center, top: 1040, fontSize: 38, color: C.soft, ...useIn(40) }}>{c.endOr}</div>
        </>
      ) : (
        <SidebarMock c={c} />
      )}
      <div style={{ position: 'absolute', left: 90, right: 90, top: 1130, display: 'flex', flexDirection: 'column', gap: 22, alignItems: 'center' }}>
        {c.perks.map((p, i) => (
          <div key={i} style={{ ...useIn(50 + i * 12), display: 'flex', alignItems: 'center', gap: 16, fontSize: 46, fontWeight: 700 }}>
            {i === 0 ? <Gift size={48} color={C.gold} /> : <Check size={48} color={C.green} strokeWidth={3} />} {p}
          </div>
        ))}
        <div style={{ ...useIn(80), fontSize: 36, color: C.cyan, marginTop: 10, letterSpacing: 1 }}>{REPO}</div>
      </div>
      <div style={{ ...center, top: 1440, fontSize: 26, lineHeight: 1.5, color: '#8fa0bf', ...useIn(90) }}>{c.disclaimer}</div>
    </Scene>
  )
}

/** Where to find the sponsor button in the app (used when no QR codes are bundled). */
const SidebarMock: React.FC<{ c: Copy }> = ({ c }) => {
  const f = useCurrentFrame()
  const glow = 0.5 + 0.5 * Math.sin(f / 7)
  const pointer = interpolate(f, [40, 70], [120, 0], { ...clamp, easing: Easing.out(Easing.cubic) })
  return (
    <div style={{ position: 'absolute', left: 170, right: 170, top: 500, ...useIn(20, 60) }}>
      <div style={{ borderRadius: 34, background: '#141d2c', border: '2px solid #243049', padding: '30px 28px', boxShadow: '0 30px 100px #000a' }}>
        <div style={{ display: 'flex', alignItems: 'center', gap: 18, marginBottom: 20 }}>
          <div style={{ width: 70, height: 70, borderRadius: 18, background: 'linear-gradient(135deg, #2f7bff, #7b5cff)', display: 'grid', placeItems: 'center' }}>
            <Dna size={44} color="#fff" />
          </div>
          <span style={{ fontSize: 44, fontWeight: 900, color: '#9cc0ff' }}>GenomeDock</span>
        </div>
        {c.navItems.map((n) => (
          <div key={n} style={{ fontSize: 34, color: '#9eabc0', padding: '10px 16px' }}>{n}</div>
        ))}
        <div
          style={{
            marginTop: 10, display: 'flex', alignItems: 'center', gap: 16, padding: '16px 20px', borderRadius: 18, fontSize: 38, fontWeight: 800, color: '#ff6fae',
            background: 'linear-gradient(90deg, rgba(255,111,174,.2), rgba(155,123,255,.2))', border: `3px solid rgba(255,111,174,${0.4 + glow * 0.6})`,
            boxShadow: `0 0 ${20 + glow * 40}px rgba(255,111,174,.5)`,
          }}
        >
          <Heart size={40} fill="#ff6fae" /> {c.sponsorNav}
          <span style={{ marginLeft: 'auto', fontSize: 30, color: '#b8791a', background: 'rgba(255,209,102,.3)', borderRadius: 99, padding: '2px 14px' }}>{c.amount}</span>
        </div>
      </div>
      <div style={{ position: 'absolute', right: -60 - pointer, bottom: -40 }}>
        <MousePointerClick size={110} color="#fff" strokeWidth={1.8} style={{ filter: 'drop-shadow(0 0 20px #ff6fae)' }} />
      </div>
    </div>
  )
}
