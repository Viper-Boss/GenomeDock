// SPDX-License-Identifier: AGPL-3.0-only
import { sumsBasename } from './packChecksums'

export const MAX_SUMS_BYTES = 2048
export type PortableSums = { name: string; sha256: string; index_sha256: string | null }

// A receipt is data, never a source of paths. Only accept the two shapes that
// GenomeDock exports. Pasting can change line endings or omit the final LF.
export function parseSums(text: string): PortableSums | null {
  if (!text || text.length > MAX_SUMS_BYTES || new TextEncoder().encode(text).length > MAX_SUMS_BYTES)
    return null
  if (/\p{Default_Ignorable_Code_Point}/u.test(text)) return null
  const lines = text.replace(/\r\n/g, '\n').split('\n')
  if (lines[lines.length - 1] === '') lines.pop()
  if (lines.length !== 1 && lines.length !== 2) return null
  const row = /^([a-f0-9]{64})  (.+)$/u
  const first = row.exec(lines[0])
  if (!first) return null
  const [, sha256, name] = first
  const cram = lines.length === 2
  if (sumsBasename('/' + name, cram) !== name) return null
  if (!cram) return { name, sha256, index_sha256: null }
  const index = row.exec(lines[1])
  if (!index || index[2] !== name + '.crai' || index[1] === sha256) return null
  return { name, sha256, index_sha256: index[1] }
}

export async function readSums(file: File): Promise<PortableSums | null> {
  // Enforce the cap before allocating a buffer, even if a user picks a WGS file.
  if (!file.size || file.size > MAX_SUMS_BYTES) return null
  const bytes = await file.arrayBuffer()
  if (bytes.byteLength !== file.size) return null
  // Preserve a leading BOM for rejection by the same parser used for paste.
  return parseSums(new TextDecoder('utf-8', { fatal: true, ignoreBOM: true }).decode(bytes))
}

export function selectedOutput(path: string, sums: PortableSums) {
  if (/\p{Default_Ignorable_Code_Point}/u.test(path)) return 'selection'
  const name = sumsBasename(path, !!sums.index_sha256)
  if (!name) return 'selection'
  return name === sums.name ? null : 'renamed'
}
