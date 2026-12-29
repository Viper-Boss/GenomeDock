// SPDX-License-Identifier: AGPL-3.0-only
import { bytes } from '../../utils/format'
import { localReport } from './localReport'

export type Month = {
  month: number
  files: number
  bytes: number
  completed: number
  failed: number
  cancelled: number
  interrupted: number
}
export type Annual = {
  year: number
  excluded_files: number
  excluded_jobs: number
  current_year: number
  years: number[]
  generated_at: string
  months: Month[]
  formats: { format: string; count: number; bytes: number }[]
  tasks: { kind: string; count: number }[]
  verification: { hashed: number; alignments: number; passed: number; failed: number }
}
const formats = new Set(
  'bam cram sam vcf vcf_gz bcf fastq fastq_gz fasta fasta_gz bed gzip tar_gz tar zip bzip2 xz'.split(' '),
)
const kinds = new Set(
  'quickcheck index faidx pack_verify instrument_zip reads_zip reads_cram cram_to_bam bam_to_cram to_fastq bam_to_sam sam_to_bam realign vcf_normalize vcf_liftover vcf_stats vcf_filter vcf_bgzip flagstat stats coverage sha256 clinvar_update clinvar_annotate gencode_update gene_import clinvar_import reference_import extract tool_run tool_install'.split(
    ' ',
  ),
)
const count = (n: number) => Number.isSafeInteger(n) && n >= 0
const keys = ['files', 'bytes', 'completed', 'failed', 'cancelled', 'interrupted'] as const

// A partial or stale summary must never look like an empty workspace.
export function validateAnnual(a: Annual, year: number | null) {
  if (
    !a ||
    !count(a.excluded_files) ||
    !count(a.excluded_jobs) ||
    a.year !== (year ?? a.current_year) ||
    !Number.isInteger(a.year) ||
    a.year < 1 ||
    a.year > a.current_year ||
    !Array.isArray(a.years) ||
    !a.years.every((y) => Number.isInteger(y) && y > 0 && y <= a.current_year) ||
    !a.years.includes(a.year) ||
    !a.years.includes(a.current_year) ||
    !Array.isArray(a.months) ||
    a.months.length !== 12 ||
    !Array.isArray(a.formats) ||
    !Array.isArray(a.tasks) ||
    !a.verification
  )
    return false
  if (
    typeof a.generated_at !== 'string' ||
    !/^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d(?:\.\d+)?(?:Z|[+-]\d\d:\d\d)$/.test(a.generated_at)
  )
    return false
  const asOf = new Date(a.generated_at)
  if (asOf.getUTCFullYear() !== a.current_year) return false
  const cutoff = a.year === a.current_year ? asOf.getUTCMonth() + 1 : 12
  if (
    !a.months.every(
      (m, i) => m && m.month === i + 1 && keys.every((k) => count(m[k]) && (i < cutoff || m[k] === 0)),
    )
  )
    return false
  if (
    !a.formats.every((f) => f && typeof f.format === 'string' && count(f.count) && count(f.bytes)) ||
    !a.tasks.every((t) => t && typeof t.kind === 'string' && count(t.count))
  )
    return false
  const v = a.verification
  const files = a.months.reduce((n, m) => n + m.files, 0)
  return (
    [v.hashed, v.alignments, v.passed, v.failed].every(count) &&
    v.hashed <= files &&
    v.alignments <= files &&
    v.passed + v.failed <= v.alignments &&
    a.formats.reduce((n, f) => n + f.count, 0) === files &&
    a.formats.reduce((n, f) => n + f.bytes, 0) === a.months.reduce((n, m) => n + m.bytes, 0) &&
    a.tasks.reduce((n, f) => n + f.count, 0) === a.months.reduce((n, m) => n + m.completed, 0)
  )
}

export function summarize(a: Annual, en: boolean, t: (key: string) => string) {
  const l = (zh: string, english: string) => (en ? english : zh)
  const asOf = new Date(a.generated_at)
  const until = a.year === a.current_year ? asOf.getUTCMonth() + 1 : 12
  const sum = (key: (typeof keys)[number]) => a.months.reduce((n, m) => n + m[key], 0)
  const files = sum('files'),
    completed = sum('completed'),
    failed = sum('failed'),
    cancelled = sum('cancelled'),
    interrupted = sum('interrupted')
  const outcomes = completed + failed + cancelled + interrupted
  const v = a.verification
  const date = asOf.toISOString().slice(0, 16).replace('T', ' ') + ' UTC'
  const names = [
    l('文件', 'Files'),
    l('登记大小', 'Recorded size'),
    l('完成', 'Completed'),
    l('失败', 'Failed'),
    l('取消', 'Cancelled'),
    l('中断', 'Interrupted'),
  ]
  const months = a.months.map((m) => ({
    ...m,
    future: m.month > until,
    values: [m.files, bytes(m.bytes), m.completed, m.failed, m.cancelled, m.interrupted],
    label: en ? 'Jan Feb Mar Apr May Jun Jul Aug Sep Oct Nov Dec'.split(' ')[m.month - 1] : m.month + '月',
  }))
  const other = l('其他', 'Other')
  const categories = (isFile: boolean) => {
    const rows = new Map<string, { label: string; count: number; bytes: number }>()
    for (const item of isFile ? a.formats : a.tasks) {
      const label =
        'format' in item
          ? formats.has(item.format)
            ? item.format.replace('_gz', '.gz').toUpperCase()
            : other
          : kinds.has(item.kind)
            ? t('kinds.' + item.kind)
            : other
      const row = rows.get(label) ?? { label, count: 0, bytes: 0 }
      row.count += item.count
      if ('bytes' in item) row.bytes += item.bytes
      rows.set(label, row)
    }
    return [...rows.values()].sort((a, b) => b.count - a.count)
  }
  return {
    title: a.year + ' · ' + l('年度回顾', 'Year in review'),
    excluded:
      a.excluded_files || a.excluded_jobs
        ? l(
            '全库中有 ' +
              a.excluded_files +
              ' 条文件记录和 ' +
              a.excluded_jobs +
              ' 条任务因时间或元数据异常未计入，结果可能不完整。',
            'Workspace records omitted due to invalid timestamps or metadata include ' +
              a.excluded_files +
              ' files and ' +
              a.excluded_jobs +
              ' tasks. Totals may be incomplete.',
          )
        : '',
    date,
    scope: l(
      '汇总此本地工作区内所有样本的活动，不代表任何个人或单一样本。',
      'Activity across all samples in this local workspace. Counts cannot be attributed to one person or sample.',
    ),
    basis: l(
      '按 UTC 统计。文件按登记时间计，仅含仍在库的记录。任务按结束时间计，任务完成不代表检查通过。',
      'UTC dates. Files still registered are counted by registration time. Tasks are counted by finish time. Completion does not imply a passed check.',
    ),
    caution: l(
      '校验为这批文件的最新记录，可能在所选年份之后更新。已有 SHA-256 仅说明记录了摘要。',
      'Verification shows the latest records for these files, possibly updated after the selected year. A stored SHA-256 alone does not verify a match.',
    ),
    totals: [
      { label: l('在库文件', 'Retained files'), value: files },
      { label: names[1], value: bytes(sum('bytes')) },
      { label: l('完成任务', 'Completed tasks'), value: completed },
      { label: l('失败任务', 'Failed tasks'), value: failed },
    ],
    checks: [
      { label: l('有 SHA-256', 'SHA-256 on record'), value: v.hashed + ' / ' + files },
      { label: 'BAM / CRAM', value: v.alignments },
      { label: l('快速检查通过', 'Quickcheck passed'), value: v.passed },
      { label: l('快速检查未通过', 'Quickcheck failed'), value: v.failed },
      { label: l('无检查结论', 'No check result'), value: v.alignments - v.passed - v.failed },
    ],
    names,
    months,
    until,
    formats: categories(true),
    tasks: categories(false),
    empty: files + outcomes === 0,
    files,
    completed,
    cancelled,
    interrupted,
  }
}

export function annualHtml(s: ReturnType<typeof summarize>, en: boolean) {
  const l = (zh: string, english: string) => (en ? english : zh)
  const { add, body, finish } = localReport(
    s.title,
    en,
    'body{max-width:930px;margin:auto;padding:4%;font:14px/1.5 system-ui,sans-serif;color:#1d3552}header{border-top:4px solid #1767ae;color:#1767ae;padding-top:8px}h1,h2,p{margin:7px 0}h2{font-size:16px;break-after:avoid}table{border-collapse:collapse;width:100%;font-size:12px;text-align:left}th,td{padding:4px;border-bottom:1px solid #c7d7e7;overflow-wrap:anywhere}tr{break-inside:avoid}section{display:flex;flex-wrap:wrap;gap:12px;margin:10px 0}strong{display:block;color:#1767ae;font-size:17px}article{flex:auto;border:1px solid #cfdeed;border-radius:8px;padding:8px}small{color:#526377}@page{margin:13mm}@media print{body{padding:0}}',
  )
  add(body, 'header', 'GenomeDock · ' + s.date)
  add(body, 'h1', s.title)
  add(body, 'p', s.scope)
  if (s.excluded) add(body, 'p', s.excluded)
  add(body, 'small', s.basis)
  function cards(rows: typeof s.totals) {
    const parent = add(body, 'section')
    for (const row of rows) add(add(parent, 'article', row.label), 'strong', String(row.value))
  }
  function table(head: string[], rows: (string | number)[][]) {
    if (!rows.length) return
    const table = add(body, 'table'),
      tr = add(add(table, 'thead'), 'tr')
    for (const name of head) add(tr, 'th', name)
    const list = add(table, 'tbody')
    for (const row of rows) {
      const r = add(list, 'tr')
      for (const cell of row) add(r, 'td', String(cell))
    }
  }
  cards(s.totals)
  table(
    [l('月份', 'Month'), ...s.names],
    s.months.filter((m) => !m.future).map((m) => [m.label, ...m.values]),
  )
  if (s.files) {
    cards(s.checks)
    add(body, 'small', s.caution)
  }
  table(
    [l('文件类型', 'File type'), s.names[0], s.names[1]],
    s.formats.map((f) => [f.label, f.count, bytes(f.bytes)]),
  )
  table(
    [l('任务类别', 'Task category'), s.names[2]],
    s.tasks.map((t) => [t.label, t.count]),
  )
  return finish()
}
