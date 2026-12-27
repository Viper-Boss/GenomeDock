// SPDX-License-Identifier: AGPL-3.0-only
import type { Job } from '../api/types'

export function receipt(job: Job) {
  const { id, kind, state, result } = job
  if (
    typeof id !== 'string' ||
    !/^[a-zA-Z0-9_-]{1,128}$/.test(id) ||
    state !== 'completed' ||
    !['instrument_zip', 'reads_zip', 'reads_cram'].includes(kind)
  )
    return null
  const hash = (s: unknown) => (typeof s === 'string' && /^[a-f0-9]{64}$/i.test(s) ? s.toLowerCase() : null)
  const output = hash(result?.sha256)
  const index = kind === 'reads_cram' ? hash(result?.index_sha256) : null
  if (!output || (kind === 'reads_cram' && !index)) return null
  return { id, kind, output, index }
}

// Keep the recorded basename verbatim or reject it entirely. Never fall back
// to slicing untrusted text. Shared by receipt export and local verification.
export function sumsBasename(path: string, withIndex: boolean) {
  if (typeof path !== 'string' || /[\p{Cc}\p{Cf}\p{Zl}\p{Zp}\uFFFD]/u.test(path)) return null
  const windows = /^[A-Za-z]:[\\/]/.test(path)
  if (!windows && (!/^\/(?!\/)/.test(path) || path.includes('\\'))) return null
  const parts = (windows ? path.slice(3) : path.slice(1)).split(/[\\/]/)
  if (parts.some((part) => !part || part === '.' || part === '..' || part.includes(':'))) return null
  const name = parts[parts.length - 1]
  const ext = withIndex ? '.cram' : '.zip'
  if (!name.toLowerCase().endsWith(ext)) return null
  const stem = name.slice(0, -ext.length)
  if (
    !/^[\p{L}\p{N}_][\p{L}\p{N}\p{M} _+().-]*$/u.test(stem) ||
    /[. ]$/.test(stem) ||
    /^(?:CON|PRN|AUX|NUL|COM[0-9¹²³]|LPT[0-9¹²³]) *(?:\.|$)/i.test(stem) ||
    new TextEncoder().encode(name + (withIndex ? '.crai' : '')).length > 255
  )
    return null
  return name
}

export function sumsText(record: NonNullable<ReturnType<typeof receipt>>, path: string) {
  const name = sumsBasename(path, !!record.index)
  if (!name) return null
  return record.output + '  ' + name + '\n' + (record.index ? record.index + '  ' + name + '.crai\n' : '')
}
