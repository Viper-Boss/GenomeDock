// SPDX-License-Identifier: AGPL-3.0-only
import type { FileRecord } from '../../api/types'

export const MANIFEST_MAX_BYTES = 1024 * 1024
export const MANIFEST_MAX_LINES = 4096
export type ManifestError = 'size' | 'lines' | 'encoding' | 'read' | 'empty'
export type ManifestReason =
  | 'matched'
  | 'manual_match'
  | 'manual_conflict'
  | 'invalid'
  | 'unsafe'
  | 'duplicate'
  | 'conflict'
  | 'ambiguous'
  | 'unavailable'
  | 'unselected'
export type ManifestIssue = Exclude<ManifestReason, 'matched' | 'manual_match'>
export function isManifestIssue(reason: ManifestReason): reason is ManifestIssue {
  return reason !== 'matched' && reason !== 'manual_match'
}
export interface ManifestRow {
  line: number
  reason: ManifestReason
  id?: string
}
export interface ManifestDecision {
  reason: ManifestReason | 'missing'
  blocked: boolean
  lines: number[]
}
export interface ManifestReport {
  error: ManifestError | null
  rows: ManifestRow[]
  counts: Record<ManifestReason, number>
  decisions: Map<string, ManifestDecision>
  values: Map<string, string>
  rejected: number
  uncovered: number
}

// "rejected" includes entries that were deliberately not applied because
// a matching manual value was retained. Those lines need no further review.
export function countManifestIssues(report: ManifestReport) {
  return report.rejected - report.counts.manual_match
}

// Do not split a megabyte of blank lines into a million array entries.
// Validate the entire input before returning any eligible digest.
type Line = { line: number; raw: string }
function scan(text: string): Line[] | ManifestError {
  if (text.length > MANIFEST_MAX_BYTES || new TextEncoder().encode(text).length > MANIFEST_MAX_BYTES)
    return 'size'
  if (/\p{Cs}/u.test(text) || text.startsWith('\uFEFF\uFEFF')) return 'encoding'
  const lines: Line[] = []
  let start = text.startsWith('\uFEFF') ? 1 : 0
  for (let line = 1; start < text.length; line++) {
    const lf = text.indexOf('\n', start)
    const end = lf < 0 ? text.length : lf > start && text[lf - 1] === '\r' ? lf - 1 : lf
    const raw = text.slice(start, end)
    if (raw.trim()) {
      if (lines.length === MANIFEST_MAX_LINES) return 'lines'
      lines.push({ line, raw })
    }
    if (lf < 0) break
    start = lf + 1
  }
  return lines
}

// The caller supplies an explicitly chosen File. Never resolve a path from
// the file name, call the server, or expose a reader exception to the UI.
export async function readManifestFile(
  file: File,
): Promise<{ ok: true; text: string } | { ok: false; error: ManifestError }> {
  let data: ArrayBuffer
  try {
    const size = file.size
    if (!Number.isSafeInteger(size) || size < 0 || size > MANIFEST_MAX_BYTES)
      return { ok: false, error: 'size' }
    if (!size) return { ok: false, error: 'empty' }
    data = await file.arrayBuffer()
    if (data.byteLength !== size || file.size !== size) return { ok: false, error: 'read' }
  } catch {
    return { ok: false, error: 'read' }
  }
  try {
    // Preserve the initial BOM for the same byte limit and validation as paste.
    const text = new TextDecoder('utf-8', { fatal: true, ignoreBOM: true }).decode(data)
    const lines = scan(text)
    if (typeof lines === 'string') return { ok: false, error: lines }
    if (!lines.length) return { ok: false, error: 'empty' }
    return { ok: true, text: text.startsWith('\uFEFF') ? text.slice(1) : text }
  } catch {
    return { ok: false, error: 'encoding' }
  }
}

function unsafe(name: string) {
  return (
    name !== name.trim() ||
    name === '.' ||
    name === '..' ||
    /[\\/:*\p{Cc}\p{Cf}\p{Zl}\p{Zp}\uFFFD]/u.test(name)
  )
}

// Even a malformed digest with an identifiable name can contradict another
// occurrence. Do not strip directories, unescape, normalize or fold filenames.
type Group = { lines: number[]; hash: string | null; conflict: boolean; unsafe: boolean }
function collect(lines: Line[]) {
  const groups = new Map<string, Group>()
  for (const { line, raw } of lines) {
    const space = raw.indexOf(' ')
    if (space < 0 || ![' ', '*'].includes(raw[space + 1])) continue
    const name = raw.slice(space + 2)
    if (!name) continue
    const token = raw.slice(0, space)
    const hash = /^[a-f0-9]{64}$/i.test(token) ? token.toLowerCase() : null
    const previous = groups.get(name)
    if (previous) {
      previous.lines.push(line)
      if (previous.hash !== hash) previous.conflict = true
    } else groups.set(name, { lines: [line], hash, conflict: false, unsafe: unsafe(name) })
  }
  return groups
}

export function reconcileManifest(
  text: string,
  selected: readonly Pick<FileRecord, 'id' | 'display_name'>[],
  available: ReadonlySet<string>,
  manual: Readonly<Record<string, string>> = {},
): ManifestReport {
  const counts: Record<ManifestReason, number> = {
    matched: 0,
    manual_match: 0,
    manual_conflict: 0,
    invalid: 0,
    unsafe: 0,
    duplicate: 0,
    conflict: 0,
    ambiguous: 0,
    unavailable: 0,
    unselected: 0,
  }
  const input = scan(text)
  const error = typeof input === 'string' ? input : null
  const lines = typeof input === 'string' ? [] : input
  const groups = collect(lines)
  const values = new Map<string, string>()
  const decisions = new Map<string, ManifestDecision>()
  // The same display name in two folders is ambiguous even when one file
  // is offline. A reused ID must not silently inherit the last row's value.
  const names = new Map<string, string | null>()
  const ids = new Set<string>()
  const repeated = new Set<string>()
  for (const { id, display_name } of selected) {
    if (ids.has(id)) repeated.add(id)
    ids.add(id)
    names.set(display_name, names.has(display_name) ? null : id)
  }

  function classify(group: Group, id: string | null | undefined): ManifestReason {
    if (group.unsafe) return 'unsafe'
    if (group.conflict) return 'conflict'
    if (group.lines.length > 1) return 'duplicate'
    if (!group.hash) return 'invalid'
    if (id === undefined) return 'unselected'
    if (!id || repeated.has(id)) return 'ambiguous'
    if (!available.has(id)) return 'unavailable'
    const typed = Object.prototype.hasOwnProperty.call(manual, id) ? manual[id]?.trim() : ''
    if (typed) return typed.toLowerCase() === group.hash ? 'manual_match' : 'manual_conflict'
    values.set(id, group.hash)
    return 'matched'
  }

  const byLine = new Map<number, ManifestRow>()
  for (const [name, group] of groups) {
    const id = names.get(name)
    const reason = classify(group, id)
    for (const line of group.lines)
      byLine.set(line, id && !repeated.has(id) ? { line, reason, id } : { line, reason })
  }
  const rows = lines.map(({ line }) => {
    const row = byLine.get(line) ?? { line, reason: 'invalid' as const }
    counts[row.reason]++
    return row
  })
  for (const { id, display_name } of selected) {
    if (repeated.has(id)) {
      decisions.set(id, { reason: 'ambiguous', blocked: true, lines: [] })
      continue
    }
    const group = groups.get(display_name)
    const missing = available.has(id) ? 'missing' : 'unavailable'
    const reason = group ? byLine.get(group.lines[0])!.reason : missing
    decisions.set(id, {
      reason,
      blocked: !!error || !['matched', 'manual_match', 'missing'].includes(reason),
      lines: group?.lines ?? [],
    })
  }
  return {
    error,
    rows,
    counts,
    decisions,
    values,
    rejected: rows.length - values.size,
    uncovered: selected.length - counts.matched - counts.manual_match,
  }
}
