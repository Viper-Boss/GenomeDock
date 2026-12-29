// SPDX-License-Identifier: AGPL-3.0-only
import type { Dashboard, FileRecord, Job, WorkflowRecord } from '../../api/types'
import { bytes, num } from '../../utils/format'
import { summarize } from '../genomeSummary'
import { bins } from '../qcExport'

export type ResultKind = 'overview' | 'files' | 'jobs' | 'qc_report' | 'chart' | 'pdf'
export const validId = (s: unknown): s is string =>
  typeof s === 'string' && /^[a-zA-Z0-9][a-zA-Z0-9_-]{0,127}$/.test(s) && !(s in Object.prototype)
const count = (v: unknown): v is number => Number.isSafeInteger(v) && Number(v) >= 0
const measure = (v: unknown): v is number =>
  typeof v === 'number' && Number.isFinite(v) && v >= 0 && v <= Number.MAX_SAFE_INTEGER
const timestamp = (s: unknown) =>
  typeof s === 'string' && /^\d{4}-\d\d-\d\dT/.test(s) && Number.isFinite(Date.parse(s))
    ? new Date(s).toISOString()
    : null
const formats = new Set(
  'bam cram sam vcf vcf_gz bcf fastq fastq_gz fasta fasta_gz bed gzip tar_gz tar zip bzip2 xz'.split(' '),
)
const states = new Set(
  'created validating waiting_reference waiting_space queued running verifying completed cancel_requested cancelling cancelled failed interrupted'.split(
    ' ',
  ),
)
const identifier = (s: string) => /^[a-z][a-z0-9_]{0,31}$/.test(s) && !(s in Object.prototype)

// Retain only status, time, allowed numeric measurements and opaque local identifiers.
// Never keep job titles, commands, sample IDs, free-form errors or individual digests.
export function safeJob(j: Job) {
  if (!validId(j?.id) || !states.has(j.state)) throw Error()
  const r = j.state === 'completed' && !j.error_code && !j.error_message ? j.result : null
  let check: 'pass' | 'fail' | 'computed' | null = null
  if (j.kind === 'quickcheck') {
    if (r?.passed === true && (r.exit_code === undefined || r.exit_code === 0)) check = 'pass'
    if (r?.passed === false) check = 'fail'
  }
  if (j.kind === 'sha256' && typeof r?.sha256 === 'string' && /^[\da-f]{64}$/i.test(r.sha256))
    check = 'computed'
  return {
    id: j.id,
    kind: typeof j.kind === 'string' && identifier(j.kind) ? j.kind : null,
    state: j.state,
    date: timestamp(j.finished_at || j.created_at),
    check,
    progress:
      j.state !== 'completed' && measure(j.progress_value) && j.progress_value <= 1 ? j.progress_value : null,
    depth: j.kind === 'coverage' && measure(r?.mean_depth) ? Number(r.mean_depth) : null,
    primary: r?.scope === 'primary_chromosomes',
    size:
      ['reads_zip', 'instrument_zip', 'reads_cram'].includes(j.kind) && count(r?.bytes)
        ? Number(r.bytes)
        : null,
  }
}
export function safeFile(f: FileRecord) {
  if (!validId(f?.id) || !count(f.byte_size) || typeof f.exists !== 'boolean') throw Error()
  return {
    format: formats.has(f.format) ? f.format.replace('_gz', '.gz').toUpperCase() : null,
    size: bytes(f.byte_size),
    available: f.exists,
    date: timestamp(f.created_at),
  }
}
export function workspace(d: Dashboard) {
  const { file_count, registered_bytes, verified_references, completed_jobs, active_jobs, active_downloads } =
    d
  const values = [
    file_count,
    registered_bytes,
    verified_references,
    completed_jobs,
    active_jobs,
    active_downloads,
  ]
  if (!values.every(count)) throw Error()
  return { values, stamp: new Date().toISOString().slice(0, 19).replace('T', ' ') + ' UTC' }
}
export type Workspace = ReturnType<typeof workspace>
export function workspaceMetrics(data: Workspace, en: boolean) {
  const labels = en
    ? [
        'Registered files',
        'Recorded size',
        'Verified references',
        'Completed jobs',
        'Active jobs',
        'Active downloads',
      ]
    : ['已登记文件', '登记总大小', '已验证参考', '已完成任务', '活动任务', '活动下载']
  return data.values.map((v, i) => [labels[i], i === 1 ? bytes(v) : num(v)])
}

// Match the actual genome_qc template. Never infer a report by joining unrelated
// recent jobs, even if all of them refer to the same input.
export function runRecord(w: WorkflowRecord) {
  if (
    w?.template_id !== 'genome_qc' ||
    w.state !== 'completed' ||
    !validId(w.id) ||
    !validId(w.input_file_id) ||
    w.error_message ||
    !Array.isArray(w.steps)
  )
    return null
  const order = w.steps.map((s) => s?.tool_id).join('/')
  if (!/^quickcheck\/(?:index\/|realign\/)?flagstat\/stats\/coverage$/.test(order)) return null
  const ids = new Set<string>()
  const steps: { kind: string; id: string }[] = []
  for (const s of w.steps) {
    if (
      s.workflow_id !== w.id ||
      s.state !== 'completed' ||
      s.error_message ||
      !validId(s.job_id) ||
      ids.has(s.job_id)
    )
      return null
    ids.add(s.job_id)
    steps.push({ kind: s.tool_id, id: s.job_id })
  }
  return { id: w.id, fileId: w.input_file_id, finished: timestamp(w.finished_at), steps }
}
export type Run = NonNullable<ReturnType<typeof runRecord>>
export function resultSummary(run: Run, jobs: Job[]) {
  if (
    jobs.length !== run.steps.length ||
    !jobs.every(
      (j, i) =>
        j?.id === run.steps[i].id &&
        j.kind === run.steps[i].kind &&
        j.state === 'completed' &&
        !j.error_code &&
        !j.error_message &&
        validId(j.input_file_id),
    )
  )
    return null
  const first = jobs[0]
  if (first.input_file_id !== run.fileId || safeJob(first).check !== 'pass') return null
  if (jobs[1].kind === 'index' && jobs[1].input_file_id !== run.fileId) return null
  const raw = jobs[jobs.length - 1].result?.rows
  if (
    !Array.isArray(raw) ||
    !raw.length ||
    raw.some(
      (r) => !count(r?.end) || !r.end || !measure(r.mean_depth) || !count(r.cov_bases) || r.cov_bases > r.end,
    )
  )
    return null
  const s = summarize(jobs)
  if (!s || !count(s.bases) || !measure(s.depth)) return null
  const histogram = s.histogram
  if (
    !Array.isArray(histogram) ||
    histogram.length !== bins.length ||
    !histogram.every(count) ||
    !count(histogram.reduce((n, v) => n + v, 0))
  )
    s.histogram = null
  if (!count(s.primary)) s.primary = s.mapped_percent = s.duplicate_percent = null
  for (const key of ['mapped_percent', 'duplicate_percent', 'quality', 'length'] as const) {
    const v = s[key]
    if (!measure(v) || (key.endsWith('_percent') && v > 100)) s[key] = null
  }
  // Use ordinal numbers even for custom sequences. Derive percentages only
  // from the validated numerator/denominator, never from a display string.
  s.rows = s.rows.map((r, i) => ({
    name: String(i + 1),
    end: r.end,
    cov_bases: r.cov_bases,
    mean_depth: r.mean_depth,
    coverage_pct: (r.cov_bases * 100) / r.end,
  }))
  s.finished = timestamp(s.finished)
  s.samtools =
    typeof s.samtools === 'string'
      ? (s.samtools.match(/^(?:samtools )?(\d{1,3}(?:\.\d{1,3}){1,3})\b/)?.[1] ?? null)
      : null
  return s
}
export type Summary = NonNullable<ReturnType<typeof resultSummary>>
