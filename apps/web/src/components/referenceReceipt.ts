// SPDX-License-Identifier: AGPL-3.0-only
import type { Job } from '../api/types'
import { receipt } from './packChecksums'

export const REFERENCE_RECEIPT_MAX_BYTES = 2048
export interface ReferenceReceipt {
  kind: 'reads_cram' | 'reads_zip' | 'instrument_zip'
  sha256: string
  index_sha256: string | null
  reference: {
    sha256: string
    sequence_count: number
    bases: number
    assembly: 'GRCh37' | 'GRCh38' | null
  }
}

function exactKeys(value: unknown, keys: string[]): value is Record<string, unknown> {
  return (
    !!value &&
    typeof value === 'object' &&
    !Array.isArray(value) &&
    Object.keys(value).length === keys.length &&
    keys.every((key) => Object.prototype.hasOwnProperty.call(value, key))
  )
}

function digest(value: unknown): value is string {
  return typeof value === 'string' && /^[0-9a-f]{64}$/i.test(value)
}

function validate(value: unknown): ReferenceReceipt | null {
  if (!exactKeys(value, ['schema', 'kind', 'sha256', 'index_sha256', 'reference'])) return null
  const { schema, kind, sha256, index_sha256, reference } = value
  if (
    schema !== 1 ||
    (kind !== 'reads_zip' && kind !== 'instrument_zip' && kind !== 'reads_cram') ||
    !digest(sha256) ||
    (index_sha256 !== null && !digest(index_sha256)) ||
    (kind === 'reads_cram') !== (index_sha256 !== null) ||
    !exactKeys(reference, ['sha256', 'sequence_count', 'bases', 'assembly'])
  )
    return null
  const { sequence_count, bases, assembly } = reference
  if (
    !digest(reference.sha256) ||
    typeof sequence_count !== 'number' ||
    !Number.isSafeInteger(sequence_count) ||
    sequence_count < 1 ||
    typeof bases !== 'number' ||
    !Number.isSafeInteger(bases) ||
    bases < sequence_count ||
    (assembly !== null && assembly !== 'GRCh37' && assembly !== 'GRCh38')
  )
    return null
  return {
    kind,
    sha256: sha256.toLowerCase(),
    index_sha256: index_sha256?.toLowerCase() ?? null,
    reference: { sha256: reference.sha256.toLowerCase(), sequence_count, bases, assembly },
  }
}

export function parseReferenceReceipt(text: string): ReferenceReceipt | null {
  if (
    typeof text !== 'string' ||
    text.length > REFERENCE_RECEIPT_MAX_BYTES ||
    new TextEncoder().encode(text).length > REFERENCE_RECEIPT_MAX_BYTES
  )
    return null
  try {
    const result = validate(JSON.parse(text))
    // None of the allowed strings contain colons. Count all nine keys before
    // accepting JSON.parse's last-key-wins semantics and require three literal
    // integers so a rounded fraction cannot pass Number.isSafeInteger.
    if (!result || text.split(':').length !== 10 || text.match(/:\s*\d+\s*(?=[,}])/g)?.length !== 3)
      return null
    return result
  } catch {
    return null
  }
}

export function referenceReceiptText(job: Job): string | null {
  const pack = receipt(job)
  if (!pack || (pack.kind !== 'reads_cram' && job.result?.index_sha256 != null)) return null
  const data = validate({
    schema: 1,
    kind: pack.kind,
    sha256: pack.output,
    index_sha256: pack.index,
    reference: job.result?.reference,
  })
  return data ? JSON.stringify({ schema: 1, ...data }, null, 2) + '\n' : null
}
