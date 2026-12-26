// SPDX-License-Identifier: AGPL-3.0-only
import { PDFDocument } from 'pdf-lib'
import type { Report } from './TraitSummary'

// Render local system fonts without fetching a CJK font or embedding raw input.
export async function traitPdf(report: Report) {
  const l = (zh: string, en: string) => (report.en ? en : zh)
  const doc = await PDFDocument.create()
  const canvas = document.createElement('canvas')
  canvas.width = 595 * 3
  canvas.height = 842 * 3
  const ctx = canvas.getContext('2d')
  if (!ctx) throw Error('Canvas unavailable')
  const ink = '#122e46',
    blue = '#155480',
    green = '#006b65',
    grey = '#435e71',
    rail = '#dce8ef'
  const title = l('遗传特征综合报告', 'Genetic traits report')
  doc.setTitle(title)
  doc.setCreator('GenomeDock')
  ctx.scale(3, 3)
  function fill(x: number, y: number, w: number, h: number, c: string) {
    ctx!.fillStyle = c
    ctx!.fillRect(x, y, w, h)
  }
  function write(value: string, x: number, y: number, size = 11, c = ink, max = 515, bold = false) {
    ctx!.fillStyle = c
    ctx!.font = (bold ? '600 ' : '') + size + 'px system-ui, "Microsoft YaHei", sans-serif'
    if (ctx!.measureText(value).width > max * 1.15) throw Error('Text width exceeded')
    ctx!.fillText(value, x, y, max)
  }
  function wrap(text: string, y: number) {
    for (const size of [11, 10.5, 10, 9.5]) {
      const lines: string[] = []
      ctx!.font = size + 'px system-ui, "Microsoft YaHei", sans-serif'
      for (const block of text.split('\n')) {
        let line = ''
        for (const word of block.match(/[A-Za-z0-9.%-]+|./gu) ?? []) {
          if (ctx!.measureText(line + word).width > 472) {
            lines.push(line.trim())
            line = ''
          }
          line += word
        }
        lines.push(line.trim())
      }
      if (lines.length > 3) continue
      lines.forEach((line, i) => write(line, 58, y + 15 * i, size, grey, 476))
      return
    }
    throw Error('Summary too long')
  }
  const pages = Math.ceil(report.cards.length / 3)
  for (let i = 0; i < pages; i++) {
    fill(0, 0, 595, 842, 'white')
    fill(0, 0, 595, 7, green)
    write('GenomeDock    /    ' + l('本地研究', 'LOCAL RESEARCH'), 40, 43, 11, green, 280, true)
    write(report.date, 402, 43, 10, grey, 154)
    write(title, 40, 86, 26, ink, 430, true)
    write(String(i + 1).padStart(2, '0'), 509, 86, 23, blue, 48, true)
    write(
      report.assembly +
        '    /    ' +
        l('通过质控的独立位点', 'Distinct passing sites') +
        '  ' +
        report.usable +
        ' / ' +
        report.expected +
        '    /    ' +
        l('跨主题重复位点只计一次', 'Shared sites counted once'),
      40,
      114,
      10.5,
      grey,
    )
    report.cards.slice(i * 3, i * 3 + 3).forEach((card, j) => {
      const y = 140 + j * 176
      fill(40, y, 515, 161, '#f3f7fa')
      fill(40, y, 3, 161, card.called === card.expected ? green : '#a56018')
      write('0' + (i * 3 + j + 1) + '   ' + card.title, 58, y + 24, 11, blue, 320, true)
      write(l('可用位点', 'Called') + '   ' + card.called + ' / ' + card.expected, 446, y + 24, 10, grey, 93)
      write(card.summary, 58, y + 54, 17, ink, 476, true)
      wrap(card.detail, y + 79)
      fill(58, y + 124, 479, 1, rail)
      write(card.source, 58, y + 144, 9.5, grey, 476)
    })
    write(l('解读与隐私', 'Interpretation and privacy'), 40, 697, 12, green, 500, true)
    wrap(
      i === 2
        ? l(
            '人群关联不能确定身高、肤色或祖源。体外酶活性不能确定酒量，也不能用于设定饮酒量。请妥善保管报告。',
            'Associations cannot establish height, skin tone or ancestry. Enzyme studies cannot establish tolerance or guide alcohol consumption. Keep this report private.',
          )
        : i
          ? l(
              '仅供个人研究。无法诊断或排除乳糖不耐受，不提供饮食、医疗或亲缘结论。文档含敏感信息，请妥善保管。',
              'For research only. Cannot confirm or exclude lactose intolerance. No dietary, medical or kinship conclusions. Keep this sensitive file private.',
            )
          : l(
              '要求明确分型、PASS、QUAL ≥ 30、GQ ≥ 30、DP ≥ 10。未知不作参考型处理。人群、年龄和环境会影响结果。',
              'Requires explicit calls, PASS, QUAL ≥ 30, GQ ≥ 30 and DP ≥ 10. Missing calls remain unknown. Population, age and environment matter.',
            ),
      722,
    )
    fill(40, 781, 515, 1, rail)
    write(l('敏感资料   /   实验模型', 'PRIVATE   /   EXPERIMENTAL MODELS'), 40, 804, 9.5, grey, 360, true)
    write('GD  ·  01      ' + (i + 1) + ' / ' + pages, 476, 804, 10, grey, 80)
    const image = await doc.embedPng(canvas.toDataURL('image/png'))
    doc.addPage([595, 842]).drawImage(image, { x: 0, y: 0, width: 595, height: 842 })
  }
  canvas.width = 0
  return new Blob([new Uint8Array(await doc.save())], { type: 'application/pdf' })
}
