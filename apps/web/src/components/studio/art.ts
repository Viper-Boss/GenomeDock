// SPDX-License-Identifier: AGPL-3.0-only
// One centered coordinate system for previews and prints. No canvas allocation,
// pixel reads, external assets, system clock or implicit source of randomness.
export type ArtTheme = 'helix' | 'galaxy' | 'ring' | 'minimal' | 'family' | 'stars'
export type ArtOptions = {
  theme: ArtTheme
  seed: number
  palette: 'aurora' | 'sunset' | 'jade' | 'ice'
  density: number
  members: number
}
const schemes = {
  aurora: ['#39E7FF', '#B77AFF', '#306DFA', '#030723', '#FF97D7'],
  sunset: ['#FFB465', '#FF508E', '#DD433B', '#19071D', '#FFE6A9'],
  jade: ['#3FF3BC', '#C8F06B', '#019B9E', '#02191E', '#FFEA90'],
  ice: ['#C3F7FF', '#688FFF', '#2364E5', '#010F29', '#C0CBFF'],
}
const tau = Math.PI * 2
const { sin, cos, abs, pow } = Math
const white = '#FFFFFF'
const clamp = (x: number, min: number, max: number) =>
  Number.isFinite(x) ? Math.min(max, Math.max(min, x)) : min

function stream(seed: number) {
  let s = seed | 0
  return () => {
    s = (s + 0x6d2b79f5) | 0
    let t = Math.imul(s ^ (s >>> 15), 1 | s)
    t ^= t + Math.imul(t ^ (t >>> 7), 61 | t)
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296
  }
}
type Paint = string | CanvasGradient
export function drawArt(
  ctx: CanvasRenderingContext2D,
  width: number,
  height: number,
  opts: ArtOptions,
  phase = 0,
): void {
  if (![width, height].every((v) => Number.isFinite(v) && v > 0)) return
  const scale = Math.min(width, height) / 1000
  const w = width / scale,
    h = height / scale
  const span = Math.max(w, h)
  const density = clamp(opts.density, 0.5, 1.5)
  const time = tau * (Number.isFinite(phase) ? phase - Math.floor(phase) : 0)
  const [a, b, blue, night, gold] = schemes[opts.palette] ?? schemes.aurora
  const palette = [a, b, blue, gold]
  const random = stream(opts.seed)
  const offset = random() * tau
  const drift = sin(time + offset)
  const count = (n: number) => Math.round(density * n)
  const alpha = (value: number) => (ctx.globalAlpha = clamp(value, 0, 1))
  function dot(x: number, y: number, r: number, color: Paint, opacity = 1) {
    alpha(opacity)
    ctx.fillStyle = color
    ctx.beginPath()
    ctx.arc(x, y, r, 0, tau)
    ctx.fill()
  }
  function stroke(color: Paint, size: number, opacity: number) {
    ctx.strokeStyle = color
    alpha(opacity)
    ctx.lineWidth = size
    ctx.stroke()
  }
  function line(x: number, y: number, u: number, v: number, color: Paint, size: number, opacity: number) {
    ctx.beginPath()
    ctx.moveTo(x, y)
    ctx.lineTo(u, v)
    stroke(color, size, opacity)
  }
  function fade(x: number, y: number, u: number, v: number, colors: string[]) {
    const g = ctx.createLinearGradient(x, y, u, v)
    colors.forEach((c, i) => g.addColorStop(i / (colors.length - 1), c))
    return g
  }
  function glow(x: number, y: number, r: number, color: string, opacity: number, squash = 1) {
    if (squash !== 1) {
      ctx.save()
      ctx.translate(x, y)
      ctx.scale(1, squash)
      x = y = 0
    }
    const g = ctx.createRadialGradient(x, y, 0, x, y, r)
    g.addColorStop(0, color)
    g.addColorStop(0.22, color + '94')
    g.addColorStop(0.54, color + '32')
    g.addColorStop(1, color + '00')
    alpha(opacity)
    ctx.fillStyle = g
    ctx.fillRect(x - r, y - r, r * 2, r * 2)
    if (squash !== 1) ctx.restore()
  }
  function flare(x: number, y: number, size: number, color: string, opacity = 1) {
    glow(x, y, size * 7, color, 0.72 * opacity)
    glow(x, y, size * 13, color, 0.45 * opacity, 0.043)
    glow(x, y, size * 2.4, white, 0.86 * opacity)
    for (let i = 0; i < 2; i++) {
      const dx = i ? size * 5 : 0,
        dy = i ? 0 : size * 3
      line(
        x - dx,
        y - dy,
        x + dx,
        y + dy,
        fade(x - dx, y - dy, x + dx, y + dy, [color + '00', white, color + '00']),
        1.7,
        opacity,
      )
    }
    dot(x, y, size * 0.45, white, opacity)
  }
  function starscape() {
    // Independent stream keeps foreground landmarks fixed at any dust density.
    const rnd = stream(opts.seed ^ 874598)
    for (let i = 0; i < count(Math.min(3300, span * 1.2)); i++) {
      const x = (rnd() - 0.5) * w,
        y = (rnd() - 0.5) * h
      const z = pow(rnd(), 5),
        col = [white, white, a, b, gold][i % 5]
      const power = 0.43 + 0.38 * sin(i * 8 + time)
      if (i % 97 === 0) flare(x, y, 1.7 + z * 4, col, power)
      else if (i % 24 === 0) glow(x, y, 4 + z * 32, col, 0.18 + power * 0.31)
      dot(x, y, 0.46 + 1.45 * z, col, 0.09 + power * 0.58)
    }
  }
  // A sampled curve, in model rather than device units.
  function trace(steps: number, point: (u: number) => number[]) {
    ctx.beginPath()
    for (let i = 0; i <= steps; i++) {
      const [x, y] = point(i / steps)
      if (i === 0) ctx.moveTo(x, y)
      else ctx.lineTo(x, y)
    }
  }
  function setAxis() {
    const angle = (0.786 * 1000) / span
    ctx.rotate(w >= h ? -angle : -Math.PI / 2 + angle)
  }
  function helix() {
    setAxis()
    const light = stream(opts.seed ^ 483959)
    const cycles = (x: number) => (x * tau) / (970 + 70 * sin(offset)) + 0.32 * sin(x * 0.004 + offset) + time
    const spine = (x: number) => 75 * sin(x * 0.0033 + offset + 0.24 * drift)
    const widthAt = (x: number) => 236 + 34 * cos(x * 0.003 + 0.8 * offset)
    const length = span * 0.78
    // Deep gas and filaments stream past the tilted molecule.
    for (let i = 0; i < 83; i++) {
      const x = (light() - 0.5) * span * 1.5,
        y = spine(x) + (light() - 0.5) * 540
      glow(
        x,
        y,
        90 + light() * 300,
        i % 3 === 0 ? blue : y > 0 ? b : a,
        0.035 + light() * 0.085,
        0.32 + light() * 0.6,
      )
    }
    for (let i = 0; i < 45; i++) {
      const d = light() - 0.5,
        f = light() * 4
      trace(70, (u) => {
        const x = (u - 0.5) * span * 1.7
        return [x, d * 470 + 105 * sin(x * 0.003 + f * 0.28 + drift * 0.23) + 115 * cos(x * 0.004 + f)]
      })
      stroke(i % 2 ? a : b, 0.7 + light() * 2, 0.025 + light() * 0.095)
    }
    // Crossing points sit roughly one radius behind/ahead of the image plane.
    function point(x: number, side: number, shift = 0, dist = 0) {
      const theta = cycles(x),
        z = side * sin(theta),
        proj = 1 + 0.17 * z
      return [x + z * 41 + shift, spine(x) + side * widthAt(x) * cos(theta) * proj + dist, z]
    }
    const crossings: number[] = [-length]
    for (let x = -length; x < length; x += 6) {
      if (sin(cycles(x)) * sin(cycles(x + 6)) < 0) {
        let l = x,
          r = x + 6
        for (let i = 0; i < 8; i++) {
          const mid = (l + r) * 0.5
          if (sin(cycles(mid)) * sin(cycles(l)) > 0) l = mid
          else r = mid
        }
        if (l < length) crossings.push(l)
      }
    }
    crossings.push(length)
    function rail(side: number, near: boolean) {
      const col = side > 0 ? a : b,
        secondary = side > 0 ? blue : gold
      for (let j = 1; j < crossings.length; j++) {
        const x0 = crossings[j - 1],
          x1 = crossings[j]
        if (sin(cycles((x0 + x1) * 0.5)) * side > 0 !== near) continue
        const steps = Math.max(4, Math.ceil((x1 - x0) / 10))
        const along = (u: number) => x0 + u * (x1 - x0)
        const strand = fade(x0, 0, x1, 0, [col, near ? white : secondary, col])
        trace(steps, (u) => point(along(u), side))
        stroke(col, 87, near ? 0.033 : 0.019)
        stroke(col, 47, near ? 0.072 : 0.034)
        stroke(col, 22, near ? 0.13 : 0.06)
        stroke(strand, 4.6, near ? 0.64 : 0.24)
        for (let k = -6; k <= 6; k++) {
          trace(steps, (u) => {
            const x = along(u),
              p = 0.022 * x + k * 0.28 + time
            return point(x, side, 7 * sin(p) + k * 1.75, 13 * cos(0.013 * x + k * 0.16 + time) + k * 3.2)
          })
          stroke(k % 3 === 0 ? secondary : col, k % 2 === 0 ? 1.45 : 0.88, near ? 0.42 : 0.16)
        }
      }
    }
    function beads(side: number, near: boolean) {
      const rnd = stream(opts.seed ^ (side === 1 ? 48905 : 409179))
      const col = side === 1 ? a : b
      for (let i = 0; i < count(Math.min(span * 1.8, 5400)); i++) {
        const x = (rnd() - 0.5) * 2 * length,
          angle = rnd() * tau
        const r = pow(rnd(), 2) * 35 + (i % 7 === 1 ? pow(rnd(), 2) * 105 : 0)
        const [u, v, z] = point(x, side, r * cos(angle), r * sin(angle))
        const size = 0.68 + pow(rnd(), 5) * 3.6,
          strength = 0.19 + rnd() * 0.62
        if (z > 0 !== near) continue
        if (i % 57 === 0) glow(u, v, 25 + 20 * (1 + z), col, 0.22 * (1 + z))
        dot(u, v, size * (0.91 + 0.4 * z), i % 5 ? col : white, strength * (0.78 + 0.5 * z))
      }
    }
    for (const near of [false, true]) {
      if (near) {
        // Split bonds with pale connection points rather than flat ladder bars.
        const spacing = 30
        for (let i = -Math.floor(length / spacing); i <= length / spacing; i++) {
          const x = i * spacing
          const [u, v, z] = point(x, 1),
            [s, t] = point(x, -1)
          const bend = (i % 3 === 0 ? 0.49 : 0.57) + 0.06 * sin(i)
          const strength = 1 - 0.68 * abs(z)
          line(u, v, s, t, fade(u, v, s, t, [a, blue, b]), 9, strength * 0.15)
          for (const k of [0, 1]) {
            const end = k ? bend + 0.013 : bend - 0.013
            const col = k ? b : a
            line(k ? s : u, k ? t : v, u + (s - u) * end, v + (t - v) * end, col, 3.1, strength * 0.8)
            dot(u + (s - u) * end, v + (t - v) * end, 3.5, col, strength)
          }
          for (let k = 1; k < 10; k++) {
            const p = k / 10
            dot(u + (s - u) * p, v + (t - v) * p, 1.4 + (k % 3) * 0.65, white, 0.48 * strength)
          }
        }
      }
      for (const side of [1, -1]) {
        rail(side, near)
        beads(side, near)
        const col = side > 0 ? a : b
        for (let i = -Math.floor(length / 30); i <= length / 30; i++) {
          const [x, y, z] = point(i * 30, side)
          if (z > 0 !== near) continue
          const r = 7.1 + 3.8 * z + 1.45 * cos(i * 1.7)
          glow(x, y, r * 4, col, 0.42)
          dot(x, y, r, col, 0.56 + z * 0.22)
          dot(x - r * 0.2, y - r * 0.22, r * 0.62, white, 0.64 + 0.26 * z)
          if ((i + side) % 9 === 0) flare(x, y, 8 + z * 4, col, 0.9 + 0.15 * z)
        }
      }
    }
  }
  function galaxy() {
    const rnd = stream(opts.seed ^ 89459)
    // Tilt the disc toward the viewer and align its major axis to the long edge.
    ctx.rotate(w >= h ? -0.28 : -Math.PI / 2 + 0.28)
    const major = Math.min(1.88, span / 1080)
    const tilt = 0.76
    function disc(r: number, angle: number) {
      return [r * cos(angle) * major, r * sin(angle) * tilt]
    }
    const turn = time + offset
    for (let i = 0; i < 8; i++) {
      glow(0, 0, 680 - i * 60, i % 2 ? a : b, 0.085, 0.47)
    }
    for (let arm = 0; arm < 4; arm++) {
      const angle = turn + (arm * tau) / 4
      const col = arm % 2 ? b : a
      for (let j = 0; j < 11; j++) {
        trace(96, (u) => disc(30 + u * 670, angle + Math.log(0.09 + u) * 1.85 + j * 0.015))
        stroke(j % 4 ? col : white, j === 4 ? 40 : 1.2, j === 4 ? 0.025 : 0.1)
      }
      for (let i = 0; i < count(2100); i++) {
        const u = rnd()
        const angleAt = angle + Math.log(0.09 + u) * 1.85
        const [x, y] = disc(30 + u * 670, angleAt + (rnd() + rnd() + rnd() - 1.5) * 0.41)
        const j = i % 11 ? col : gold
        const alpha = (1 - u * 0.82) * (0.22 + 0.75 * rnd())
        if (i % 19 === 0) glow(x, y, 27 + rnd() * 75, j, alpha * 0.31, 0.72)
        dot(x, y + (rnd() - 0.5) * 20, 0.6 + pow(rnd(), 4) * 3, j, alpha)
      }
    }
    for (let k = 0; k < 4; k++) {
      const r = 150 + k * 115
      trace(160, (u) => disc(r, tau * u))
      stroke(white, 0.9, 0.27)
    }
    glow(0, 0, 215, gold, 0.84, 0.74)
    glow(0, 0, 72, white, 0.95)
    flare(0, 0, 21, white)
    // Twenty-two decorative icons on separate orbits. No chromosome measurements.
    for (let i = 0; i < 22; i++) {
      const orbit = i < 8 ? 1 : 3
      const angle = tau * (i < 8 ? i / 8 : (i - 8) / 14) + turn
      const [x, y] = disc(150 + orbit * 115, angle)
      const r = (14 + random() * 11) * (1 + sin(angle) * 0.21)
      const col = palette[i % 4]
      ctx.save()
      ctx.translate(x, y)
      ctx.rotate(sin(i) * 0.72 + 0.16 * drift)
      ctx.globalCompositeOperation = 'source-over'
      glow(0, 0, r * 3.4, night, 0.85)
      ctx.globalCompositeOperation = 'lighter'
      glow(0, 0, r * 2.7, col, 0.26)
      for (const sign of [1, -1]) {
        trace(16, (u) => [sign * (0.54 * r * abs(2 * u - 0.87) + 1), r * (2 * u - 1)])
        stroke(col, r * 0.52, 0.83)
        stroke(white, r * 0.17, 0.79)
      }
      ctx.restore()
    }
  }
  function ring() {
    const rad = 352
    const rotation = time + offset
    const outer = Math.hypot(w, h) * 0.53
    for (let r = 486; r < outer; r += 76) {
      ctx.beginPath()
      ctx.arc(0, 0, r, 0, tau)
      stroke(r % 3 ? a : b, 0.84, 0.2)
      const angle = r * 0.33 + rotation
      flare(r * cos(angle), r * sin(angle), 4.2, white, 0.8)
    }
    const n = 22
    const step = tau / n
    // Chord diagram woven from translucent bundles.
    for (let group = 0; group < n; group++) {
      const i = group * step + rotation
      const j = (group * 7 + 3) * step + rotation
      const col = group % 2 ? a : b
      const grad = fade(rad * cos(i), rad * sin(i), rad * cos(j), rad * sin(j), [
        col,
        blue,
        group % 3 ? b : a,
      ])
      for (let k = 0; k < 16; k++) {
        const t = i + (k - 7.5) * 0.014,
          u = j + (7.5 - k) * 0.014
        ctx.beginPath()
        ctx.moveTo(rad * cos(t), rad * sin(t))
        ctx.bezierCurveTo(90 * cos(t), 90 * sin(t), 132 * cos(u), 132 * sin(u), rad * cos(u), rad * sin(u))
        stroke(grad, k % 4 === 0 ? 2 : 0.95, 0.3 + 0.13 * sin(k + time))
      }
      const start = i - 0.124,
        end = i + 0.124
      ctx.beginPath()
      ctx.arc(0, 0, rad + 14, start, end)
      stroke(col, 19, 0.69)
      stroke(white, 2.1, 0.74)
      for (let k = -9; k <= 9; k++) {
        const t = i + k * 0.013
        const r = 387 + random() * 42 + 12 * sin(t * 5)
        line(384 * cos(t), 384 * sin(t), r * cos(t), r * sin(t), k === 0 ? white : col, k % 3 ? 1.3 : 3, 0.77)
        if (k % 4 === 0) dot(r * cos(t), r * sin(t), 2.4, white, 0.83)
      }
      if (group % 3 === 0) flare(rad * cos(i), rad * sin(i), 7, col, 0.88)
    }
    const rnd = stream(opts.seed ^ 4983)
    for (let i = 0; i < count(1050); i++) {
      const t = rnd() * tau + rotation
      const r = 270 + rnd() * 65
      dot(cos(t) * r, sin(t) * r, 0.8 + rnd() * 1.7, i % 2 ? a : b, 0.3 + rnd() * 0.62)
    }
    ctx.beginPath()
    ctx.arc(0, 0, 465, 0, tau)
    stroke(a, 1, 0.53)
    stroke(a, 38, 0.037)
    glow(0, 0, 160, b, 0.22)
  }
  function minimal() {
    // Uncoated-paper ground with a cut-out two-colour print.
    ctx.globalCompositeOperation = 'source-over'
    alpha(1)
    ctx.fillStyle = fade(-w / 2, -h / 2, w / 2, h / 2, ['#FFFDF3', '#F0EDE4', '#E3DFD6'])
    ctx.fillRect(-w / 2, -h / 2, w, h)
    const sun = fade(-280, -310, 212, 342, [a, b])
    dot(0, 0, 374, sun, 0.92)
    ctx.beginPath()
    ctx.arc(0, 0, 403, 0, tau)
    stroke(night, 1.5, 0.5)
    const rnd = stream(opts.seed ^ 247)
    for (let i = 0; i < count(2900); i++) {
      dot((rnd() - 0.5) * w, (rnd() - 0.5) * h, 0.38 + rnd() * 1.2, night, 0.18 * rnd())
    }
    ctx.rotate(w >= h ? -0.22 : -Math.PI / 2 + 0.22)
    const len = span * 0.57
    const n = count(91)
    for (let i = 0; i <= n; i++) {
      const t = i / n,
        x = (t - 0.5) * len * 1.8,
        theta = t * tau * 1.56 + time + offset
      const amp = 218 * sin(t * Math.PI) ** 0.6
      const y = amp * cos(theta),
        dx = sin(theta) * 25
      const ink = i % 7 === 0 ? white : night
      line(x - dx, -y, x + dx, y, ink, 1.5, 0.63)
      for (const sign of [-1, 1]) {
        const r = 3.4 + (1 + sign * sin(theta)) * 5.3
        dot(x + dx * sign, y * sign, r, sign === 1 ? night : white)
        if (i % 12 === 0) dot(x + dx * sign, y * sign, r * 0.55, blue)
      }
    }
  }
  function family() {
    setAxis()
    const members = Math.round(clamp(opts.members, 2, 6))
    const len = span * 1.85
    const colors = [a, b, gold, blue, white, a]
    for (let i = 0; i < members; i++) {
      const phaseOfBand = offset + (tau * i) / members
      const col = colors[i]
      const next = colors[(i + 1) % members]
      function ribbon(u: number, edge: number) {
        const x = len * (u - 0.5)
        const s = x * 0.0046 + phaseOfBand + time
        const r = 152 - 87 * cos(x * 0.004) + 68 * cos(x * 0.007 + drift)
        const twist = sin(1.4 * phaseOfBand + x * 0.005 + time)
        return [x, 77 * sin(x * 0.005 + offset) + r * sin(s) + edge * (8 + 48 * twist)]
      }
      const ink = fade(-len / 2, 0, len / 2, 0, [next, col, col, next])
      trace(155, (u) => ribbon(u, 0))
      stroke(col, 180, 0.019)
      stroke(col, 94, 0.046)
      stroke(col, 25, 0.075)
      for (let j = 0; j <= 28; j++) {
        trace(130, (u) => ribbon(u, j / 14 - 1))
        stroke(j % 7 === 0 ? white : ink, j % 7 === 0 ? 0.9 : 2.45, j === 0 || j === 28 ? 0.63 : 0.18)
      }
      const rnd = stream(opts.seed ^ i ^ 2354)
      for (let j = 0; j < count(810); j++) {
        const [x, y] = ribbon(rnd(), (rnd() - 0.5) * 2.45)
        dot(x, y, 0.63 + rnd() * 1.17, j % 3 ? col : white, 0.71)
      }
      const t = 0.5 + ((i - (members - 1) / 2) * 0.35) / members + 0.055 * drift
      const [x, y] = ribbon(t, 0)
      glow(x, y, 119, col, 0.49)
      flare(x, y, 14, col)
      ctx.beginPath()
      ctx.arc(x, y, 19 + i * 2, 0, tau)
      stroke(white, 1.14, 0.78)
    }
  }
  function stars() {
    const rnd = stream(opts.seed ^ 3297)
    const length = span * 0.62
    setAxis()
    const shift = 96 * sin(time)
    for (let i = 0; i < 190; i++) {
      const x = (rnd() - 0.5) * span * 1.3
      const y = 74 * sin(x * 0.007 + offset) + (rnd() + rnd() - 1) * 420
      glow(x, y, 40 + 230 * rnd(), i % 2 ? blue : b, 0.035 + rnd() * 0.077, 0.84)
    }
    const n = count(260)
    const field = Array.from({ length: n }, () => [(rnd() - 0.5) * span * 1.48, (rnd() - 0.5) * 1090])
    for (let i = 0; i < n; i++) {
      const [x, y] = field[i]
      for (let j = i + 1; j < n; j++) {
        const [u, v] = field[j]
        const dist = (u - x) ** 2 + (v - y) ** 2
        if (dist < 12544) line(x, y, u, v, white, 0.95, 0.35 * (1 - dist / 12544))
      }
      dot(x, y, 0.68 + rnd() * 1.89, white, 0.54)
    }
    // Angular luminous constellation with a faint second strand.
    const step = 78
    let last: number[][] = []
    const nStars = Math.ceil(length / step)
    for (let i = -nStars; i <= nStars; i++) {
      const x = i * step + shift,
        angle = x * 0.0058 + offset + 0.25 * drift
      const amp = 235 + 40 * sin(offset + 0.004 * x)
      const row = []
      for (let side = 0; side <= 1; side++) {
        const sign = side === 0 ? 1 : -1
        const col = side === 0 ? a : gold
        const u = x + sign * 49 * sin(angle)
        const v = sign * amp * cos(angle)
        if (last.length) {
          const [lx, ly] = last[side]
          line(lx, ly, u, v, col, 13, 0.14)
          line(lx, ly, u, v, white, 2.5, 0.8)
        }
        row.push([u, v])
        flare(u, v, 6 + pow(random(), 2) * 16, col, 0.92)
      }
      const [[u, v], [s, t]] = row
      ctx.setLineDash([2, 10])
      line(u, v, s, t, white, 2.6, 0.64)
      ctx.setLineDash([])
      last = row
    }
  }
  ctx.save()
  try {
    ctx.setTransform(scale, 0, 0, scale, width / 2, height / 2)
    ctx.globalAlpha = 1
    ctx.globalCompositeOperation = 'source-over'
    ctx.lineCap = 'round'
    ctx.lineJoin = 'round'
    ctx.setLineDash([])
    ctx.shadowColor = 'transparent'
    ctx.filter = 'none'
    ctx.fillStyle = fade(-w / 2, -h / 2, w / 2, h / 2, [night, '#010412', night])
    ctx.fillRect(-w / 2, -h / 2, w, h)
    ctx.globalCompositeOperation = 'lighter'
    glow(-0.26 * w, -0.12 * h, span * 0.63, a, 0.14, 0.92)
    glow(0.22 * w, 0.12 * h, span * 0.7, b, 0.19, 0.94)
    if (opts.theme !== 'minimal') starscape()
    switch (opts.theme) {
      case 'galaxy':
        galaxy()
        break
      case 'ring':
        ring()
        break
      case 'minimal':
        minimal()
        break
      case 'family':
        family()
        break
      case 'stars':
        stars()
        break
      default:
        helix()
    }
    if (opts.theme === 'minimal') return
    ctx.setTransform(scale, 0, 0, scale, width / 2, height / 2)
    ctx.globalCompositeOperation = 'source-over'
    const shade = ctx.createRadialGradient(0, 0, 280, 0, 0, Math.hypot(w, h) / 2)
    shade.addColorStop(0, '#00000C00')
    shade.addColorStop(0.65, '#00000C12')
    shade.addColorStop(1, '#00000C98')
    ctx.fillStyle = shade
    alpha(1)
    ctx.fillRect(-w / 2, -h / 2, w, h)
  } finally {
    ctx.restore()
  }
}
