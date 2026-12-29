// SPDX-License-Identifier: AGPL-3.0-only
import { MAX_READ_BATCH, validId } from './readBatch'
import type { ReferenceRecord } from '../api/types'

// Older imports can hold a compressed source size. An indexed FASTA
// cannot be smaller than the sequence content alone.
export function recordedFastaBytes(r: Pick<ReferenceRecord, 'total_length' | 'total_bytes'>) {
  return Number.isSafeInteger(r.total_bytes) && r.total_bytes > 0 && r.total_bytes >= r.total_length
    ? r.total_bytes
    : null
}

export type ArchiveSpaceItem = {
  kind: 'instrument_zip' | 'reads_zip' | 'reads_cram'
  file_id?: string | null
  second_file_id?: string | null
  reference_id?: string | null
  output_dir?: string | null
  estimated_output_bytes?: number
}

const size = (n: unknown): n is number => typeof n === 'number' && Number.isSafeInteger(n) && n >= 0

// Construct a new transport object. Never spread a draft, input record or
// instrument preview, even if TypeScript accepts the additional fields.
export function spaceRequest(items: ArchiveSpaceItem[], labels?: number[]) {
  if (!items.length || items.length > MAX_READ_BATCH) return null
  const indices = labels ? [...labels] : items.map((_, i) => i + 1)
  if (
    indices.length !== items.length ||
    new Set(indices).size !== items.length ||
    !indices.every((i) => size(i) && i > 0)
  )
    return null
  const body: ArchiveSpaceItem[] = []
  for (const item of items) {
    if (!item || (item.output_dir != null && typeof item.output_dir !== 'string')) return null
    const output_dir = item.output_dir?.trim() || null
    const { kind, estimated_output_bytes } = item
    if (items.length > 1 && kind !== 'reads_zip') return null
    if (output_dir && (output_dir.includes('\0') || new TextEncoder().encode(output_dir).length > 4096))
      return null
    if (kind === 'instrument_zip') {
      if (!output_dir || !size(estimated_output_bytes) || !estimated_output_bytes) return null
      body.push({ kind, output_dir, estimated_output_bytes })
    } else {
      const { file_id, second_file_id = null, reference_id = null } = item
      if (
        (kind !== 'reads_zip' && kind !== 'reads_cram') ||
        !validId(file_id) ||
        (second_file_id !== null && (!validId(second_file_id) || second_file_id === file_id)) ||
        ((reference_id !== null || kind === 'reads_cram') && !validId(reference_id))
      )
        return null
      body.push({ kind, file_id, second_file_id, reference_id, output_dir })
    }
  }
  return { items: body, labels: indices }
}

type SpaceGroup = {
  rows: number[]
  available_bytes: number | null
  needed_bytes: number
  shortfall_bytes: number | null
  grouped: boolean
}
export type ArchiveSpaceResponse = { low_water_bytes: number; groups: SpaceGroup[] }

// Each requested row must appear exactly once. The configured minimum free
// space applies once per volume, not once per file or across volumes.
export function readSpace(data: ArchiveSpaceResponse, labels: number[]) {
  if (!size(data?.low_water_bytes) || !Array.isArray(data.groups) || data.groups.length > labels.length)
    return null
  const reserve = data.low_water_bytes
  const seen = new Set<number>()
  const groups = []
  for (const group of data.groups) {
    if (!Array.isArray(group?.rows) || !group.rows.length || group.rows.length > labels.length) return null
    const { rows, grouped, available_bytes: free, needed_bytes: need, shortfall_bytes: short } = group
    if (
      typeof grouped !== 'boolean' ||
      (!grouped && rows.length !== 1) ||
      !size(need) ||
      need === 0 ||
      !size(need + reserve)
    )
      return null
    if (free === null ? short !== null : !size(free) || short !== Math.max(0, need + reserve - free))
      return null
    for (const index of rows) {
      if (!size(index) || index >= labels.length || seen.has(index)) return null
      seen.add(index)
    }
    groups.push({ labels: rows.map((i) => labels[i]), grouped, free, need, short })
  }
  return seen.size === labels.length ? { reserve, groups } : null
}
