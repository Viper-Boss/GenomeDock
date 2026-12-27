// SPDX-License-Identifier: AGPL-3.0-only
import type { FileDetail, FileRecord, Job } from '../../api/types'

export const isAlignment = (format: string) => ['bam', 'cram', 'sam'].includes(format)
const isReads = (format: string) => ['fastq', 'fastq_gz'].includes(format)

export interface Expectations {
  alignment: boolean
  variants: boolean
  paired: boolean
}

type Item = Pick<FileRecord, 'path' | 'format' | 'exists'>
// Require the same directory, stem, lane and chunk. A name is never proof of sample identity.
export function deliveryGaps(items: Item[], expected: Expectations) {
  const present = items.filter((item) => item.exists)
  const reads = present.filter((item) => isReads(item.format))
  const pairs = new Map<string, number[]>()
  let ambiguous = 0
  for (const item of reads) {
    const match = item.path.match(/^(.*[\\/]|)([^\\/]*[._-]|)R([12])([._-]\d+)?\.(?:fastq|fq)(?:\.gz)?$/i)
    if (!match) {
      ambiguous++
      continue
    }
    const key = JSON.stringify([match[1], match[2], match[4]])
    const counts = pairs.get(key) ?? [0, 0]
    counts[Number(match[3]) - 1]++
    pairs.set(key, counts)
  }
  let paired = 0,
    incomplete = 0
  for (const [left, right] of pairs.values()) {
    if (left === 1 && right === 1) paired++
    else if (left > 1 || right > 1) ambiguous += left + right
    else incomplete++
  }
  return {
    alignment: expected.alignment && !present.some((f) => ['bam', 'cram'].includes(f.format)),
    variants: expected.variants && !present.some((f) => ['vcf', 'vcf_gz', 'bcf'].includes(f.format)),
    noReads: expected.paired && !reads.length,
    paired,
    incomplete,
    ambiguous,
  }
}

export function digestState(input: string, actual: string | null) {
  const value = input.trim()
  const valid = /^[\da-f]{64}$/i
  if (!value) return 'empty'
  if (!valid.test(value)) return 'invalid'
  if (!actual || !valid.test(actual)) return 'pending'
  return value.toLowerCase() === actual.toLowerCase() ? 'match' : 'mismatch'
}

// GNU sha256sum text / binary lines. Never resolve user input as a path or pick
// the first occurrence of a name repeated in the library selection or manifest.
export function parseManifest(
  text: string,
  selected: Pick<FileRecord, 'display_name' | 'id'>[],
  available: Set<string>,
) {
  const names = new Map<string, string | null>()
  for (const f of selected) names.set(f.display_name, names.has(f.display_name) ? null : f.id)
  const values = new Map<string, string>()
  const seen = new Set<string>()
  let lines = 0
  for (const line of text.split(/\r?\n/)) {
    if (!line.trim()) continue
    lines++
    const match = /^(\S+) [ *]([^\\/:*\x00-\x1f\x7f]+)$/.exec(line)
    if (!match) continue
    const [, hash, name] = match
    const id = names.get(name)
    if (!id || !available.has(id) || name !== name.trim() || name === '.' || name === '..') continue
    if (seen.has(id)) values.delete(id)
    else if (/^[0-9a-f]{64}$/i.test(hash)) values.set(id, hash.toLowerCase())
    seen.add(id)
  }
  return { values, rejected: lines - values.size }
}

export function indexState({ file, index_candidates }: FileDetail) {
  if (!file.exists) return 'unknown'
  if (['vcf_gz', 'fasta_gz'].includes(file.format) && !file.bgzf) return 'recompress'
  if (!['bam', 'cram', 'vcf_gz', 'bcf', 'fasta', 'fasta_gz'].includes(file.format)) return 'na'
  return index_candidates.length ? 'candidate' : 'missing'
}

export function referenceState({ file, matches }: FileDetail, verified: Set<string> | null) {
  if (!isAlignment(file.format)) return 'na'
  const sequences = file.header?.sequences
  const count = sequences?.length
  if (!file.exists || !count || !verified) return 'unknown'
  const candidates = matches.filter(
    (m) => m.file_id === file.id && (!file.reference_id || m.reference_id === file.reference_id),
  )
  const exact = candidates.filter(
    ({ reference_id, report }) =>
      verified.has(reference_id) &&
      report.status === 'exact' &&
      report.md5_verified &&
      report.total === count &&
      report.matched_md5 === count &&
      report.conflicts === 0 &&
      report.missing === 0 &&
      report.rows?.length === count &&
      report.rows.every((row, i) => {
        const seq = sequences[i]
        return (
          row.kind === 'md5' &&
          row.name === seq.name &&
          row.length === seq.length &&
          row.reference_length === seq.length &&
          !!seq.md5 &&
          /^[a-fA-F0-9]{32}$/.test(seq.md5) &&
          row.md5 === seq.md5 &&
          row.reference_md5 === seq.md5
        )
      }),
  )
  if (exact.length === 1) return 'exact'
  if (exact.length > 1) return 'multiple'
  if (file.reference_id && candidates.some((m) => m.report.status === 'mismatch')) return 'mismatch'
  return 'unknown'
}

// An accepted job, or even a completed quickcheck, is not evidence of a passed check.
export function inspectJob(job: Job, id: string, kind: 'quickcheck' | 'sha256') {
  if (job.input_file_id !== id || job.kind !== kind || job.state !== 'completed') return null
  if (kind === 'quickcheck')
    return typeof job.result?.passed === 'boolean' ? (job.result.passed as boolean) : null
  const digest = job.result?.sha256
  return typeof digest === 'string' && /^[\da-f]{64}$/i.test(digest) ? digest : null
}
