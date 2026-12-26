// SPDX-License-Identifier: AGPL-3.0-only
import type { Job } from '../api/types'
export interface Coverage {
  name: string
  end: number
  mean_depth: number
  cov_bases: number
  coverage_pct: number
}

export function summarize(jobs: Job[]) {
  const complete = (kind: string) => jobs.find((j) => j.kind === kind && j.state === 'completed')
  const coverage = complete('coverage'),
    flags = complete('flagstat'),
    stats = complete('stats')
  const id = coverage?.input_file_id
  const quick = complete('quickcheck'),
    realign = complete('realign')
  if (!id || stats?.input_file_id !== id || flags?.input_file_id !== id || !quick?.result?.passed) return null
  if (
    realign
      ? realign.input_file_id !== quick.input_file_id || realign.result?.output_file_id !== id
      : quick.input_file_id !== id
  )
    return null
  const rows = coverage.result?.rows as Coverage[]
  if (!rows?.length || !stats.result || !flags.result) return null
  const count = (k: string) => {
    const a = flags.result['QC-passed reads']?.[k],
      b = flags.result['QC-failed reads']?.[k]
    return Number.isSafeInteger(a) && Number.isSafeInteger(b) ? Number(a) + Number(b) : null
  }
  const primary = count('primary')
  const percent = (n: number | null) => (n === null || !primary ? null : (n * 100) / primary)
  const bases = rows.reduce((n, r) => n + r.end, 0)
  if (!bases) return null
  const value = (key: string): number | null => (Number.isFinite(stats.result[key]) ? stats.result[key] : null)
  return {
    schema: 'genomedock-wgs-v1',
    samtools: coverage.tool_versions?.samtools?.version ?? null,
    finished: coverage.finished_at,
    quickcheck: true,
    primary,
    rows,
    bases,
    mapped_percent: percent(count('primary mapped')),
    duplicate_percent: percent(count('primary duplicates')),
    quality: value('average quality'),
    length: value('average length'),
    depth: rows.reduce((n, r) => n + r.mean_depth * r.end, 0) / bases,
    breadth_percent: (rows.reduce((n, r) => n + r.cov_bases, 0) * 100) / bases,
    histogram: stats.result.depth_bins as number[] | null,
  }
}
