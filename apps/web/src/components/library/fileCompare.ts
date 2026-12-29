// SPDX-License-Identifier: AGPL-3.0-only
import type { FileDetail, FileRecord } from '../../api/types'
import { bytes, num } from '../../utils/format'

export function validFileId(id: string) {
  return typeof id === 'string' && /^[a-zA-Z0-9][a-zA-Z0-9_-]{0,127}$/.test(id) && !(id in Object.prototype)
}

const alignment = ['cram', 'bam', 'sam']
const indexed = ['cram', 'bam', 'bcf', 'fasta']
const compressed = ['vcf_gz', 'fastq_gz', 'fasta_gz']
const formats = [...alignment, ...indexed, ...compressed, 'fastq', 'vcf', 'bed']

function digest(file: FileRecord) {
  return typeof file.sha256 === 'string' && /^[a-f0-9]{64}$/i.test(file.sha256) ? file.sha256.toLowerCase() : null
}

// Limit display to the exact dictionaries currently bundled by the service.
// A build guess, linked reference name or matching contig length is insufficient.
function dictionary({ versions }: FileDetail) {
  const exact = versions?.filter((entry) => entry.exact === true) ?? []
  if (exact.length !== 1) return null
  const entry = exact[0]
  if (!Number.isSafeInteger(entry.total) || entry.total <= 0 || entry.matched !== entry.total ||
      entry.unknown !== 0 || entry.conflicts !== 0) return null
  return ['GRCh37 · Broad assembly19 v0', 'GRCh38 · Broad assembly38 v0'].includes(entry.release) ? entry.release : null
}

function reference({ file, matches }: FileDetail): 'unlinked' | 'conflict' | 'unconfirmed' | 'verified' {
  if (!file.reference_id) return 'unlinked'
  const match = matches.filter((m) => m.file_id === file.id && m.reference_id === file.reference_id)
  if (match.length !== 1) return 'unconfirmed'
  const report = match[0].report
  if (report.status === 'mismatch' || report.conflicts > 0) return 'conflict'
  return report.status === 'exact' && report.md5_verified === true && report.conflicts === 0 &&
    report.missing === 0 && Number.isSafeInteger(report.total) && report.total > 0 && report.matched_md5 === report.total
      ? 'verified'
      : 'unconfirmed'
}

function depth(value: number | null) {
  return typeof value === 'number' && Number.isFinite(value) && value >= 0 ? value : null
}

export function available(file: FileRecord) {
  // The inventory also excludes registrations without a modification time.
  return file.exists === true && typeof file.mtime === 'string' && Number.isFinite(Date.parse(file.mtime))
}

// Retain only fields needed for display. Raw hashes, paths, read groups, job
// identifiers, header contents and arbitrary server strings stay out of the UI.
function project(detail: FileDetail) {
  const f = detail.file
  const isAlignment = alignment.includes(f.format)
  const coverage = f.stats_json?.coverage?.data
  const scope: unknown = coverage?.scope
  const canIndex = indexed.includes(f.format) || (['vcf_gz', 'fasta_gz'].includes(f.format) && f.bgzf === true)
  return {
    name: typeof f.display_name === 'string' && !/[\\/\u0000-\u001f\u007f\u202a-\u202e\u2066-\u2069]|[\da-f]{64}/i.test(f.display_name)
      ? f.display_name : '',
    size: f.byte_size,
    format: formats.includes(f.format)
      ? (f.gvcf && (f.format === 'vcf_gz' || f.format === 'vcf') ? 'g' : '') + f.format.replace('_gz', '.gz').toUpperCase()
      : null,
    mislabeled: f.extension_mismatch === true,
    hasDigest: digest(f) !== null,
    compression: compressed.includes(f.format) && typeof f.bgzf === 'boolean' ? f.bgzf ? 'BGZF' : 'gzip' : null,
    indexed: canIndex ? !!f.index_path || detail.index_candidates.length > 0 : null,
    isAlignment,
    reference: isAlignment ? reference(detail) : null,
    dictionary: isAlignment ? dictionary(detail) : null,
    check: isAlignment && (f.quickcheck_status === 'passed' || f.quickcheck_status === 'failed')
      ? f.quickcheck_status : null,
    measured: isAlignment ? depth(f.computed_depth) : null,
    scope: scope === 'all' || scope === 'primary_chromosomes' ? scope : null,
    bases: Number.isSafeInteger(coverage?.total_length) && coverage.total_length > 0
      ? Number(coverage.total_length) : null,
    declared: depth(f.declared_depth),
  }
}

type Side = ReturnType<typeof project>
export type Comparison = {
  status: 'match' | 'different' | 'unknown' | 'inconsistent' | 'disputed'
  bySize: boolean
  sameLink: boolean
  sides: [Side, Side]
}

export function compareFiles(a: FileDetail, b: FileDetail): Comparison | null {
  const left = a.file
  const right = b.file
  if (left.id === right.id) return null
  for (const { file, checksum_conflict } of [a, b]) {
    if (!validFileId(file.id) || !available(file) || !Number.isSafeInteger(file.byte_size) || file.byte_size < 0)
      return null
    if (checksum_conflict !== undefined && typeof checksum_conflict !== 'boolean') return null
  }
  const one = digest(left)
  const two = digest(right)
  const bySize = left.byte_size !== right.byte_size
  let status: Comparison['status']
  if (a.checksum_conflict || b.checksum_conflict) status = 'disputed'
  else if (one && two && one === two) status = bySize ? 'inconsistent' : 'match'
  else if (bySize || (one && two)) status = 'different'
  else status = 'unknown'
  return {
    status, bySize, sameLink: !!left.reference_id && left.reference_id === right.reference_id,
    sides: [project(a), project(b)],
  }
}

type Relation = 'same' | 'different' | 'unknown'
type Display = { text: string; detail?: string; warning?: boolean }
type Row = { key: string; label: string; relation: Relation; cells: [Display, Display] }

function relation(a: unknown, b: unknown): Relation {
  if (a === null || b === null) return 'unknown'
  return a === b ? 'same' : 'different'
}

export function comparisonRows(pair: Comparison, en: boolean, disputed = false): Row[] {
  const [a, b] = pair.sides
  const l = (zh: string, english: string) => en ? english : zh
  const unknown = l('未确认', 'Unconfirmed')
  const na = l('不适用', 'Not applicable')
  const rows: Row[] = []
  function add(key: string, label: string, relation: Relation, cell: (side: Side) => Display) {
    rows.push({ key, label, relation, cells: [cell(a), cell(b)] })
  }
  add('format', l('格式', 'Format'), relation(a.format, b.format), (f) => ({
    text: f.format ?? unknown,
  }))
  if (a.compression || b.compression) {
    add('compression', l('压缩方式', 'Compression'), relation(a.compression, b.compression), (f) => ({
      text: f.compression ?? na,
    }))
  }
  if (a.mislabeled || b.mislabeled) {
    add('extension', l('扩展名检查', 'Extension check'), relation(a.mislabeled, b.mislabeled), (f) => ({
      text: f.mislabeled ? l('与格式不符', 'Mismatch') : l('未发现冲突', 'No conflict detected'),
      warning: f.mislabeled,
    }))
  }
  add('size', l('文件大小', 'Size'), relation(a.size, b.size), (f) => ({
    text: bytes(f.size), detail: f.size >= 1024 ? num(f.size) + ' B' : undefined,
  }))
  const needsRecheck = disputed || pair.status === 'disputed' || pair.status === 'inconsistent'
  const digestRelation = needsRecheck || !a.hasDigest || !b.hasDigest ? 'unknown'
    : pair.status === 'different' ? 'different' : 'same'
  add('digest', 'SHA-256', digestRelation, (f) => ({
    text: needsRecheck ? l('待复核', 'Needs recheck') : f.hasDigest ? l('已记录', 'Recorded') : l('缺少完整摘要', 'No valid digest'),
    warning: needsRecheck,
  }))
  if (a.indexed !== null || b.indexed !== null) {
    add('index', l('本地索引', 'Local index'), relation(a.indexed, b.indexed), (f) => ({
      text: f.indexed === null ? na : f.indexed ? l('已发现', 'Detected') : l('未发现', 'Not detected'),
    }))
  }
  if (a.isAlignment || b.isAlignment) {
    add('check', l('结构快检', 'Quick check'), relation(a.check, b.check), (f) => ({
      text: !f.isAlignment ? na : f.check === 'passed' ? l('通过', 'Passed')
        : f.check === 'failed' ? l('未通过', 'Failed') : l('无结果', 'No result'),
      warning: f.check === 'failed',
    }))
    const verified = a.reference === 'verified' && b.reference === 'verified'
    const refs = {
      unlinked: l('未关联', 'Unlinked'),
      conflict: l('存在冲突', 'Conflict'),
      unconfirmed: l('已关联，M5 未确认', 'Linked, M5 unconfirmed'),
      verified: l('逐序列 M5 匹配', 'All sequence M5s match'),
    }
    const link: Relation = !verified ? 'unknown' : pair.sameLink ? 'same' : 'different'
    add('reference', l('关联参考', 'Linked reference'), link, (f) => ({
      text: f.reference ? refs[f.reference] : na, warning: f.reference === 'conflict',
      detail: verified && !pair.sameLink ? l('关联记录不同', 'Different records') : undefined,
    }))
    add('dictionary', l('离线版本字典', 'Offline dictionary'), relation(a.dictionary, b.dictionary), (f) => ({
      text: f.isAlignment ? f.dictionary ?? unknown : na,
    }))
    // Even two mean depths with the same numeric value can refer to different
    // subsets. Don't flag a difference or equality if their scopes are unclear.
    const comparable = !!a.scope && a.scope === b.scope && !!a.bases && a.bases === b.bases &&
      !!a.dictionary && a.dictionary === b.dictionary
    // Show extra digits only if rounding would hide a difference.
    const display = (n: number) => String(Number(n.toPrecision(4)))
    const precise = a.measured !== null && b.measured !== null && a.measured !== b.measured &&
      display(a.measured) === display(b.measured)
    add('measured', l('实测平均深度', 'Measured mean depth'), comparable ? relation(a.measured, b.measured) : 'unknown', (f) => ({
      text: f.measured === null ? f.isAlignment ? l('无结果', 'No result') : na
        : (precise ? String(f.measured) : display(f.measured)) + '×',
      detail: f.measured === null ? undefined : f.scope === 'all' ? l('全部序列', 'All sequences')
        : f.scope === 'primary_chromosomes' ? l('主染色体', 'Primary chromosomes') : l('范围未知', 'Scope unknown'),
    }))
  }
  if (a.isAlignment || b.isAlignment || a.declared !== null || b.declared !== null) {
    add('declared', l('文件名标称深度', 'Depth in filename'), relation(a.declared, b.declared), (f) => ({
      text: f.declared === null ? l('未标明', 'Unspecified') : f.declared + '×',
    }))
  }
  return rows
}
