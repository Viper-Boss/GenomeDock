// SPDX-License-Identifier: AGPL-3.0-only
import type { FileDetail, FileRecord, Job } from '../../api/types'
import { reconcileManifest } from './deliveryManifest'

export const isAlignment = (format: string) => ['bam', 'cram', 'sam'].includes(format)
const isReads = (format: string) => ['fastq', 'fastq_gz'].includes(format)

export interface Expectations {
  alignment: boolean
  variants: boolean
  paired: boolean
}

type Item = Pick<FileRecord, 'path' | 'format' | 'exists'>
// Require the same directory, prefix, lane and chunk. A name is never proof of sample identity.
function readKey(path: string) {
  const split = Math.max(path.lastIndexOf('\\'), path.lastIndexOf('/')) + 1
  const name = path.slice(split)
  const match = name.match(/^(.*[._-]|)R([12])([._-]\d+)?\.(?:fastq|fq)(?:\.gz)?$/i)
  return match && { key: JSON.stringify([path.slice(0, split), match[1], match[3]]), end: match[2] }
}

function readGroups<T extends Item>(reads: T[]) {
  const groups = new Map<string, { first: T[]; second: T[] }>()
  let ambiguous = 0
  for (const item of reads) {
    const tag = readKey(item.path)
    if (!tag) {
      ambiguous++
      continue
    }
    const group = groups.get(tag.key) ?? { first: [], second: [] }
    if (tag.end === '1') group.first.push(item)
    else group.second.push(item)
    groups.set(tag.key, group)
  }
  const pairs: [T, T][] = []
  let incomplete = 0
  for (const { first, second } of groups.values()) {
    if (first.length === 1 && second.length === 1) pairs.push([first[0], second[0]])
    else if (first.length > 1 || second.length > 1) ambiguous += first.length + second.length
    else incomplete++
  }
  return { pairs, incomplete, ambiguous }
}

export function isDeliveryPair(a: FileRecord, b: FileRecord) {
  const valid = (f: FileRecord) =>
    f.exists === true &&
    isReads(f.format) &&
    !f.extension_mismatch &&
    Number.isSafeInteger(f.byte_size) &&
    f.byte_size > 0 &&
    typeof f.path === 'string' &&
    /^[a-zA-Z0-9][a-zA-Z0-9_-]{0,127}$/.test(f.id) &&
    !(f.id in Object.prototype)
  if (!valid(a) || !valid(b) || a.id === b.id) return false
  const left = readKey(a.path),
    right = readKey(b.path)
  return !!left && !!right && left.key === right.key && left.end === '1' && right.end === '2'
}

// Keep unavailable or unverified siblings in the grouping to avoid silently
// promoting one of multiple candidates. Never compose a pair from click order.
export function verifiedMates(files: FileRecord[], matched: ReadonlyMap<string, string>) {
  const result = new Map<string, FileRecord>()
  for (const [a, b] of readGroups(files.filter((f) => isReads(f.format))).pairs) {
    const first = matched.get(a.id),
      second = matched.get(b.id)
    if (
      first &&
      second &&
      digestState(first, null) === 'pending' &&
      digestState(second, null) === 'pending' &&
      first.trim().toLowerCase() !== second.trim().toLowerCase() &&
      isDeliveryPair(a, b)
    )
      result.set(a.id, b)
  }
  return result
}

export function deliveryGaps(items: Item[], expected: Expectations) {
  const present = items.filter((item) => item.exists)
  const reads = present.filter((item) => isReads(item.format))
  const { pairs, incomplete, ambiguous } = readGroups(reads)
  const paired = pairs.length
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
  const { values, rejected } = reconcileManifest(text, selected, available)
  return { values, rejected }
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
