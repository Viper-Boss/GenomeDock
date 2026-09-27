// SPDX-License-Identifier: AGPL-3.0-only

const UNITS = ['B', 'KiB', 'MiB', 'GiB', 'TiB', 'PiB']

export function bytes(n: number | null | undefined, digits = 1): string {
  if (n === null || n === undefined || !isFinite(n)) return '—'
  let v = n
  let i = 0
  while (v >= 1024 && i < UNITS.length - 1) {
    v /= 1024
    i++
  }
  return i === 0 ? `${n} B` : `${v.toFixed(v >= 100 ? 0 : digits)} ${UNITS[i]}`
}

export function speed(bps: number | null | undefined): string {
  if (!bps) return '0 B/s'
  return bytes(bps) + '/s'
}

export function percent(v: number | null | undefined, digits = 1): string {
  if (v === null || v === undefined || !isFinite(v)) return '—'
  return `${(v * 100).toFixed(digits)}%`
}

export function duration(sec: number | null | undefined): string {
  if (sec === null || sec === undefined || !isFinite(sec) || sec < 0) return '—'
  const s = Math.floor(sec % 60)
  const m = Math.floor((sec / 60) % 60)
  const h = Math.floor(sec / 3600)
  const pad = (x: number) => String(x).padStart(2, '0')
  return h > 0 ? `${h}:${pad(m)}:${pad(s)}` : `${pad(m)}:${pad(s)}`
}

export function elapsed(from: string | null, to?: string | null): string {
  if (!from) return '—'
  const a = Date.parse(from)
  const b = to ? Date.parse(to) : Date.now()
  return duration((b - a) / 1000)
}

export function dateTime(s: string | null | undefined, lang = 'zh-CN'): string {
  if (!s) return '—'
  const d = new Date(s)
  if (isNaN(d.getTime())) return '—'
  return d.toLocaleString(lang === 'en' ? 'en-US' : 'zh-CN', { hour12: false })
}

export function num(n: number | null | undefined): string {
  if (n === null || n === undefined) return '—'
  return n.toLocaleString('en-US')
}

/** Middle-truncate long file names: "GRCh38_full_…_hla.fa.gz" */
export function middle(s: string, max = 42): string {
  if (s.length <= max) return s
  const keep = max - 1
  const head = Math.ceil(keep * 0.6)
  return s.slice(0, head) + '…' + s.slice(s.length - (keep - head))
}

export function eta(remaining: number, bps: number): number | null {
  if (!bps || bps <= 0 || remaining <= 0) return null
  return remaining / bps
}
