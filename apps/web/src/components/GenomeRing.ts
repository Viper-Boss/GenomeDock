// SPDX-License-Identifier: AGPL-3.0-only
export const ringLimit = 32
export const minimumArc = 8
const gap = 1.5

export interface Arc {
  start: number
  span: number
}

// Degrees clockwise from twelve. Clamp tiny chromosomes before distributing
// the remaining arc so the other lengths keep their exact ratios.
export function layout(lengths: number[]): Arc[] {
  if (!lengths.length || lengths.length > ringLimit || lengths.some((n) => !Number.isSafeInteger(n) || n <= 0))
    return []
  const spans = Array<number>(lengths.length)
  let remaining = 360 - lengths.length * gap
  let bases = lengths.reduce((total, n) => total + n, 0)
  const order = lengths.map((n, i) => ({ n, i })).sort((a, b) => a.n - b.n)
  for (const { n, i } of order) {
    spans[i] = Math.max(minimumArc, (remaining * n) / bases)
    remaining -= spans[i]
    bases -= n
  }
  let start = gap / 2
  return spans.map((span) => {
    const arc = { start, span }
    start += span + gap
    return arc
  })
}

export function point(degrees: number, radius: number) {
  const radians = (degrees * Math.PI) / 180
  return [radius * Math.sin(radians), -radius * Math.cos(radians)]
}

export function arcPath(arc: Arc, radius: number) {
  const start = point(arc.start, radius)
  const end = point(arc.start + arc.span, radius)
  return `M ${start} A ${radius} ${radius} 0 ${arc.span > 180 ? 1 : 0} 1 ${end}`
}

export function position(arc: Arc, length: number, dx: number, dy: number) {
  const degrees = ((Math.atan2(dx, -dy) * 180) / Math.PI + 360) % 360
  const fraction = Math.max(0, Math.min(1, (degrees - arc.start) / arc.span))
  return 1 + Math.round((length - 1) * fraction)
}
