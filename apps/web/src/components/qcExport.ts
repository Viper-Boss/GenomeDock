// SPDX-License-Identifier: AGPL-3.0-only
import type { summarize } from './genomeSummary'
type Summary = NonNullable<ReturnType<typeof summarize>>
export const bins = ['1–4', '5–9', '10–19', '20–29', '30–49', '≥50']
// Only controlled labels and formatted numeric fields cross the export boundary.
// The PDF embeds a small font subset. New Chinese wording must only use
// characters it contains, otherwise they are drawn as blanks (see the test).
export function report(s: Summary, en: boolean) {
  const l = (a: string, b: string) => (en ? b : a)
  const num = (v: number | null, suffix = '') =>
    v != null && Number.isFinite(v) ? v.toLocaleString('en-US', { maximumFractionDigits: 2 }) + suffix : '—'
  const version =
    typeof s.samtools === 'string' ? s.samtools.match(/^(?:samtools )?(\d{1,3}(?:\.\d{1,3}){1,3})\b/)?.[1] : null
  const stamp =
    s.finished && /^\d{4}-\d\d-\d\dT/.test(s.finished) && Number.isFinite(Date.parse(s.finished))
      ? new Date(s.finished).toISOString().replace('T', ' ').slice(0, 19) + ' UTC'
      : '—'
  const metrics = [
    [l('平均深度', 'Mean depth'), num(s.depth, '×')],
    [l('覆盖广度 ≥1×', 'Breadth ≥1×'), num(s.breadth_percent, '%')],
    [l('主比对率', 'Primary mapped'), num(s.mapped_percent, '%')],
    [l('重复标记率', 'Primary duplicates'), num(s.duplicate_percent, '%')],
    [l('主读段数', 'Primary reads'), num(s.primary)],
    [l('参考总长度', 'Reference bases'), num(s.bases)],
    [l('平均碱基质量', 'Mean base quality'), num(s.quality)],
    [l('平均读长', 'Mean read length'), num(s.length, ' bp')],
  ]
  const hist = s.histogram
  const peak = hist?.length === bins.length ? Math.max(1, ...hist) : 1
  return {
    lang: en ? 'en' : 'zh-CN',
    title: l('全基因组综合质控', 'Whole-genome quality report'),
    meta: 'samtools ' + (version ?? '—') + '   /   ' + stamp + '   /   ' + l('结构检查通过', 'Quickcheck passed'),
    metrics,
    distribution: l('已观测位点的深度分布', 'Depth at observed positions'),
    bars:
      hist?.length === bins.length
        ? bins.map((k, i) => ({
            label: k + '×',
            count: num(hist[i]),
            ratio: Number.isFinite(hist[i]) ? Math.max(0, hist[i] / peak) : 0,
          }))
        : [],
    notes: [
      s.same_reads
        ? l(
            '分布不计未覆盖位点。读段过滤规则同平均深度，均不计重复。',
            'Counts exclude uncovered bases and, like the mean depth, duplicate reads.',
          )
        : l(
            '分布不计未覆盖位点，可能含重复读段，不能对比平均深度。',
            'Counts exclude uncovered bases. This older result may include duplicates, unlike the mean depth.',
          ),
      l(
        '结构检查不能保证文件完整，平均深度不能说明每个位点都可靠。',
        'Quickcheck cannot prove integrity. Mean depth cannot establish reliability at each site.',
      ),
      l(
        '平均深度按参考全长计，含 N 段，含未覆盖位点。仅计已覆盖位点: ',
        'Mean depth is divided by the full reference length, N runs included. Over covered positions: ',
      ) + num(s.covered_depth, '×'),
      l(
        '序列按原报告顺序编号，缺失值以 — 表示。仅供研究，请谨慎分享。',
        'Sequences use report order. A dash marks unavailable data. Research only. Share with care.',
      ),
    ],
    sequences: l('序列覆盖', 'Sequence coverage') + '   /   ' + num(s.rows.length),
    head: [
      l('序号', 'No.'),
      l('长度', 'Length'),
      l('覆盖碱基', 'Covered bases'),
      l('平均深度', 'Depth'),
      l('覆盖广度', 'Breadth'),
    ],
    rows: s.rows
      .slice(0, 200)
      .map((r, i) => [
        String(i + 1),
        num(r.end),
        num(r.cov_bases),
        num(r.mean_depth, '×'),
        num(r.coverage_pct, '%'),
      ]),
    limit:
      s.rows.length > 200
        ? l('仅列前 200 条，完整明细请导出 JSON。', 'First 200 rows shown. Export JSON for the full list.')
        : '',
  }
}
export type Report = ReturnType<typeof report>
export function html(r: Report) {
  const esc = (v: string) => v.replaceAll('&', '&amp;').replaceAll('<', '&lt;').replaceAll('>', '&gt;')
  const row = (cells: string[], tag = 'td') =>
    '<tr>' + cells.map((c) => '<' + tag + '>' + esc(c) + '</' + tag + '>').join('') + '</tr>'
  return `<!doctype html><html lang="${r.lang}"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'; base-uri 'none'; form-action 'none'">
<title>GenomeDock · ${esc(r.title)}</title><style>
*{box-sizing:border-box}body{font:15px/1.55 system-ui,sans-serif;color:#172d49;margin:auto;padding:4%;max-width:980px;font-variant-numeric:tabular-nums}
header{border-top:5px solid #078477;padding-top:16px;color:#076d64;font-weight:700}h1{margin:8px 0 0}h2{margin:24px 0 8px;font-size:18px}p{margin:3px 0;color:#465974;font-size:13px}
section{display:grid;grid-template-columns:repeat(auto-fit,minmax(min(145px,100%),1fr));gap:8px;margin:22px 0}
article{background:#edf5fb;border-radius:10px;padding:12px;font-size:13px}strong{font-size:18px;display:block;overflow-wrap:anywhere}
div{display:grid;grid-template-columns:72px 1fr minmax(100px,auto);gap:10px;align-items:center;text-align:right;margin:6px 0}i{background:#e9eff5}b{display:block;height:9px;background:#078477}
table{width:100%;border-collapse:collapse;text-align:right;font-size:clamp(10px,2vw,14px);overflow-wrap:anywhere}td,th{padding:7px 2px;border-bottom:1px solid #dbe5ef}th{color:#076d64}tr,article,div{break-inside:avoid}h2{break-after:avoid}
@media(min-width:760px),print{section{grid-template-columns:repeat(4,1fr)}}@media print{body{padding:0;print-color-adjust:exact}}
</style></head><body><header>GenomeDock / WGS</header><h1>${esc(r.title)}</h1><p>${esc(r.meta)}</p>
<section>${r.metrics.map(([k, v]) => '<article>' + esc(k) + '<strong>' + esc(v) + '</strong></article>').join('')}</section>
<h2>${esc(r.distribution)}</h2>${r.bars.map((b) => '<div>' + esc(b.label) + '<i><b style="width:' + 100 * b.ratio + '%"></b></i>' + esc(b.count) + '</div>').join('') || '—'}
${r.notes.map((n) => '<p>' + esc(n) + '</p>').join('')}
<h2>${esc(r.sequences)}</h2><p>${esc(r.limit)}</p><table><thead>${row(r.head, 'th')}</thead><tbody>${r.rows.map((c) => row(c)).join('')}</tbody></table></body></html>`
}
