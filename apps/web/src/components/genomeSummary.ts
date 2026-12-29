// SPDX-License-Identifier: AGPL-3.0-only
import type { Job } from '../api/types'
import { observedCounts } from './qcCharts'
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
  if (!id || stats?.input_file_id !== id || flags?.input_file_id !== id || quick?.result?.passed !== true) return null
  if (
    realign
      ? realign.input_file_id !== quick.input_file_id || realign.result?.output_file_id !== id
      : quick.input_file_id !== id
  )
    return null
  const raw = coverage.result?.rows as Coverage[]
  if (!Array.isArray(raw) || !raw.length || !stats.result || !flags.result) return null
  const names = new Set<string>()
  const rows: Coverage[] = []
  let bases = 0
  for (const row of raw) {
    if (typeof row?.name !== 'string' || !row.name || names.has(row.name) ||
      !Number.isSafeInteger(row.end) || row.end <= 0 || !Number.isSafeInteger(bases + row.end) ||
      !Number.isSafeInteger(row.cov_bases) || row.cov_bases < 0 || row.cov_bases > row.end ||
      !Number.isFinite(row.mean_depth) || row.mean_depth < 0 || row.mean_depth > Number.MAX_SAFE_INTEGER) return null
    bases += row.end
    names.add(row.name)
    // Older records may not carry a display percentage. Use the actual counts.
    rows.push({ ...row, coverage_pct: row.cov_bases * 100 / row.end })
  }
  const count = (k: string) => {
    const a = flags.result['QC-passed reads']?.[k],
      b = flags.result['QC-failed reads']?.[k]
    return Number.isSafeInteger(a) && a >= 0 && Number.isSafeInteger(b) && b >= 0 &&
      Number.isSafeInteger(a + b) ? Number(a) + Number(b) : null
  }
  const primary = count('primary')
  const percent = (n: number | null) => (n === null || !primary || n > primary ? null : (n * 100) / primary)
  const value = (key: string): number | null =>
    Number.isFinite(stats.result[key]) && stats.result[key] >= 0 ? stats.result[key] : null
  const total = rows.reduce((n, r) => n + r.mean_depth * r.end, 0)
  const covered = rows.reduce((n, r) => n + r.cov_bases, 0)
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
    // Divided by the full length, including N runs and uncovered positions.
    depth: total / bases,
    covered_depth: covered ? total / covered : null,
    breadth_percent: (covered * 100) / bases,
    histogram: observedCounts(stats.result.depth_bins)?.counts ?? null,
    // Older results counted duplicate reads here, but not in the mean depth.
    same_reads: stats.result.depth_filter === '0x700',
  }
}
