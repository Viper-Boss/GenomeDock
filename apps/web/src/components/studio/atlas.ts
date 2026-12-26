// SPDX-License-Identifier: AGPL-3.0-only
import type { FileDetail } from '../../api/types'
import type { Coverage } from '../genomeSummary'

export type Row = { id: string; label: string; length: number; depth: number | null; breadth: number | null }
export type Gene = { chr: string; lo: number; hi: number; symbol: string; gid: string }
export type Mode = 'structure' | 'coverage' | 'density'
export type Note = { favorite: boolean; target: Gene & { kind: string; index: string } }

// One-shot navigation from a report. Keep the workflow ID out of links and history.
let incoming: { id: string; expires: number } | undefined
export function prepareStudio(id: string) {
  incoming = { id, expires: Date.now() + 15000 }
}
export function takeReport() {
  const item = incoming
  incoming = undefined
  return item && item.expires > Date.now() ? item.id : ''
}

// GRCh38 primary nuclear sequences, in genome-core/src/assembly38.tsv order.
export const example: Row[] = [
  248956422, 242193529, 198295559, 190214555, 181538259, 170805979, 159345973, 145138636, 138394717,
  133797422, 135086622, 133275309, 114364328, 107043718, 101991189, 90338345, 83257441, 80373285, 58617616,
  64444167, 46709983, 50818468, 156040895, 57227415,
].map((length, i) => {
  const label = i === 22 ? 'X' : i === 23 ? 'Y' : String(i + 1)
  return { id: 'chr' + label, label, length, depth: null, breadth: null }
})
export function primaryRows(rows: Coverage[]): Row[] {
  const out: Row[] = []
  for (const { label } of example) {
    const matches = rows.filter((r) => r.name === label || r.name === 'chr' + label)
    if (matches.length > 1) return []
    const [r] = matches
    if (!r) continue
    if (!Number.isSafeInteger(r.end) || r.end < 1) return []
    out.push({
      id: r.name,
      label,
      length: r.end,
      depth: Number.isFinite(r.mean_depth) && r.mean_depth >= 0 ? r.mean_depth : null,
      breadth:
        Number.isFinite(r.coverage_pct) && r.coverage_pct >= 0 && r.coverage_pct <= 100
          ? r.coverage_pct
          : null,
    })
  }
  return out
}
export function perMb(counts: Record<string, number> | undefined, row: Row) {
  const n = counts?.[row.id]
  return n !== undefined && Number.isSafeInteger(n) && n >= 0 ? (n * 1e6) / row.length : null
}
export function exactMatch({ file, matches }: FileDetail, rows: Row[], expected?: string) {
  if (!file.exists || !['bam', 'cram'].includes(file.format) || !rows.length || !file.header) return
  const seq = new Map(file.header.sequences.map((r) => [r.name, r.length]))
  if (seq.size !== file.header.sequences.length || rows.some((r) => seq.get(r.id) !== r.length)) return
  if (example.some(({ label }) => seq.has(label) && seq.has('chr' + label))) return
  const wanted = expected || file.reference_id
  const valid = matches.filter(
    (m) =>
      m.file_id === file.id &&
      m.report.status === 'exact' &&
      m.report.md5_verified &&
      (!wanted || m.reference_id === wanted),
  )
  return valid.length === 1 ? valid[0] : undefined
}
export function validHit(g: Gene, rows: Row[]) {
  return (
    Number.isSafeInteger(g.lo) &&
    Number.isSafeInteger(g.hi) &&
    g.lo >= 1 &&
    g.hi >= g.lo &&
    rows.some((r) => r.id === g.chr && g.hi <= r.length)
  )
}
export function bookmarks(notes: Note[], index: string, rows: Row[]): Gene[] {
  return notes
    .filter(
      (n) =>
        n.favorite &&
        n.target.kind === 'gene' &&
        index &&
        n.target.index === index &&
        validHit(n.target, rows),
    )
    .map(({ target: { chr, lo, hi, symbol, gid } }) => ({ chr, lo, hi, symbol, gid }))
}
export function model(
  rows: Row[],
  mode: Mode,
  counts?: Record<string, number>,
  favorites: Gene[] = [],
  hit?: Gene,
) {
  const values = rows.map((r) =>
    mode === 'coverage' ? r.depth : mode === 'density' ? perMb(counts, r) : null,
  )
  const max = Math.max(0, ...values.map((v) => v ?? 0))
  const points = new Map<string, Gene>()
  for (const g of hit ? [...favorites, hit] : favorites) {
    if (validHit(g, rows)) points.set([g.chr, g.lo, g.hi, g.gid].join(':'), g)
  }
  const items = rows.map(({ id, label, length }, i) => {
    const n = values[i]
    const marks = Array.from(points.values())
      .filter((g) => g.chr === id)
      .map((g) => ({
        position: (g.lo - 1 + (g.hi - g.lo) / 2) / Math.max(1, length - 1),
        favorite: g !== hit,
      }))
    return { id, label, length, value: n === null ? null : n / (max || 1), marks }
  })
  return { max, items }
}
export function windowAt(length: number, center: number, span: number): [number, number] {
  if (!Number.isSafeInteger(length) || length <= 0) throw new RangeError('Invalid chromosome length')
  if (!Number.isFinite(center)) center = 1
  if (!Number.isFinite(span)) span = 1
  const width = Math.min(length, 20000, Math.max(1, Math.round(span)))
  const start = Math.max(1, Math.min(length - width + 1, Math.round(center) - Math.floor(width / 2)))
  return [start, start + width - 1]
}
