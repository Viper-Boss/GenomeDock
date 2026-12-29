// SPDX-License-Identifier: AGPL-3.0-only
import { isManifestIssue, type ManifestReason, type ManifestReport } from './deliveryManifest'
import { manifestReasons, type DeliveryRow } from './deliveryReview'
import { localReport } from './localReport'

const states = ['match', 'mismatch', 'pending', 'review'] as const
type State = (typeof states)[number]
type Reason = ManifestReason | 'missing' | 'manual' | 'unlisted' | 'invalidEntry'
interface Entry {
  number: number
  state: State
  reason: Reason
  line?: number
}
export interface DeliverySummary {
  entries: Entry[]
  counts: Record<State, number>
  issues: Map<ManifestReason, number[]>
  flagged: number
}

// Keep free text, hashes, file metadata, IDs and tasks outside the printable
// projection. A matched manifest entry supplies a value, not a measurement.
export function deliverySummary(rows: readonly DeliveryRow[], manifest: ManifestReport): DeliverySummary {
  const counts = { match: 0, mismatch: 0, pending: 0, review: 0 }
  const issues = new Map<ManifestReason, number[]>()
  let flagged = 0
  // Each physical line counts once even if it maps to multiple selections.
  for (const { reason, line } of manifest.rows) {
    if (!isManifestIssue(reason)) continue
    const group = issues.get(reason) ?? []
    group.push(line)
    issues.set(reason, group)
    flagged++
  }
  const entries = rows.map(({ status, decision, number }): Entry => {
    const state =
      !decision.blocked && (status === 'match' || status === 'mismatch' || status === 'pending')
        ? status
        : 'review'
    counts[state]++
    let reason: Reason = decision.reason
    if (reason === 'missing') {
      if (status === 'invalid') reason = 'invalidEntry'
      else if (state !== 'review') reason = manifest.rows.length ? 'unlisted' : 'manual'
    }
    // Display a line only for a single, attributable input. Other line numbers
    // belong to the separate issue list, not to a guessed file association.
    const line = decision.lines.length === 1 && !decision.blocked ? decision.lines[0] : undefined
    return { number, state, reason, line }
  })
  return { entries, counts, issues, flagged }
}

export function deliveryLabels(summary: DeliverySummary, en: boolean) {
  const l = (zh: string, english: string) => (en ? english : zh)
  const status = {
    match: l('一致', 'Matched'),
    mismatch: l('不一致', 'Mismatch'),
    pending: l('待核对', 'Pending'),
    review: l('需补充', 'Needs review'),
  }
  const source = {
    ...manifestReasons(l),
    manual_match: l('清单与手填值相同', 'List and manual entry agree'),
    manual: l('手动填写', 'Manual entry'),
    unlisted: l('手动填写，清单未列出', 'Manual entry, not listed'),
    invalidEntry: l('手填值格式无效', 'Invalid manual entry'),
    missing: l('未提供校验值', 'No checksum supplied'),
  }
  const { counts, flagged } = summary
  const warning = counts.mismatch > 0 || counts.pending > 0 || counts.review > 0 || flagged > 0
  const advice = counts.mismatch
    ? l(
        '有文件与提供值不一致。请保留原件，核对交付范围和清单来源。',
        'A checksum differs. Keep the originals and review the delivery and source of the list.',
      )
    : warning
      ? l('还有文件或清单行待核对，请先处理这些项目。', 'Some files or list entries still need review.')
      : l(
          '所选文件的实测摘要与本页提供值一致。',
          'Checksums for the selected files matched the supplied values.',
        )
  return { status, source, warning, advice, title: l('交付核对单', 'Delivery check summary') }
}

export function deliveryHtml(summary: DeliverySummary, en: boolean) {
  const l = (zh: string, english: string) => (en ? english : zh)
  const { status, source, warning, advice, title } = deliveryLabels(summary, en)
  const { body, add, finish } = localReport(
    title,
    en,
    `
    body{font:15px/1.55 system-ui,sans-serif;color:#172f48;max-width:920px;margin:auto;padding:4%;overflow-wrap:anywhere;font-variant-numeric:tabular-nums}
    header{border-top:5px solid #147d82;padding-top:16px;display:flex;justify-content:space-between;flex-wrap:wrap;gap:6px;color:#136968;font-weight:700}
    small,footer{font-size:13px;font-weight:400;color:#466079}
    h1{font-size:1.7em;margin:10px 0 4px}h2{font-size:1.12em;margin:1.35em 0 .2em}p{margin:6px 0}
    section{display:grid;gap:10px;grid-template-columns:repeat(4,1fr);margin:18px 0}
    article{border:1px solid #cbdae8;padding:10px 14px;border-radius:12px;font-size:14px}
    strong{font-size:1.55em;display:block;line-height:1.3}
    .match{color:#106b5d}.mismatch{color:#af3236}.review{color:#865408}.pending{color:#205eae}
    table{border-collapse:collapse;text-align:left;width:100%;font-size:14px}
    thead{background:#f0f6fa}td,th{border-bottom:1px solid #d7e1ea;padding:9px 8px;vertical-align:top}
    td:nth-child(2){font-weight:600}tr,section,article{break-inside:avoid}h2{break-after:avoid}
    footer{border-top:1px solid #ccdce8;margin-top:24px;padding-top:12px}
    @media screen and (max-width:540px){section{grid-template-columns:repeat(2,1fr)}td,th{padding:8px 3px}table{font-size:13px}}
    @page{margin:15mm}@media print{body{padding:0;font-size:11pt}table{font-size:10pt}td,th{padding:6px}}
  `,
  )
  const head = add(body, 'header', 'GenomeDock · SHA-256')
  add(
    head,
    'small',
    l('生成于 ', 'Generated ') + new Date().toISOString().replace('T', ' ').slice(0, 19) + ' UTC',
  )
  add(body, 'h1', title)
  add(body, 'p', advice).className = warning ? 'review' : 'match'
  const metrics = add(body, 'section')
  for (const key of states) {
    const card = add(metrics, 'article', status[key])
    add(card, 'strong', String(summary.counts[key])).className = key
  }
  add(body, 'h2', l('本次所选文件', 'Selected files') + ' · ' + summary.entries.length)
  add(
    body,
    'p',
    l(
      '编号对应本页文件编号，行号对应清单原文。仅统计本页实际完成的摘要比较。',
      'Numbers refer to this view and lines to the supplied list. Only comparisons completed in this view count.',
    ),
  )
  const table = add(body, 'table')
  const labels = add(add(table, 'thead'), 'tr')
  for (const label of [
    l('编号', 'No.'),
    l('结果', 'Result'),
    l('提供值来源或问题', 'Source or issue'),
    l('清单行', 'Line'),
  ])
    add(labels, 'th', label).setAttribute('scope', 'col')
  const rows = add(table, 'tbody')
  for (const row of summary.entries) {
    const tr = add(rows, 'tr')
    add(tr, 'th', '#' + row.number).setAttribute('scope', 'row')
    add(tr, 'td', status[row.state]).className = row.state
    add(tr, 'td', source[row.reason])
    add(tr, 'td', row.line === undefined ? '—' : String(row.line))
  }
  if (summary.flagged) {
    add(body, 'h2', l('待复核的清单行', 'List entries needing review') + ' · ' + summary.flagged)
    for (const [reason, lines] of summary.issues)
      add(body, 'p', source[reason] + ' · ' + l('行号 ', 'Lines ') + lines.join(', '))
  }
  const footer = add(body, 'footer')
  add(
    footer,
    'p',
    l(
      '仅记录本页实测值与当前提供值的比较。导出前复核了已比较文件的登记，未重新读取全文。文件变化后请重新计算。',
      'This snapshot compares measurements from this view with the current supplied values. File records were rechecked for compared files without hashing again. Repeat the checks after changes.',
    ),
  )
  add(
    footer,
    'p',
    l(
      '不证明交付完整性、清单来源、样本身份或数据质量。请妥善保管，打印时关闭页眉页脚以免显示本机路径。',
      'This does not establish delivery completeness, list authenticity, sample identity or data quality. Keep private and turn off print headers and footers to avoid exposing local paths.',
    ),
  )
  return finish()
}
