// SPDX-License-Identifier: AGPL-3.0-only
import type { Job } from '../../api/types'

export type CheckKind = 'sha256' | 'quickcheck'
export type ArchiveKind = 'instrument_zip' | 'reads_cram' | 'reads_zip'
export type ActionKind = CheckKind | ArchiveKind

export function actionId(value: unknown): value is string {
  return (
    typeof value === 'string' &&
    /^[a-zA-Z0-9][a-zA-Z0-9_-]{0,127}$/.test(value) &&
    !(value in Object.prototype)
  )
}

// Public job records deliberately omit paths. Correlate by kind, ID and the
// check request key (archive requests are redacted by the local service).
export function actionReceipt(job: Job, kind: ActionKind, file: string | null, key: string) {
  if (!actionId(job?.id) || job.kind !== kind || job.input_file_id !== file) return false
  const submitted = job.params?.request
  if (kind === 'quickcheck' || kind === 'sha256')
    return submitted?.client_request_id === key && submitted.kind === kind && submitted.file_id === file
  return true
}
