// SPDX-License-Identifier: AGPL-3.0-only
import { PDFDocument } from 'pdf-lib'
import { workspaceMetrics, type Workspace } from './results'

// The bundled WGS font contains only QC labels. Like the other local reports,
// draw new labels with system fonts rather than requesting a remote font.
export async function workspacePdf(data: Workspace, en: boolean) {
  const canvas = document.createElement('canvas')
  const width = 595,
    height = 420
  canvas.width = 3 * width
  canvas.height = 3 * height
  const ctx = canvas.getContext('2d')
  if (!ctx) throw Error()
  ctx.scale(3, 3)
  ctx.fillStyle = '#ffffff'
  ctx.fillRect(0, 0, width, height)
  ctx.fillStyle = '#087e77'
  ctx.fillRect(32, 28, 531, 3)
  function text(s: string, x: number, y: number, size: number, color: string, max = 531) {
    ctx!.font = size + 'px system-ui, "Microsoft YaHei", sans-serif'
    ctx!.fillStyle = color
    ctx!.fillText(s, x, y, max)
  }
  const title = en ? 'Workspace summary' : '工作区统计摘要'
  text('GenomeDock   /   ' + data.stamp, 32, 57, 11, '#087e77')
  text(title, 32, 99, 24, '#132d4e')
  text(
    en ? 'All local records. No personal QC results.' : '汇总本地工作区全部登记记录，不含个人质控结果。',
    32,
    125,
    12,
    '#4c5772',
  )
  workspaceMetrics(data, en).forEach(([name, value], i) => {
    const x = 32 + (i % 3) * 180,
      y = 155 + Math.floor(i / 3) * 92
    ctx.fillStyle = '#eff5fb'
    ctx.fillRect(x, y, 171, 82)
    text(name, x + 12, y + 26, 11, '#425277', 145)
    text(value, x + 12, y + 59, 20, '#17366c', 145)
  })
  text(
    en ? 'Task completion does not confirm data quality.' : '任务完成数不能说明数据质量。',
    32,
    370,
    11,
    '#4c5772',
  )
  const doc = await PDFDocument.create()
  doc.setTitle('GenomeDock · ' + title)
  doc.setCreator('GenomeDock')
  const image = await doc.embedPng(canvas.toDataURL('image/png'))
  doc.addPage([width, height]).drawImage(image, { x: 0, y: 0, width, height })
  return new Blob([new Uint8Array(await doc.save())], { type: 'application/pdf' })
}
