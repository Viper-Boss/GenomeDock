// SPDX-License-Identifier: AGPL-3.0-only
const tags = [
  'header',
  'h1',
  'h2',
  'h3',
  'h4',
  'p',
  'small',
  'strong',
  'section',
  'div',
  'span',
  'article',
  'table',
  'thead',
  'tr',
  'th',
  'tbody',
  'td',
  'tfoot',
  'ol',
  'ul',
  'li',
  'dl',
  'dt',
  'dd',
  'b',
  'i',
  'em',
  'footer',
  'main',
  'br',
  'hr',
] as const
type ReportTag = (typeof tags)[number]
const allowed = new Set<string>(tags)
const names = ['GenomeDock-Review.html', 'GenomeDock-Annual.html', 'GenomeDock-Delivery.html'] as const

// Pass only static report styles. User-derived values belong in text nodes.
// The document is never attached to a live browsing context.
export function localReport(title: string, en: boolean, css: string) {
  if (/<|@import|url\s*\(/i.test(css)) throw Error('Invalid offline report styles')
  const doc = document.implementation.createHTMLDocument('GenomeDock · ' + title)
  doc.documentElement.lang = en ? 'en' : 'zh-CN'
  const charset = doc.createElement('meta')
  charset.setAttribute('charset', 'utf-8')
  const viewport = doc.createElement('meta')
  viewport.name = 'viewport'
  viewport.content = 'width=device-width, initial-scale=1'
  const policy = doc.createElement('meta')
  policy.httpEquiv = 'Content-Security-Policy'
  policy.content =
    "default-src 'none'; script-src 'none'; connect-src 'none'; style-src 'unsafe-inline'; base-uri 'none'; form-action 'none'"
  doc.head.prepend(charset, policy, viewport)
  const style = doc.createElement('style')
  style.textContent = css
  doc.head.appendChild(style)
  function add(parent: HTMLElement, tag: ReportTag, text = '') {
    if (!allowed.has(tag) || parent.ownerDocument !== doc) throw Error('Invalid offline report element')
    const el = doc.createElement(tag)
    el.textContent = text
    parent.appendChild(el)
    return el
  }
  function finish() {
    for (const node of doc.body.querySelectorAll('*')) {
      if (
        !allowed.has(node.localName) ||
        node.getAttributeNames().some((name) => !['class', 'colspan', 'rowspan', 'scope'].includes(name))
      )
        throw Error('Unsafe offline report element')
    }
    return new Blob(['<!doctype html>', doc.documentElement.outerHTML], { type: 'text/html;charset=utf-8' })
  }
  return { body: doc.body, add, finish }
}

// Call only after explicit confirmation in the UI.
export function downloadReport(blob: Blob, filename: (typeof names)[number]) {
  if (!names.includes(filename)) throw Error('Invalid report filename')
  const link = document.createElement('a')
  link.download = filename
  const url = URL.createObjectURL(blob)
  try {
    link.href = url
    link.click()
  } finally {
    setTimeout(() => URL.revokeObjectURL(url), 1000)
  }
}
