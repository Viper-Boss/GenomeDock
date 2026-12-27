// SPDX-License-Identifier: AGPL-3.0-only
import { createRequire } from 'node:module'

const requireWeb = createRequire(new URL('../../apps/web/package.json', import.meta.url))
const { PDFDocument, PDFName, PDFRawStream, PDFArray, decodePDFRawStream } = requireWeb('pdf-lib')
export { PDFDocument, PDFName }

// Read the actual PDF text, not a screenshot or the report preview. This is
// specific to the local qcPdf renderer (one embedded Unicode font + Tj).
export function qcLines(page) {
  const decode = (stream) => Buffer.from(decodePDFRawStream(stream).decode()).toString('latin1')
  const resources = page.node.Resources()
  const fonts = resources.lookup(PDFName.of('Font'))
  const font = fonts.lookup(fonts.keys()[0])
  const cmap = decode(font.lookup(PDFName.of('ToUnicode'), PDFRawStream))
  const lookup = new Map()
  for (const [, code, unicode] of cmap.matchAll(/<([0-9A-Fa-f]{4})>\s+<([0-9A-Fa-f]+)>/g)) {
    lookup.set(code.toUpperCase(), Buffer.from(unicode, 'hex').swap16().toString('utf16le'))
  }
  const contents = page.node.Contents()
  const streams =
    contents instanceof PDFArray
      ? Array.from({ length: contents.size() }, (_, i) => contents.lookup(i, PDFRawStream))
      : [contents]
  const text = streams.map(decode).join('\n')
  return [...text.matchAll(/<([0-9A-Fa-f]+)>\s+Tj/g)].map(([, encoded]) =>
    encoded.toUpperCase().replace(/.{4}/g, (code) => lookup.get(code) ?? '\uFFFD'),
  )
}
