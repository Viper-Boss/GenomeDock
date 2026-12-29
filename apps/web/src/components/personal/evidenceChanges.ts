// SPDX-License-Identifier: AGPL-3.0-only
export type Build = 'GRCh37' | 'GRCh38'
export type EvidenceLocus = {
  assembly: Build
  chr: string
  pos: number
  reference: string
  alt: string
}
export interface Snapshot {
  assembly: Build
  date: string
  sha256: string
}
export interface Evidence {
  variation_id: number
  classification: string | null
  review: string | null
  condition: string | null
  conflicts: string | null
  conflict: boolean
}
export const fields = ['classification', 'review', 'condition', 'conflicts'] as const
export type Field = (typeof fields)[number]

export function snapshots(items: Snapshot[], assembly: Build) {
  const byHash = new Map<string, Snapshot>()
  for (const item of items) {
    if (
      item.assembly !== assembly ||
      !/^[0-9a-f]{64}$/.test(item.sha256) ||
      !/^\d{4}-\d{2}-\d{2}$/.test(item.date)
    )
      continue
    byHash.set(item.sha256, item)
  }
  return Array.from(byHash.values()).sort(
    (a, b) => b.date.localeCompare(a.date) || a.sha256.localeCompare(b.sha256),
  )
}

// Mirrors the local exact lookup, without guessing an assembly or lifting a coordinate.
export function allele(locus: EvidenceLocus) {
  const { assembly, pos } = locus
  const chrom = locus.chr.trim()
  const reference = locus.reference.trim().toUpperCase(),
    alternate = locus.alt.trim().toUpperCase()
  if (
    !['GRCh37', 'GRCh38'].includes(assembly) ||
    !Number.isSafeInteger(pos) ||
    pos < 1 ||
    pos > 4294967295 ||
    !/^[A-Za-z0-9_.-]{1,128}$/.test(chrom) ||
    chrom === 'chr' ||
    !/^[ACGTN]{1,10000}$/.test(reference) ||
    !/^[ACGTN]{1,10000}$/.test(alternate) ||
    reference === alternate
  )
    return
  return { assembly, chrom, pos, reference, alternate }
}

function group(rows: Evidence[]) {
  if (!Array.isArray(rows) || rows.length > 50) throw Error('Invalid ClinVar result')
  const byId = new Map<number, Evidence[]>()
  for (const row of rows) {
    if (
      !row ||
      !Number.isSafeInteger(row.variation_id) ||
      row.variation_id <= 0 ||
      typeof row.conflict !== 'boolean' ||
      fields.some((key) => row[key] !== null && typeof row[key] !== 'string')
    )
      throw Error('Invalid ClinVar evidence')
    const group = byId.get(row.variation_id) ?? []
    group.push(row)
    byId.set(row.variation_id, group)
  }
  return byId
}

// A VCF may repeat a Variation ID. Compare bags of complete rows, never pair
// records by row order or flatten conflicting classifications to a consensus.
function signature(rows: Evidence[], keys: readonly Field[]) {
  return rows
    .map((row) =>
      JSON.stringify(keys.map((k) => (k === 'conflicts' ? [row.conflict, row.conflicts] : row[k]))),
    )
    .sort()
    .join('\n')
}
export function evidenceDiff(left: Evidence[], right: Evidence[]) {
  const a = group(left),
    b = group(right)
  return Array.from(new Set([...a.keys(), ...b.keys()]))
    .sort((x, y) => x - y)
    .map((id) => {
      const before = a.get(id) ?? [],
        after = b.get(id) ?? []
      const state: 'onlyA' | 'onlyB' | 'same' | 'changed' = !before.length
        ? 'onlyB'
        : !after.length
          ? 'onlyA'
          : signature(before, fields) === signature(after, fields)
            ? 'same'
            : 'changed'
      const changed =
        state === 'changed' && before.length === after.length
          ? fields.filter((k) => signature(before, [k]) !== signature(after, [k]))
          : []
      return { id, before, after, state, changed }
    })
}

// Keep the file schema independent of API extensions (e.g. paths or profile IDs).
export function reviewSnapshot(
  query: NonNullable<ReturnType<typeof allele>>,
  a: Snapshot,
  b: Snapshot,
  result: ReturnType<typeof evidenceDiff>,
) {
  const source = ({ date, sha256 }: Snapshot) => ({ date, sha256 })
  const entry = ({ variation_id, classification, review, condition, conflict, conflicts }: Evidence) => ({
    variation_id,
    classification,
    review,
    condition,
    conflict,
    conflicts,
  })
  const { assembly, chrom, pos, reference, alternate } = query
  return {
    schema: 'GenomeDock.ClinVarComparison',
    schema_version: 1,
    exported_at: new Date().toISOString(),
    query: { assembly, chrom, pos, reference, alternate },
    snapshots: { A: source(a), B: source(b) },
    comparison: result.map(({ id, state, changed, before, after }) => ({
      variation_id: id,
      state,
      changed_fields: changed,
      A: before.map(entry),
      B: after.map(entry),
    })),
    notes: {
      en: 'Research only. Exact 1-based position and alleles. Missing fields or matches indicate unknown evidence. Changes and conflicts cannot establish carrier status or a diagnosis.',
      zh: '仅供研究复核。按从 1 起的位置与等位序列精确匹配。缺失字段或未匹配表示证据未知。变化与冲突不能用于判断个人携带状态或诊断。',
    },
  }
}
