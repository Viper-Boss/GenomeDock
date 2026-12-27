// SPDX-License-Identifier: AGPL-3.0-only
import type { FileRecord, Job, ReferenceRecord } from '../api/types'

export interface ReadBatchDraft {
  first: FileRecord
  second: FileRecord | null
  reference: ReferenceRecord | null
  directory: string
  outputName: string
  estimate: number
}
export const MAX_READ_BATCH = 12
// Each open form owns one set of anonymous labels. Keep the numbering
// stable across filtering, a different order of selection and row removal.
// These are display labels only, not filesystem identity checks.
export function folderNumbers() {
  const numbers = new Map<string, number>()
  return (path: string) => {
    const key = path.replace(/\\/g, '/').replace(/\/+$/, '')
    const previous = numbers.get(key)
    if (previous) return previous
    const number = numbers.size + 1
    numbers.set(key, number)
    return number
  }
}
export function readFolder(file: { path: string }) {
  return file.path?.slice(0, Math.max(file.path.lastIndexOf('/'), file.path.lastIndexOf('\\')) + 1) || ''
}
type Input = Pick<FileRecord, 'id' | 'path' | 'display_name' | 'format' | 'byte_size' | 'mtime' | 'sha256'>
type Reference = Pick<
  ReferenceRecord,
  'id' | 'name' | 'release_id' | 'fasta_path' | 'seq_count' | 'total_length' | 'total_bytes'
>
export interface ReadPlan extends Pick<ReadBatchDraft, 'outputName' | 'directory' | 'estimate'> {
  first: Input
  second: Input | null
  reference: Reference | null
}
export type BatchIssue = 'limit' | 'invalid' | 'directory' | 'duplicate' | 'collision' | 'reference'
export const validId = (value: unknown) => typeof value === 'string' && /^[a-zA-Z0-9_-]{1,128}$/.test(value)
const invalidText = /[\p{Cc}\p{Cf}\p{Zl}\p{Zp}\uFFFD]/u
function absolute(path: string) {
  if (!path || path.trim() !== path || invalidText.test(path)) return false
  const windows = /^[a-z]:[\\/]/i.test(path)
  const share = /^(?:\\\\|\/\/)[^\\/:?*]+[\\/][^\\/:?*]+(?:[\\/]|$)/.test(path)
  if (!windows && !share && (!/^\/(?!\/)/.test(path) || path.includes('\\'))) return false
  const rest = path.slice(windows ? 3 : share ? 2 : 1)
  return !rest.includes(':') && !rest.split(/[\\/]/).some((part) => part === '..' || part === '.')
}
// Fold for conservative conflict detection only. Never send a folded path.
const canonical = (value: string) =>
  value
    .normalize('NFKC')
    .replace(/[\\/]+/g, '/')
    .replace(/\/$/, '')
    .toUpperCase()
const duplicate = (a: Input, b: Input) => a.id === b.id || canonical(a.path) === canonical(b.path)
function input(f: FileRecord): Input {
  const { id, path, display_name, format, byte_size, mtime, sha256 } = f
  return { id, path, display_name, format, byte_size, mtime, sha256 }
}
function reference(r: ReferenceRecord): Reference {
  const { id, name, release_id, fasta_path, seq_count, total_length, total_bytes } = r
  return { id, name, release_id, fasta_path, seq_count, total_length, total_bytes }
}
export const usableBatchInput = (f: FileRecord) =>
  validId(f.id) &&
  f.exists === true &&
  !f.extension_mismatch &&
  ['fastq', 'fastq_gz'].includes(f.format) &&
  Number.isSafeInteger(f.byte_size) &&
  f.byte_size > 0 &&
  absolute(f.path) &&
  !/[\\/]$/.test(f.path)

export function prepareReadPlan(draft: ReadBatchDraft, existing: ReadPlan[]): ReadPlan | BatchIssue {
  if (existing.length >= MAX_READ_BATCH) return 'limit'
  const { first, second, outputName, reference: ref } = draft
  if (!usableBatchInput(first) || (second && !usableBatchInput(second))) return 'invalid'
  const slash = Math.max(first.path.lastIndexOf('/'), first.path.lastIndexOf('\\'))
  // Explicit even for R1's own folder. A null directory could select the global output folder.
  const directory =
    draft.directory ||
    first.path.slice(0, slash === 0 || (slash === 2 && first.path[1] === ':') ? slash + 1 : slash)
  if (absolute(directory) && /^[\\/]{2}/.test(directory)) return 'directory'
  if (
    !absolute(directory) ||
    !outputName.endsWith('.zip') ||
    outputName.length <= 4 ||
    outputName.trim() !== outputName ||
    new TextEncoder().encode(outputName).length > 200 ||
    invalidText.test(outputName) ||
    outputName.includes('##idx##') ||
    /^-|[\\/:*?"<>|]|^(?:con|prn|aux|nul|com[0-9¹²³]|lpt[0-9¹²³]) *\./i.test(outputName)
  )
    return 'invalid'
  if (ref && (!validId(ref.id) || ref.validation_status !== 'verified' || !absolute(ref.fasta_path)))
    return 'reference'
  if (second && duplicate(first, second)) return 'duplicate'
  for (const row of existing) {
    for (const used of [row.first, row.second]) {
      if (used && (duplicate(used, first) || (second && duplicate(used, second)))) return 'duplicate'
    }
    if (
      canonical(row.directory) === canonical(directory) &&
      canonical(row.outputName) === canonical(outputName)
    )
      return 'collision'
  }
  const { estimate } = draft
  if (
    estimate <= 0 ||
    !Number.isSafeInteger(estimate) ||
    !Number.isSafeInteger(estimate + existing.reduce((n, row) => n + row.estimate, 0))
  )
    return 'invalid'
  return {
    first: input(first),
    second: second ? input(second) : null,
    reference: ref ? reference(ref) : null,
    outputName,
    directory,
    estimate,
  }
}
export function sameInput(f: FileRecord | undefined, expected: Input) {
  return (
    f &&
    usableBatchInput(f) &&
    f.id === expected.id &&
    f.path === expected.path &&
    f.format === expected.format &&
    f.byte_size === expected.byte_size &&
    f.mtime === expected.mtime &&
    f.sha256 === expected.sha256
  )
}
export function sameReference(r: ReferenceRecord, expected: Reference) {
  return (
    r.validation_status === 'verified' &&
    r.id === expected.id &&
    r.fasta_path === expected.fasta_path &&
    r.seq_count === expected.seq_count &&
    r.total_length === expected.total_length &&
    r.total_bytes === expected.total_bytes &&
    r.release_id === expected.release_id
  )
}
export function readRequest(row: ReadPlan, key: string) {
  return {
    kind: 'reads_zip',
    file_id: row.first.id,
    second_file_id: row.second?.id ?? null,
    reference_id: row.reference?.id ?? null,
    output_dir: row.directory,
    output_name: row.outputName,
    threads: null,
    client_request_id: key,
  }
}
export function matchesReadJob(job: Job, row: ReadPlan) {
  return (
    validId(job?.id) &&
    job.kind === 'reads_zip' &&
    job.input_file_id === row.first.id &&
    job.params?.file_id === row.first.id &&
    job.params.second_file_id === (row.second?.id ?? null) &&
    job.params.reference_id === (row.reference?.id ?? null) &&
    [
      'created',
      'validating',
      'queued',
      'waiting_space',
      'waiting_reference',
      'running',
      'verifying',
      'cancel_requested',
      'cancelling',
      'completed',
      'failed',
      'interrupted',
      'cancelled',
    ].includes(job.state)
  )
}
