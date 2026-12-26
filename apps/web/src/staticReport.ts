// SPDX-License-Identifier: AGPL-3.0-only
// Parse in inert template contents. Never attach a node from the input document.
const tags = new Set('h1 h2 h3 h4 p br pre code strong b em i div span table caption thead tbody tfoot tr th td ul ol li section'.split(' '))

export function staticReport(raw: string) {
  const template = document.createElement('template')
  template.innerHTML = raw
  const root = document.createElement('div')
  function copy(source: Node, into: HTMLElement) {
    for (const child of Array.from(source.childNodes)) {
      if (child.nodeType === Node.TEXT_NODE) into.append(child.textContent || '')
      if (!(child.nodeType === Node.ELEMENT_NODE)) continue
      const name = (child as Element).localName
      if (!tags.has(name)) continue
      const element = document.createElement(name)
      copy(child, element)
      into.append(element)
    }
  }
  copy(template.content, root)
  return '<!doctype html><meta charset="utf-8"><meta http-equiv="Content-Security-Policy" content="default-src \'none\'; base-uri \'none\'; form-action \'none\'">' + root.innerHTML
}
