// SPDX-License-Identifier: AGPL-3.0-only
import { validFileId } from './fileCompare'

export interface PickedFile {
  id: string
  name: string
}

export interface LibraryItem extends PickedFile {
  format: string
  bytes: number
  access: 'available' | 'missing' | 'unavailable' | 'changed'
  has_digest: boolean
  same_group: number | null
  size_group: number | null
  extension_mismatch: boolean
  quickcheck_failed: boolean
  checksum_conflict: boolean
}

export type LibraryCheck = { checked_at: string; items: LibraryItem[] }
export type Filter = 'all' | 'same' | 'possible' | 'unavailable' | 'unhashed' | 'warning'

function group(value: number | null) {
  return value === null || (Number.isSafeInteger(value) && value > 0 && value <= 10000)
}

// Reject truncated/mixed responses. Never turn a failed scan into "no issues".
export function validate(data: LibraryCheck) {
  if (!Array.isArray(data?.items) || data.items.length > 10000 ||
      typeof data.checked_at !== 'string' || !Number.isFinite(Date.parse(data.checked_at))) return false
  const ids = new Set<string>()
  const same = new Map<number, LibraryItem[]>()
  const size = new Map<number, LibraryItem[]>()
  for (const f of data.items) {
    if (!f || !validFileId(f.id) || ids.has(f.id) || typeof f.name !== 'string' ||
        typeof f.format !== 'string' || !/^[a-z0-9_]{1,20}$/.test(f.format) ||
        !Number.isSafeInteger(f.bytes) || f.bytes < 0 ||
        !['available', 'missing', 'unavailable', 'changed'].includes(f.access) ||
        typeof f.has_digest !== 'boolean' || typeof f.extension_mismatch !== 'boolean' ||
        typeof f.quickcheck_failed !== 'boolean' || typeof f.checksum_conflict !== 'boolean' ||
        (f.checksum_conflict && f.has_digest) || !group(f.same_group) || !group(f.size_group)) return false
    if (f.access !== 'available' && (f.has_digest || f.size_group || f.quickcheck_failed)) return false
    ids.add(f.id)
    if (f.same_group) {
      if (!f.has_digest) return false
      const list = same.get(f.same_group) ?? []
      list.push(f)
      same.set(f.same_group, list)
    }
    if (f.size_group) {
      const list = size.get(f.size_group) ?? []
      list.push(f)
      size.set(f.size_group, list)
    }
  }
  for (const list of same.values()) {
    if (list.length < 2 || list.some(f => f.bytes !== list[0].bytes)) return false
  }
  for (const list of size.values()) {
    if (list.length < 2 || list.every(f => f.has_digest) || list.some(f => f.bytes !== list[0].bytes)) return false
  }
  return true
}

export function categories(items: LibraryItem[]): Record<Filter, LibraryItem[]> {
  const bySize = (a: LibraryItem, b: LibraryItem) => b.bytes - a.bytes || a.name.localeCompare(b.name)
  return {
    all: [...items].sort(bySize),
    same: items.filter(f => f.same_group !== null).sort((a,b) =>
      b.bytes - a.bytes || a.same_group! - b.same_group! || bySize(a,b)),
    possible: items.filter(f => f.size_group !== null).sort((a,b) =>
      b.bytes - a.bytes || Number(a.has_digest) - Number(b.has_digest) || bySize(a,b)),
    unavailable: items.filter(f => f.access !== 'available').sort(bySize),
    unhashed: items.filter(f => f.access === 'available' && !f.has_digest).sort(bySize),
    warning: items.filter(f => f.extension_mismatch || f.quickcheck_failed || f.checksum_conflict).sort(bySize),
  }
}
