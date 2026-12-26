// SPDX-License-Identifier: AGPL-3.0-only
import { PDFDocument, rgb, type PDFPage } from 'pdf-lib'
import fontkit from '@pdf-lib/fontkit'
import fontUrl from '../assets/qc-font.ttf?inline'
import type { Report } from './qcExport'

export async function pdf(r: Report) {
  const doc = await PDFDocument.create()
  doc.registerFontkit(fontkit)
  const font = await doc.embedFont(fontUrl)
  doc.setTitle('GenomeDock · ' + r.title)
  doc.setCreator('GenomeDock')
  const ink = rgb(0.08, 0.17, 0.29),
    teal = rgb(0.02, 0.47, 0.42),
    light = rgb(0.92, 0.96, 0.98),
    muted = rgb(0.28, 0.36, 0.45)
  let page: PDFPage
  function draw(t: string, x: number, y: number, size = 10, color = ink, width = 515, right = false) {
    const len = font.widthOfTextAtSize(t, size)
    if (len > width) size *= width / len
    page.drawText(t, { x: right ? x - font.widthOfTextAtSize(t, size) : x, y: 842 - y, font, size, color })
  }
  function box(x: number, y: number, width: number, height: number, color = light) {
    if (width > 0) page.drawRectangle({ x, y: 842 - y - height, width, height, color })
  }
  function next() {
    page = doc.addPage([595, 842])
    box(40, 30, 515, 3, teal)
    draw('GenomeDock   /   WGS', 40, 56, 12, teal)
    draw(r.title, 40, 92, 23)
    draw(r.meta, 40, 115, 10, muted)
  }
  next()
  r.metrics.forEach(([key, value], i) => {
    const x = 40 + (i % 4) * 130,
      y = 137 + Math.floor(i / 4) * 67
    box(x, y, 125, 62)
    draw(key, x + 9, y + 20, 9, muted, 107)
    draw(value, x + 9, y + 46, 16, ink, 107)
  })
  draw(r.distribution, 40, 297, 14)
  if (!r.bars.length) draw('—', 40, 335)
  r.bars.forEach((bar, i) => {
    const y = 323 + i * 19
    draw(bar.label, 40, y)
    box(98, y - 7, 350, 7)
    box(98, y - 7, 350 * bar.ratio, 7, teal)
    draw(bar.count, 555, y, 10, ink, 98, true)
  })
  r.notes.forEach((n, i) => draw(n, 40, 452 + i * 16, 9.5, muted))
  let y = 520
  function cells(values: string[], header = false) {
    if (header) box(40, y - 15, 515, 21)
    values.forEach((v, i) =>
      draw(v, [82, 200, 330, 444, 546][i], y, 10, header ? teal : ink, [39, 111, 124, 104, 92][i], true),
    )
    y += 21
  }
  function table() {
    draw(r.sequences, 40, y, 14)
    if (r.limit) draw(r.limit, 555, y, 9, muted, 300, true)
    y += 26
    cells(r.head, true)
  }
  table()
  r.rows.forEach((c) => {
    if (y > 775) {
      next()
      y = 150
      table()
    }
    cells(c)
  })
  doc.getPages().forEach((p, i) => {
    page = p
    box(40, 791, 515, 1)
    draw('GenomeDock   /   WGS', 40, 811, 9, muted)
    draw(i + 1 + ' / ' + doc.getPageCount(), 555, 811, 9, muted, 100, true)
  })
  return new Blob([new Uint8Array(await doc.save())], { type: 'application/pdf' })
}
