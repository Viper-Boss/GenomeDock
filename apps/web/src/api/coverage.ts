// SPDX-License-Identifier: AGPL-3.0-only
import { request } from './client'

export type AlignmentChoice = {
  id: string
  display_name: string
  byte_size: number
  created_at: string
  reference_id: string | null
}
export type ReferenceChoice = { id: string; name: string; created_at: string }
export type Contigs = {
  sample_scope: 'single' | 'unknown' | 'multiple'
  sequences: { name: string; length: number }[]
}

export function coverageOptions(signal: AbortSignal) {
  return request<{ files: AlignmentChoice[]; references: ReferenceChoice[] }>(
    'GET',
    '/api/v1/genome/coverage-options',
    undefined,
    signal,
  )
}

export function coverageContigs(id: string, signal: AbortSignal) {
  return request<Contigs>(
    'GET',
    '/api/v1/files/' + encodeURIComponent(id) + '/coverage-contigs',
    undefined,
    signal,
  )
}
