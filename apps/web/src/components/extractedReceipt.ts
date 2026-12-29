// SPDX-License-Identifier: AGPL-3.0-only
import type { Job } from '../api/types'
import { receipt } from './packChecksums'

export const EXTRACTED_RECEIPT_MAX_BYTES = 4096
const format = 'GenomeDock-extracted-v1'
// Same suffixes as instrument/walk.rs, in byte order for stable serialization.
const suffixes = ['bcl', 'bcl.gz', 'blow5', 'cbcl', 'fast5', 'pod5', 'slow5']
interface Base {
  format: typeof format
  archive_sha256: string
  archive_bytes: number
  input_bytes: number
}
interface Entry {
  entry: string
  bytes: number
  sha256: string
}
export type ExtractedReceipt = Base &
  (
    | { kind: 'reads_zip'; files: Entry[] }
    | {
        kind: 'instrument_zip'
        inventory_sha256: string
        file_count: number
        formats: Record<string, number>
        skipped: number
      }
  )

function object(value: unknown): value is Record<string, unknown> {
  return value !== null && typeof value === 'object' && !Array.isArray(value)
}
function hash(value: unknown): value is string {
  return typeof value === 'string' && /^[0-9a-f]{64}$/.test(value)
}
function count(value: unknown, min = 1, max = Number.MAX_SAFE_INTEGER): value is number {
  return typeof value === 'number' && Number.isSafeInteger(value) && value >= min && value <= max
}

// Project even trusted task results through an allowlist. Never include original
// names, paths, job IDs, read statistics, references, or arbitrary manifest data.
function project(value: unknown): ExtractedReceipt | null {
  if (!object(value)) return null
  const { archive_sha256, archive_bytes, kind, input_bytes } = value
  if (value.format !== format || !hash(archive_sha256) || !count(archive_bytes)) return null
  if (kind === 'reads_zip') {
    if (!count(input_bytes) || !Array.isArray(value.files) || ![1, 2].includes(value.files.length))
      return null
    const files: Entry[] = []
    let total = 0
    for (const [i, file] of value.files.entries()) {
      if (!object(file)) return null
      const { entry, bytes, sha256 } = file
      const base = 'R' + (i + 1) + '.fastq'
      if ((entry !== base && entry !== base + '.gz') || !count(bytes) || !hash(sha256)) return null
      total += bytes
      files.push({ entry, bytes, sha256 })
    }
    return total === input_bytes ? { format, archive_sha256, archive_bytes, kind, input_bytes, files } : null
  }
  const { inventory_sha256, file_count, formats, skipped } = value
  if (
    kind !== 'instrument_zip' ||
    !count(input_bytes, 0, 8 * 1024 ** 4) ||
    !hash(inventory_sha256) ||
    !count(file_count, 1, 40000) ||
    !count(skipped, 0, 100000 - file_count) ||
    !object(formats)
  )
    return null
  const ordered: Record<string, number> = {}
  let total = 0
  for (const key of Object.keys(formats).sort()) {
    const n = formats[key]
    if (!suffixes.includes(key) || !count(n, 1, file_count)) return null
    ordered[key] = n
    total += n
  }
  return total === file_count
    ? {
        format,
        archive_sha256,
        archive_bytes,
        kind,
        input_bytes,
        inventory_sha256,
        file_count,
        formats: ordered,
        skipped,
      }
    : null
}

function serialize(record: ExtractedReceipt) {
  return JSON.stringify(record) + '\n'
}
export function parseExtractedReceipt(text: string): ExtractedReceipt | null {
  if (
    typeof text !== 'string' ||
    text.length > EXTRACTED_RECEIPT_MAX_BYTES ||
    new TextEncoder().encode(text).length > EXTRACTED_RECEIPT_MAX_BYTES
  )
    return null
  try {
    const record = project(JSON.parse(text))
    // Canonical v1 only. Comparing the exact wire bytes rejects duplicate or
    // extra keys and numbers rounded by JSON.parse, including nested values.
    return record && serialize(record) === text ? record : null
  } catch {
    return null
  }
}
export function extractedReceiptText(job: Job): string | null {
  const saved = receipt(job)
  const r = job.result
  if (
    !saved ||
    !r ||
    saved.kind === 'reads_cram' ||
    r.index_sha256 != null ||
    (saved.kind === 'reads_zip' && (typeof r.paired !== 'boolean' || r.files?.length !== (r.paired ? 2 : 1)))
  )
    return null
  const record = project({
    format,
    archive_sha256: saved.output,
    archive_bytes: r.bytes,
    kind: saved.kind,
    input_bytes: r.input_bytes,
    files: r.files,
    inventory_sha256: r.inventory_sha256,
    file_count: r.file_count,
    formats: r.formats,
    skipped: r.skipped,
  })
  return record ? serialize(record) : null
}
