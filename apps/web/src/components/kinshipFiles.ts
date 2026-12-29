// SPDX-License-Identifier: AGPL-3.0-only
import { api } from '../api/client'
import type { FileRecord, ReferenceRecord } from '../api/types'

export type Choice = { id: string; name: string }
export type AlignmentFormat = 'bam' | 'cram'

// Restrict enumeration to the selected input type. Keep only display names
// and local registration IDs, never paths, sample tags or sequence headers.
export async function registered<T extends AlignmentFormat | 'vcf_gz'>(format: T, signal?: AbortSignal) {
  const files: (Choice & { format: T })[] = []
  let seen = 0
  for (let page = 1; page <= 100; page++) {
    const batch = await api.get<{ items: FileRecord[]; total: number }>(
      '/api/v1/files?format=' + format + '&page_size=200&page=' + page, signal,
    )
    if (signal?.aborted) return []
    for (const f of batch.items) {
      if (f.format !== format || !f.exists || (format === 'vcf_gz' && (f.gvcf || !f.bgzf))) continue
      files.push({ id: f.id, name: f.display_name, format })
    }
    seen += batch.items.length
    if (!batch.items.length || seen >= batch.total) break
  }
  return files
}

export async function verifiedReferences(signal?: AbortSignal): Promise<Choice[]> {
  const refs = await api.get<ReferenceRecord[]>('/api/v1/references', signal)
  return refs.filter(r => r.validation_status === 'verified').map(({ id, name }) => ({ id, name }))
}
