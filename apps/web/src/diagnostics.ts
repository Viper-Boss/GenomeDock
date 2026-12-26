// SPDX-License-Identifier: AGPL-3.0-only
import type { Job } from './api/types'

// Jobs may predate log redaction. Never serialize free text, commands or inputs.
export function diagnostics(job: Job, version?: string) {
  const error = /^[A-Z][A-Z0-9_]{0,63}$/.test(job.error_code ?? '') ? job.error_code : null
  return JSON.stringify({ kind: job.kind, state: job.state, error, version }, null, 2)
}
