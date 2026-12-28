// SPDX-License-Identifier: AGPL-3.0-only
import { describe, expect, it } from 'vitest'
import type { FileRecord } from '../../api/types'
import { digestState } from './delivery'
import { compareChecks, rememberChecks } from './deliveryComparison'
import { MANIFEST_MAX_LINES, reconcileManifest } from './deliveryManifest'
import { deliveryHtml, deliveryLabels, deliverySummary } from './deliveryReport'
import type { DeliveryRow } from './deliveryReview'

const hash = 'ab'.repeat(32)
const other = 'cd'.repeat(32)
function file(n: number, name = 'secret-name-' + n) {
  return {
    id: 'private-record-' + n,
    display_name: name,
    path: '/hidden/folder/' + name,
    byte_size: 95783174,
    sha256: hash, // cached but not evidence of a comparison on this page
    exists: true,
  } as FileRecord
}
function snapshot(
  files: FileRecord[],
  text: string,
  measured: (string | null)[],
  manual: Record<string, string> = {},
) {
  const ids = new Set(files.filter((f) => f.exists).map((f) => f.id))
  const manifest = reconcileManifest(text, files, ids, manual)
  const rows = files.map((f, i): DeliveryRow => {
    const decision = manifest.decisions.get(f.id)!
    const expected = manifest.values.get(f.id) ?? manual[f.id] ?? ''
    return {
      file: f,
      number: i + 1,
      duplicate: 'private-directory',
      expected,
      decision,
      status: decision.blocked ? 'blocked' : digestState(expected, measured[i] ?? null),
    }
  })
  return deliverySummary(rows, manifest)
}

async function parse(blob: Blob) {
  const text = await new Promise<string>((resolve, reject) => {
    const reader = new FileReader()
    reader.onload = () => resolve(String(reader.result))
    reader.onerror = () => reject(reader.error)
    reader.readAsText(blob)
  })
  expect(text).not.toMatch(
    /secret-name|private-record|hidden\/folder|95783174|private-directory|canary|[a-f0-9]{64}/i,
  )
  const doc = new DOMParser().parseFromString(text, 'text/html')
  const policy = doc.querySelector('meta[http-equiv="Content-Security-Policy"]')?.getAttribute('content')
  for (const key of ['default-src', 'script-src', 'connect-src', 'base-uri', 'form-action'])
    expect(policy).toContain(key + " 'none'")
  expect(doc.querySelector('meta[name=viewport]')?.getAttribute('content')).toContain('width=device-width')
  expect(
    doc.querySelector('script, iframe, link, [href], [src], form, [onclick], [onerror], object'),
  ).toBeNull()
  return doc
}

describe('numbered local delivery summary', () => {
  it('captures only independent numbered states and never compares incompatible selections', () => {
    const f = file(1)
    const from = snapshot([f], ['canary', '', hash + '  ' + f.display_name].join('\n'), [hash])
    const saved = rememberChecks(from)
    expect(saved).toStrictEqual({ flagged: 1, files: [{ number: 1, state: 'match', reason: 'matched' }] })
    from.entries[0].state = 'review'
    expect(saved.files[0].state).toBe('match')
    expect(compareChecks(saved, { ...from, entries: [] })).toBeNull()
    from.entries[0].number = 2
    expect(compareChecks(saved, from)).toBeNull()
  })

  it.each([false, true])(
    'keeps physical line numbers, partial results and only fixed text (English %s)',
    async (en) => {
      const files = [file(1), file(2, 'canary<img onerror=alert(1)>'), file(3), file(4)]
      const list = [
        '',
        hash + '  ' + files[2].display_name,
        hash + '  ' + files[0].display_name,
        '',
        other + '  ' + files[1].display_name,
        'canary</style>',
        hash + '  ../canary',
      ].join('\r\n')
      const summary = snapshot(files, list, [hash, hash])
      expect(summary.counts).toEqual({ match: 1, mismatch: 1, pending: 1, review: 1 })
      expect(summary.entries.map((r) => r.line)).toEqual([3, 5, 2, undefined])
      expect(summary.flagged).toBe(2)
      expect([...summary.issues]).toEqual([
        ['invalid', [6]],
        ['unsafe', [7]],
      ])
      expect(JSON.stringify(summary.entries)).not.toMatch(/private|canary|secret|[a-f0-9]{64}/i)
      const doc = await parse(deliveryHtml(summary, en))
      expect(doc.documentElement.lang).toBe(en ? 'en' : 'zh-CN')
      expect(doc.querySelector('h1')?.textContent).toBe(en ? 'Delivery check summary' : '交付核对单')
      expect([...doc.querySelectorAll('article strong')].map((el) => el.textContent)).toEqual([
        '1',
        '1',
        '1',
        '1',
      ])
      expect([...doc.querySelectorAll('tbody tr th')].map((el) => el.textContent)).toEqual([
        '#1',
        '#2',
        '#3',
        '#4',
      ])
      expect(doc.querySelector('td.mismatch')?.textContent).toBe(en ? 'Mismatch' : '不一致')
      expect(doc.body.textContent).toContain(en ? 'Lines 7' : '行号 7')
      expect(doc.body.textContent).toContain(en ? 'Keep the originals' : '请保留原件')
    },
  )

  it('distinguishes manual input, invalid entries, unavailable records and conflicts with the list', () => {
    const files = [file(1), file(2), file(3), file(4), { ...file(5), exists: false }]
    const manual = {
      [files[0].id]: hash.toUpperCase(),
      [files[1].id]: other,
      [files[2].id]: hash,
      [files[3].id]: 'canary',
    }
    const list = files
      .slice(0, 2)
      .map((f) => hash + '  ' + f.display_name)
      .join('\n')
    const summary = snapshot(
      files,
      list,
      files.map(() => hash),
      manual,
    )
    expect(summary.entries.map((e) => [e.reason, e.state, e.line])).toEqual([
      ['manual_match', 'match', 1],
      ['manual_conflict', 'review', undefined],
      ['unlisted', 'match', undefined],
      ['invalidEntry', 'review', undefined],
      ['unavailable', 'review', undefined],
    ])
    expect([...summary.issues]).toEqual([['manual_conflict', [2]]])
    const typed = snapshot([files[0]], '', [hash], manual)
    expect(typed.entries[0].reason).toBe('manual')
    expect(deliveryLabels(typed, true).warning).toBe(false)
  })

  it('does not clear unselected entries when every selected file matches', () => {
    const f = file(1)
    const summary = snapshot([f], hash + '  ' + f.display_name + '\n' + hash + '  extra', [hash])
    expect(summary.counts.match).toBe(1)
    expect(summary.issues.get('unselected')).toEqual([2])
    expect(deliveryLabels(summary, false).warning).toBe(true)
    expect(deliveryLabels(summary, true).advice).toContain('still need review')
  })

  it('counts one ambiguous physical line once and does not guess its owner', () => {
    const summary = snapshot([file(1, 'same'), file(2, 'same')], '\n\n' + hash + '  same', [hash, hash])
    expect(summary.flagged).toBe(1)
    expect(summary.issues.get('ambiguous')).toEqual([3])
    expect(summary.entries.every((e) => e.state === 'review' && e.line === undefined)).toBe(true)
  })

  it('retains rows beyond the first batch and groups a whole list of duplicate lines only once', async () => {
    const files = Array.from({ length: 30 }, (_, i) => file(i))
    const list = Array(MANIFEST_MAX_LINES)
      .fill(hash + '  ' + files[0].display_name)
      .join('\n')
    const summary = snapshot(files, list, [null, hash], { [files[1].id]: hash })
    expect(summary.flagged).toBe(MANIFEST_MAX_LINES)
    expect(summary.issues.get('duplicate')?.[MANIFEST_MAX_LINES - 1]).toBe(MANIFEST_MAX_LINES)
    const doc = await parse(deliveryHtml(summary, true))
    expect(doc.querySelectorAll('tbody tr')).toHaveLength(files.length)
    expect(doc.querySelector('tbody tr:last-child th')?.textContent).toBe('#30')
    expect(doc.body.textContent).toContain('4095, 4096')
    expect(doc.body.textContent?.match(/Lines 1, 2, 3/g)).toHaveLength(1)
  })
})
