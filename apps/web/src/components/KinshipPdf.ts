// SPDX-License-Identifier: AGPL-3.0-only
import { PDFDocument } from 'pdf-lib'
import type { Summary } from './KinshipReport'

// Rasterize with local system fonts to cover Chinese without any font download.
export async function pdf(r: Summary) {
  const canvas = document.createElement('canvas')
  canvas.width = 595 * 3
  canvas.height = 842 * 3
  const ctx = canvas.getContext('2d')
  if (!ctx) throw new Error('Canvas unavailable')
  ctx.scale(3, 3)
  const ink = '#172c44',
    muted = '#485f78',
    accent = '#105e81',
    pale = '#edf4fa'
  function rect(x: number, y: number, w: number, h: number, c: string) {
    ctx!.fillStyle = c
    ctx!.fillRect(x, y, w, h)
  }
  function text(value: string, x: number, y: number, size = 11, c = ink, w = 515, bold = false) {
    ctx!.fillStyle = c
    ctx!.font = (bold ? '600 ' : '') + size + 'px system-ui, "Microsoft YaHei", sans-serif'
    ctx!.fillText(value, x, y, w)
  }
  function paragraphs(notes: string[], y: number) {
    // Measure before drawing. System font metrics vary across Windows and NAS browsers.
    for (const size of [11, 10.5, 10, 9.5, 9]) {
      ctx!.font = size + 'px system-ui, "Microsoft YaHei", sans-serif'
      const lines = notes.map((value) => {
        const group: string[] = []
        let line = ''
        for (const word of value.match(/[A-Za-z0-9]+|./gu) ?? []) {
          if (ctx!.measureText(line + word).width > 511) {
            group.push(line)
            line = ''
          }
          line += word
        }
        group.push(line)
        return group
      })
      const height = size + 4
      if (y + lines.flat().length * height + 5 * (notes.length - 1) > 791) continue
      lines.forEach((group, i) => {
        for (const line of group) {
          text(line, 40, y, size, notes[i] === r.limits ? ink : muted)
          y += height
        }
        y += 5
      })
      return
    }
    throw new Error('Report text exceeds page')
  }
  const doc = await PDFDocument.create()
  doc.setTitle('GenomeDock · ' + r.title)
  doc.setCreator('GenomeDock')
  function start() {
    rect(0, 0, 595, 842, 'white')
    rect(40, 30, 515, 3, accent)
    text('GenomeDock   /   IBS', 40, 56, 12, accent, 180, true)
    text(r.date, 390, 56, 10, muted, 165)
    text(r.title, 40, 93, 22, ink, 515, true)
    text(r.assembly + '    /    ' + r.scope, 40, 117, 11, muted)
  }
  // An aggregate-only chip report has no chromosome table or model.
  const singlePage = !r.model && !r.linkage && !r.joint && !r.cols.length && !r.chromRows.length
  const pages = singlePage ? 1 : r.joint?.sensitivity ? 4 : r.linkage || r.joint ? 3 : 2
  async function save() {
    return new Blob([new Uint8Array(await doc.save())], { type: 'application/pdf' })
  }
  async function finish(page: number) {
    rect(40, 791, 515, 1, pale)
    text('GenomeDock   /   IBS   ·   ' + page + ' / ' + pages, 40, 812, 9, muted)
    const img = await doc.embedPng(canvas.toDataURL('image/png'))
    doc.addPage([595, 842]).drawImage(img, { x: 0, y: 0, width: 595, height: 842 })
  }
  // One line each, up to two. Keep them clear of the boxes above and below.
  function warn(value: string, y: number) {
    const lines = value.split('\n')
    lines.forEach((line, i) =>
      text(line, 40, lines.length > 1 ? y - 5 + i * 13 : y, lines.length > 1 ? 10 : 11, '#904200'),
    )
  }
  start()
  text('A + B', 40, 142, 10, accent)
  r.counts.forEach(([label, n], i) => {
    const x = 40 + i * 130
    rect(x, 149, 125, 60, pale)
    text(label, x + 9, 169, 9, muted, 107)
    text(n, x + 9, 195, 17, ink, 107, true)
  })
  if (r.warning) warn(r.warning, 227)
  if (r.trioCounts.length) {
    text('A + B + C', 40, 253, 10, accent)
    r.trioCounts.forEach(([label, n], i) => {
      const x = 40 + i * 130
      rect(x, 259, 125, 60, pale)
      text(label, x + 9, 279, 9, muted, 107)
      text(n, x + 9, 305, 17, ink, 107, true)
    })
    if (r.trioWarning) text(r.trioWarning, 40, 337, 11, '#904200')
  }
  const top = r.trioCounts.length ? 355 : 245
  const rowHeight = r.filtering ? 22 : 26
  rect(40, top, 515, rowHeight, pale)
  ;[r.labels, ...r.rows].forEach((row, i) => {
    row.forEach((v, j) =>
      text(v, [50, 265, 362, 459][j], top + 15 + i * rowHeight, 11, i ? ink : accent, j ? 87 : 209, !i),
    )
    rect(40, top + rowHeight - 1 + i * rowHeight, 515, 1, pale)
  })
  let next = top + rowHeight * (1 + r.rows.length) + 22
  if (r.filtering) {
    const lines = [r.filtering.title, ...r.filtering.lines, r.filtering.hint].filter(Boolean)
    rect(40, next - 13, 515, lines.length * 13 + 5, pale)
    lines.forEach((line, i) => text(line, 48, next + 13 * i, 10, i ? ink : accent, 499, !i))
    next += lines.length * 13 + 15
  }
  const firstPageNotes = r.trioCounts.length ? 1 : 3
  paragraphs([r.limits, r.method, ...(singlePage ? r.notes : r.notes.slice(0, firstPageNotes))], next)
  await finish(1)
  if (singlePage) return save()
  start()
  let y = 136
  // A chromosome may have just one marker. Omit chromosome rows for
  // every panel so the PDF never discloses an individual marker result.
  for (const row of r.model ? [] : [r.cols, ...r.chromRows]) {
    const width = 515 / row.length
    if (row === r.cols) rect(40, y, 515, 18, pale)
    row.forEach((s, i) =>
      text(s, 44 + i * width, y + 12, 9.5, row === r.cols ? accent : ink, width - 8, row === r.cols),
    )
    y += 18
    rect(40, y, 515, 1, pale)
  }
  if (r.model) {
    const m = r.model
    text(m.title, 40, 161, 16, accent, 515, true)
    text(m.coverage, 40, 186, 12, muted)
    text(m.badge, 40, 212, 11, '#904200')
    m.metrics.forEach(([name, value], i) => {
      const x = 40 + i * 257
      rect(x, 232, 250, 60, pale)
      text(name, x + 10, 253, 10, muted)
      text(value, x + 10, 278, 18, ink, 230, true)
    })
    const top = m.metrics.length ? 321 : 247
    text('Panel SHA-256   ' + m.sha256, 40, top, 10, muted)
    if (m.subsetSha) text('GD22 SHA-256   ' + m.subsetSha, 40, top + 19, 10, muted)
    paragraphs(
      [...m.notes, ...r.notes.slice(firstPageNotes).filter((note) => note !== m.notes[5])],
      top + (m.subsetSha ? 55 : 36),
    )
  } else {
    paragraphs(r.notes.slice(firstPageNotes), y + 24)
  }
  await finish(2)
  const extra = r.linkage ?? r.joint
  if (extra) {
    start()
    const { title, warning, metrics, notes } = extra
    text(title, 40, 161, 16, accent, 515, true)
    text(warning, 40, 194, 11, '#904200')
    metrics.forEach(([name, value], i) => {
      const cols = r.joint ? 4 : 3
      const width = r.joint ? 130 : 173
      const x = 40 + (i % cols) * width,
        y = 218 + Math.floor(i / cols) * 68
      rect(x, y, width - 6, 61, pale)
      text(name, x + 10, y + 20, 10, muted, width - 26)
      text(value, x + 10, y + 46, r.joint ? 15 : 16, ink, width - 26, true)
    })
    const hashes = r.joint?.hashes ?? (r.linkage?.sha256 ? [['LD', r.linkage.sha256]] : [])
    hashes.forEach(([label, hash], i) => text(label + ' SHA-256   ' + hash, 40, 375 + 18 * i, 10, muted))
    paragraphs([...notes, r.limits], hashes.length ? 392 + 18 * hashes.length : 230)
    await finish(3)
  }
  if (r.joint?.sensitivity) {
    start()
    const { sensitivity, contributions, contributionLabel, warning } = r.joint
    text(sensitivity.title, 40, 155, 16, accent, 515, true)
    text(warning, 40, 178, 11, '#904200')
    sensitivity.metrics.forEach(([label, value], i) => {
      const x = 40 + i * 173
      rect(x, 193, 167, 51, pale)
      text(label, x + 9, 211, 10, muted, 149)
      text(value, x + 9, 233, 15, ink, 149, true)
    })
    text(contributionLabel, 40, 274, 12, accent, 515, true)
    contributions.forEach(([chrom, value], i) => {
      const x = i < 11 ? 40 : 305
      const y = 287 + (i % 11) * 23
      if ((i % 11) % 2 === 0) rect(x, y, 250, 23, pale)
      text(chrom, x + 9, y + 16, 10, muted, 74)
      text(value, x + 94, y + 16, 11, ink, 145, true)
    })
    paragraphs([...sensitivity.notes, r.limits], 570)
    await finish(4)
  }
  return save()
}
