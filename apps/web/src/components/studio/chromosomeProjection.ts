// SPDX-License-Identifier: AGPL-3.0-only
// Local orthogonal plate of miniature perspective views. Each pair turns about
// its centre, keeping its label in a stable, separate picking area.
export interface SceneItem {
  id: string
  label: string
  length: number
  value: number | null
  marks: { position: number; favorite: boolean }[]
}
export type SceneMode = 'structure' | 'coverage' | 'density'
export interface Camera {
  yaw: number
  pitch: number
  scale: number
}
export const home = (): Camera => ({ yaw: 0, pitch: 0, scale: 1 })
export const clamp = (n: number, a: number, b: number) =>
  Number.isFinite(n) ? Math.max(a, Math.min(n, b)) : a
const { sin, cos, round, min, max } = Math
const fmt = (n: number) => round(n * 100) / 100
const heat = ['#2dd4bf', '#538aff', '#b47aff', '#ffa45e']
const spectral = ['#39e2eb', '#3cb8ff', '#7c94ff', '#be87ff', '#8872fd', '#4f95fa', '#23d9c0', '#68bdfd']
function blend(a: string, b: string, t: number) {
  return (
    '#' +
    [1, 3, 5]
      .map((i) => {
        const x = parseInt(a.slice(i, i + 2), 16)
        const y = parseInt(b.slice(i, i + 2), 16)
        return round(x + (y - x) * t)
          .toString(16)
          .padStart(2, '0')
      })
      .join('')
  )
}
export function color(mode: SceneMode, i: number, value: number | null) {
  if (mode === 'structure') return spectral[(i + Math.floor(i / 8) * 3) % spectral.length]
  if (value === null || !Number.isFinite(value)) return '#78899f'
  const f = 3 * clamp(value, 0, 1)
  const ix = min(2, Math.floor(f))
  return blend(heat[ix], heat[ix + 1], f - ix)
}

// Only these short labels may enter the self-contained exported SVG.
// Never include source identifiers or arbitrary text provided by a file.
function safeLabel(label: string, i: number) {
  return /^(chr)?([1-9]|1\d|2[0-2]|X|Y)$/i.test(label)
    ? label.replace(/^chr/i, '').toUpperCase()
    : '#' + (i + 1)
}

function sky(width: number, height: number, yaw: number, pitch: number) {
  const haze = (id: string, c: string) =>
    `<radialGradient id="${id}"><stop stop-color="${c}"/><stop offset="1" stop-color="${c}" stop-opacity="0"/></radialGradient>`
  const defs = haze('a', '#154c76') + haze('b', '#352b77') + haze('c', '#bdfbff') + haze('s', '#01bde7')
  let out = `<defs>${defs}</defs><rect width="100%" height="100%" fill="#050b20"/>
    <ellipse cx="17%" cy="22%" rx="70%" ry="83%" fill="url(#a)" opacity=".52"/>
    <ellipse cx="84%" cy="80%" rx="63%" ry="86%" fill="url(#b)" opacity=".65"/>`
  // A fixed field of distant particles, decorrelated from the input.
  let seed = 77
  const rand = () => (seed = (seed * 16807) % 2147483647) / 2147483647
  for (let i = 0; i < min(380, (width * height) / 1250); i++) {
    const z = rand()
    const x = fmt(rand() * (width + 40) - 20 + sin(yaw) * z * 18)
    const y = fmt(rand() * (height + 28) - 14 + sin(pitch) * z * 14)
    const blur = i % 13 === 0
    out += `<circle cx="${x}" cy="${y}" r="${fmt(blur ? 2 + z * 6 : 0.3 + z * 0.8)}" fill="${blur ? 'url(#c)' : '#a6caff'}" opacity="${fmt(blur ? 0.14 : 0.12 + rand() * 0.44)}"/>`
  }
  return out
}

type Point = { x: number; y: number; z: number; r: number }
function project(yaw: number, pitch: number, tilt: number, focal: number) {
  const a = cos(yaw),
    b = sin(yaw),
    c = cos(pitch),
    d = sin(pitch)
  const u = cos(tilt),
    v = sin(tilt)
  return (x: number, y: number, z: number, radius: number): Point => {
    const x1 = x * a + z * b
    const z1 = z * a - x * b
    const y1 = y * c - z1 * d
    const depth = y * d + z1 * c
    const scale = focal / (focal - depth)
    return { x: (x1 * u - y1 * v) * scale, y: (y1 * u + x1 * v) * scale, z: depth, r: radius * scale }
  }
}

function material(id: number, tint: string) {
  const stops = [
    blend(tint, '#031232', 0.45),
    tint,
    blend(tint, '#fffaff', 0.63),
    tint,
    blend(tint, '#101644', 0.68),
    tint,
  ]
  const offsets = [0, 0.14, 0.29, 0.55, 0.9, 1]
  return `<linearGradient id="m${id}">${stops.map((c, i) => `<stop offset="${offsets[i]}" stop-color="${c}"/>`).join('')}</linearGradient>`
}

// Tapered rounded tube in its own local frame. Ridges are decorative,
// independent of measured data, not inferred chromosome bands.
function tube(p: Point, q: Point, i: number, far: boolean) {
  const len = fmt(Math.hypot(q.y - p.y, q.x - p.x))
  const angle = fmt((Math.atan2(p.x - q.x, q.y - p.y) * 180) / Math.PI)
  const r = fmt(p.r * 0.66),
    s = fmt(q.r),
    b = fmt(s * 0.17)
  const contour = `M${-r} 0Q0 ${-r * 2} ${r} 0Q${s + b} ${fmt(len * 0.43)} ${s} ${len}a${s} ${s} 0 0 1 ${-2 * s} 0Q${-s - b} ${fmt(len * 0.51)} ${-r} 0Z`
  let lines = ''
  const n = min(13, Math.floor(len / max(2, s * 0.66)))
  for (let j = 1; j <= n; j++) {
    const y = fmt((len * j) / (n + 1))
    const w = fmt(0.64 * (r + ((s - r) * j) / (n + 1)))
    lines += `M${-w} ${y}q${w} ${fmt(w * 0.68)} ${2 * w} ${fmt(-w * 0.09)}`
  }
  return `<g transform="translate(${fmt(p.x)} ${fmt(p.y)}) rotate(${angle})">
    <path d="${contour}" fill="url(#m${i})" stroke="#cbfaff" stroke-opacity=".22" stroke-width=".5"/>
    <path d="${lines}" fill="none" stroke="#efffff" stroke-width="${fmt(max(0.5, s * 0.16))}" opacity=".22"/>
    <ellipse cx="${fmt(-0.31 * s)}" cy="${fmt(len + 0.23 * s)}" rx="${fmt(0.37 * s)}" ry="${fmt(0.34 * s)}" fill="#ecffff" opacity=".42"/>
    ${far ? `<path d="${contour}" fill="#040d2c" opacity=".24"/>` : ''}
  </g>`
}

function model(item: SceneItem, id: number, paired: boolean, size: number, ratio: number, view: Camera) {
  const length = size * (0.42 + 0.49 * ratio)
  const rad = min(length * 0.09, size * 0.058)
  const tilt = sin(1.6 + id * 3.8) * 0.16
  const pivot = project(view.yaw + 0.18 * cos(id), view.pitch - 0.12, tilt, size * 3)
  const arms: { z: number; draw: string }[] = []
  for (const homolog of paired ? [-1, 1] : [0]) {
    const cx = homolog * 0.167 * size
    const cz = homolog * 0.065 * size
    const mid = -0.09 * length
    for (const side of [-1, 1]) {
      const root = pivot(cx + side * rad * 0.48, mid, cz, rad)
      for (const top of [-1, 1]) {
        const y = top * (length * 0.5 - rad)
        const x = cx + side * rad * (top < 0 ? 1.23 : 1.47) + (y - mid) * homolog * 0.095
        const tip = pivot(x, y, cz + side * top * rad * 0.74, rad)
        arms.push({ z: (tip.z + root.z) / 2, draw: tube(root, tip, id, tip.z + root.z < -size * 0.07) })
      }
    }
  }
  const markers = new Map<number, { point: Point; favorite: boolean }>()
  const side = paired ? 1 : 0
  for (const mark of item.marks) {
    if (!(mark.position >= 0 && mark.position <= 1)) continue
    const y = (mark.position - 0.5) * (length - 2 * rad)
    const point = pivot(side * 0.167 * size, y, side * 0.065 * size, 0)
    const bin = round(y / max(5, rad))
    if (!markers.has(bin) || !mark.favorite) markers.set(bin, { point, favorite: mark.favorite })
  }
  let out = arms
    .sort((a, b) => a.z - b.z)
    .map((arm) => arm.draw)
    .join('')
  for (const { point, favorite } of markers.values()) {
    const fill = favorite ? '#ffd16a' : '#91fff3'
    const x = fmt(point.x),
      y = fmt(point.y)
    const left = x < 0 ? -1 : 1
    const end = fmt(left * size * 0.37)
    out += `<path d="M${x} ${y}H${end}" stroke="${fill}" stroke-width="1.25"/>
      <circle cx="${end}" cy="${y}" r="8" fill="${fill}" opacity=".18"/>
      <circle cx="${end}" cy="${y}" r="5" fill="${fill}" opacity=".32"/>
      <circle cx="${end}" cy="${y}" r="${favorite ? 3.7 : 2.8}" fill="${fill}" stroke="#091228" stroke-width="1.2"/>`
  }
  return out
}

export function renderScene(
  items: SceneItem[],
  selected: string,
  mode: SceneMode,
  camera: Camera,
  w: number,
  h: number,
) {
  const width = round(clamp(w, 1, 4096)),
    height = round(clamp(h, 1, 4096))
  const scale = clamp(camera.scale, 0.75, 3)
  const yaw = Number.isFinite(camera.yaw) ? camera.yaw : 0
  const pitch = clamp(camera.pitch, -0.87, 0.87)
  const columns = max(1, min(items.length, width / height > 1.57 ? 8 : width / height > 0.98 ? 6 : 4))
  const rows = max(1, Math.ceil(items.length / columns))
  const maxLength = items.reduce((n, item) => max(n, Number.isFinite(item.length) ? item.length : 0), 1)
  const cellW = ((width - 16) / columns) * scale
  const cellH = ((height - 28) / rows) * scale
  const font = clamp(min(cellW, cellH) * 0.132, 11, 17)
  const size = max(1, min(cellH - font - 10, cellW * 1.03))
  const active = max(
    0,
    items.findIndex((item) => item.id === selected),
  )
  // Keep the inspected chromosome visible at every magnification.
  const offset = (index: number, step: number, extent: number, total: number) =>
    clamp(
      (index + 0.5 - total / 2) * step,
      -max(0, (total * step - extent) / 2),
      max(0, (total * step - extent) / 2),
    )
  const dx = offset(active % columns, cellW, width - 16, columns)
  const dy = offset(Math.floor(active / columns), cellH, height - 28, rows)
  let drawing = sky(width, height, yaw, pitch)
  const cells = items.map((item, i) => {
    const label = safeLabel(item.label, i)
    const x = fmt(width / 2 - dx + ((i % columns) + 0.5 - columns / 2) * cellW)
    const y = fmt(height / 2 - 6 - dy + (Math.floor(i / columns) + 0.5 - rows / 2) * cellH)
    const selectedHere = selected === item.id
    const tint = color(mode, i, item.value)
    const ratio = clamp(item.length / maxLength, 0, 1)
    const paired = label !== 'X' && label !== 'Y'
    const textY = fmt((cellH - font) / 2 - 4)
    const halo = fmt(size * 0.54)
    const origin = fmt(-(font + 4) / 2)
    if (x > -cellW && x < width + cellW && y > -cellH && y < height + cellH) {
      drawing += `<g transform="translate(${x} ${y})"><defs>${material(i, tint)}</defs>
        <ellipse cy="${origin}" rx="${halo}" ry="${halo}" opacity="${selectedHere ? 0.65 : 0.15}" fill="url(#${selectedHere ? 's' : 'a'})"/>`
      if (selectedHere) {
        drawing += `<rect x="${fmt(-cellW * 0.46)}" y="${fmt(-cellH * 0.48)}" width="${fmt(cellW * 0.92)}" height="${fmt(cellH * 0.96)}" rx="14" fill="#3ad8fc" fill-opacity=".08" stroke="#71f3ff" stroke-opacity=".75"/>
          <ellipse cy="${fmt(origin + size * 0.42)}" rx="${fmt(size * 0.38)}" ry="${fmt(size * 0.074)}" fill="#45f3ff" fill-opacity=".09" stroke="#73efff" stroke-opacity=".67"/>`
      }
      drawing += `<g transform="translate(0 ${origin})">${model(item, i, paired, size, ratio, { yaw, pitch, scale })}</g>
        <text y="${textY}" text-anchor="middle" dominant-baseline="central" fill="${selectedHere ? '#9fffff' : '#d9e7ff'}" font-family="Arial,sans-serif" font-weight="600" font-size="${fmt(font)}">${label}</text></g>`
    }
    return { label, x, y }
  })
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="${width * 2}" height="${height * 2}" viewBox="0 0 ${width} ${height}">
  ${drawing}<text x="${width - 10}" y="${height - 6}" text-anchor="end" fill="#93aacf" font-size="10" font-family="Arial,sans-serif">GenomeDock · schematic</text></svg>`
  return { svg, cells, width, height, cellW, cellH, columns }
}
