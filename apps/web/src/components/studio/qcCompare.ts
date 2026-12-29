// SPDX-License-Identifier: AGPL-3.0-only
import type { Job, WorkflowRecord } from '../../api/types'
import { summarize } from '../genomeSummary'
import { primaryRows, type Row } from './atlas'

export type Metric = 'depth' | 'breadth'
export interface QC {
  rows: Row[]
  fileId: string
  expected?: string
  tool?: string
}

export async function readQC(
  wf: WorkflowRecord,
  get: <T>(path: string) => Promise<T>,
): Promise<QC | undefined> {
  if (wf.state !== 'completed' || wf.template_id !== 'genome_qc') return
  const jobs = await Promise.all(
    wf.steps.flatMap((s) => (s.job_id ? [get<Job>('jobs/' + encodeURIComponent(s.job_id))] : [])),
  )
  const coverageJobs = jobs.filter((j) => j.kind === 'coverage' && j.state === 'completed')
  if (coverageJobs.length !== 1 || !Array.isArray(coverageJobs[0].result?.rows)) return
  const report = summarize(jobs)
  const [coverage] = coverageJobs
  const fileId = coverage?.input_file_id
  const input = jobs.find((j) => j.kind === 'quickcheck' && j.state === 'completed')?.input_file_id
  if (!report || !fileId || (wf.input_file_id && input !== wf.input_file_id)) return
  const rows = primaryRows(report.rows)
  if (!rows.length) return
  const target = jobs.find((j) => j.kind === 'realign' && j.state === 'completed')?.params
    ?.target_reference_id
  const ref = coverage.params?.reference_id
  if (target && ref && ref !== target) return
  return { rows, fileId, expected: target || ref, tool: report.samtools ?? undefined }
}

export interface Pair {
  id: string
  length: number
  a: number | null
  b: number | null
  delta: number | null
}

// The caller requires both exact file matches to point to one reference.
// Align by exact sequence names and length. Never pad an absent row with zero.
export function compare(current: Row[], baseline: Row[], metric: Metric) {
  const other = new Map(baseline.map((r) => [r.id, r]))
  if (other.size !== baseline.length || new Set(current.map((r) => r.id)).size !== current.length) return
  const pairs: Pair[] = []
  let bases = 0,
    wa = 0,
    wb = 0
  for (const r of current) {
    const old = other.get(r.id)
    if (old && r.length !== old.length) return
    const a = r[metric],
      b = old?.[metric] ?? null
    const delta = a === null || b === null ? null : a - b
    if (a !== null && b !== null) {
      bases += r.length
      wa += a * r.length
      wb += b * r.length
    }
    pairs.push({ id: r.id, length: r.length, a, b, delta })
    other.delete(r.id)
  }
  for (const r of other.values())
    pairs.push({ id: r.id, length: r.length, a: null, b: r[metric], delta: null })
  // A baseline-only chromosome still belongs in its biological display order.
  const order = (id: string) => {
    const label = id.replace(/^chr/, '')
    return label === 'X' ? 23 : label === 'Y' ? 24 : Number(label)
  }
  pairs.sort((a, b) => order(a.id) - order(b.id))
  const comparable = pairs.filter((p) => p.delta !== null)
  if (!bases) return
  return {
    pairs,
    count: comparable.length,
    a: wa / bases,
    b: wb / bases,
    delta: (wa - wb) / bases,
    max: Math.max(...comparable.map((p) => Math.abs(p.delta!))),
  }
}

export function comparisonCSV(pairs: Pair[], metric: Metric) {
  const name = metric === 'depth' ? 'depth_x' : 'breadth_pct'
  const header = [
    'chromosome',
    'length_bp',
    'current_' + name,
    'baseline_' + name,
    metric === 'depth' ? 'delta_x' : 'delta_percentage_points',
  ]
  const lines = [header.join(',')]
  for (const p of pairs) {
    if (
      !/^(?:chr)?(?:[1-9]|1[0-9]|2[0-2]|X|Y)$/.test(p.id) ||
      !Number.isSafeInteger(p.length) ||
      p.length <= 0
    )
      throw Error('Invalid chromosome')
    const values = [p.a, p.b, p.delta].map((n) => {
      if (n === null) return ''
      if (!Number.isFinite(n)) throw Error('Invalid measurement')
      return String(Number(n.toFixed(6)))
    })
    lines.push([p.id, p.length, ...values].join(','))
  }
  return lines.join('\r\n') + '\r\n'
}
