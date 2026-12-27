// SPDX-License-Identifier: AGPL-3.0-only
import { evidenceDiff, type Snapshot, type Evidence, type EvidenceLocus } from './evidenceChanges'
import { localReport } from './localReport'
export const categories = ['all', 'changed', 'same', 'missing', 'skipped'] as const
export type Filter = (typeof categories)[number]
type Status = 'ok' | 'unverified' | 'not_called' | 'filtered' | 'unsupported' | 'too_many'
type Favorite = Omit<EvidenceLocus, 'assembly'> & { status: Status; before: Evidence[]; after: Evidence[] }
export type ResponseData = { assembly: string; from: string; to: string; rows: Favorite[] }
export const limit = 500
export const perPage = 12
export function conflictLabel(side: 'A' | 'B' | 'both', en: boolean) {
  if (side === 'both') return en ? 'Conflict in both' : '两版均标记冲突'
  return en ? 'Conflict in ' + side : side + ' 标记冲突'
}

export function review(data: ResponseData, a: Snapshot, b: Snapshot, expected: number) {
  if (
    a.assembly !== b.assembly ||
    a.sha256 === b.sha256 ||
    data.assembly !== a.assembly ||
    data.from !== a.sha256 ||
    data.to !== b.sha256 ||
    !Array.isArray(data.rows) ||
    data.rows.length !== expected ||
    expected < 1 ||
    expected > limit
  )
    throw Error('Inconsistent review')
  const seen = new Set<string>()
  const counts: Record<Filter, number> = { all: expected, changed: 0, same: 0, missing: 0, skipped: 0 }
  const rows = data.rows.map(({ chr, pos, reference, alt, status, before, after }, index) => {
    const key = JSON.stringify([chr, pos, reference, alt])
    if (
      typeof chr !== 'string' ||
      !/^[A-Za-z0-9][A-Za-z0-9_.-]{0,99}$/.test(chr) ||
      chr.toLowerCase() === 'all' ||
      !Number.isSafeInteger(pos) ||
      pos < 1 ||
      pos > 4294967295 ||
      typeof reference !== 'string' ||
      typeof alt !== 'string' ||
      !/^[ACGT]{1,100}$/.test(reference) ||
      !/^[ACGT]{1,100}$/.test(alt) ||
      reference === alt ||
      !['ok', 'unverified', 'not_called', 'filtered', 'unsupported', 'too_many'].includes(status) ||
      seen.has(key)
    )
      throw Error('Invalid favorite')
    seen.add(key)
    const diff = evidenceDiff(before, after)
    if (status !== 'ok' && diff.length) throw Error('Ambiguous evidence')
    const category: Exclude<Filter, 'all'> =
      status !== 'ok'
        ? 'skipped'
        : !diff.length
          ? 'missing'
          : diff.every((x) => x.state === 'same')
            ? 'same'
            : 'changed'
    counts[category]++
    const left = before.some((x) => x.conflict)
    const right = after.some((x) => x.conflict)
    const conflict: 'A' | 'B' | 'both' | undefined = left ? (right ? 'both' : 'A') : right ? 'B' : undefined
    return {
      index,
      chr,
      pos,
      reference,
      alt,
      status,
      category,
      diff,
      conflict,
    }
  })
  return { rows, counts }
}
export type Review = ReturnType<typeof review>
// Compare the entire reviewed batch, not just counts or the current page.
// Compare one row at a time to avoid duplicating a large report in memory.
export function unchanged(previous: Review, current: Review) {
  return (
    previous.rows.length === current.rows.length &&
    previous.rows.every((row, i) => JSON.stringify(row) === JSON.stringify(current.rows[i]))
  )
}

// Serialize an inert document. Only selected fields go into the report, never
// profile metadata, notes, file names, or untrusted free text from annotations.
export function printable(
  rows: Review['rows'],
  filter: Filter,
  first: Snapshot,
  second: Snapshot,
  en: boolean,
  titles: Record<Filter, string>,
  reason: Record<Status, string>,
  caveat: string,
) {
  const l = (zh: string, english: string) => (en ? english : zh)
  const title = l('收藏变异复查摘要', 'Favorite variant review')
  const { body, add, finish } = localReport(
    title,
    en,
    `
 body{color:#18314b;font:14px/1.55 system-ui,sans-serif;margin:auto;padding:4%;max-width:980px;overflow-wrap:anywhere}
 header{border-top:5px solid #2666b8;padding-top:16px;font-weight:bold;color:#246397}
 h1{margin:6px 0}p{margin:5px 0}small{display:block;color:#526377}
 section{display:flex;gap:10px;flex-wrap:wrap;margin:18px 0}
 article{flex:auto;padding:10px;border:1px solid #c9daea;border-radius:8px}
 strong{display:block;color:#245ca1;font-size:18px}
 table{width:100%;border-collapse:collapse;text-align:left;table-layout:fixed;font-size:13px}
 td,th{padding:8px 4px;border-bottom:1px solid #dce4ee;vertical-align:top}
 tr,section{break-inside:avoid}
 @page{margin:15mm} @media print{body{padding:0;font-size:11pt}table{font-size:10pt}}
 `,
  )
  add(
    body,
    'header',
    'GenomeDock · ClinVar · ' + first.assembly + ' · ' + new Date().toISOString().slice(0, 10) + ' UTC',
  )
  add(body, 'h1', title)
  add(body, 'p', l('含敏感位点，请妥善保管。', 'Sensitive loci. Keep this file private.'))
  add(body, 'p', caveat)
  for (const [index, s] of [first, second].entries())
    add(body, 'small', [index ? 'B' : 'A', s.date, 'SHA-256', s.sha256].join(' · '))
  const metrics = add(body, 'section')
  const totals = rows.reduce(
    (n, r) => {
      n.all++
      n[r.category]++
      return n
    },
    { all: 0, changed: 0, same: 0, missing: 0, skipped: 0 },
  )
  for (const key of filter === 'all' ? categories : [filter])
    add(add(metrics, 'article', titles[key]), 'strong', String(totals[key]))
  const table = add(body, 'table')
  const head = add(add(table, 'thead'), 'tr')
  for (const label of [
    l('位置与等位', 'Locus and allele'),
    l('结果', 'Result'),
    'A · ClinVar ID',
    'B · ClinVar ID',
  ])
    add(head, 'th', label)
  const list = add(table, 'tbody')
  for (const row of rows) {
    const tr = add(list, 'tr')
    add(tr, 'td', row.chr + ':' + row.pos + ' · ' + row.reference + ' → ' + row.alt)
    add(
      tr,
      'td',
      [titles[row.category], reason[row.status], row.conflict ? conflictLabel(row.conflict, en) : '']
        .filter(Boolean)
        .join(' · '),
    )
    for (const side of ['before', 'after'] as const)
      add(
        tr,
        'td',
        row.diff
          .filter((d) => d[side].length)
          .map((d) => d.id)
          .join(', ') || '—',
      )
  }
  add(
    body,
    'small',
    l(
      '— 表示未匹配或无法比较。编号相同也可能有字段变化，原始字段请在本地工作台复核。',
      '— means no match or comparison unavailable. Fields may change under the same ID. Check the original fields in the local workspace.',
    ),
  )
  return finish()
}
