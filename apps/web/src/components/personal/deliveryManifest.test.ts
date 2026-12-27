// SPDX-License-Identifier: AGPL-3.0-only
// @vitest-environment node
import { expect, it, vi } from 'vitest'
import {
  MANIFEST_MAX_BYTES,
  MANIFEST_MAX_LINES,
  readManifestFile,
  reconcileManifest,
} from './deliveryManifest'

const a = 'a1'.repeat(32)
const b = 'b2'.repeat(32)
const selected = [
  { id: 'one', display_name: '中文 (01) + [1] #1.fq.gz' },
  { id: 'two', display_name: 'é.vcf' },
]
const all = new Set(['one', 'two'])
const first = a + '  ' + selected[0].display_name
const second = b.toUpperCase() + ' *' + selected[1].display_name
const file = (text: string) => new File([text], 'ignored.sha256')

it('matches GNU text and binary lines byte-for-byte and keeps source line numbers', async () => {
  const text = '\r\n' + first + '\r\n \t\n' + second
  const read = await readManifestFile(file('\uFEFF' + text))
  expect(read).toEqual({ ok: true, text })
  const result = reconcileManifest('\uFEFF' + text, selected, all)
  expect(result.error).toBeNull()
  expect(result.rows).toEqual([
    { line: 2, reason: 'matched', id: 'one' },
    { line: 4, reason: 'matched', id: 'two' },
  ])
  expect(result.decisions.get('two')).toEqual({ reason: 'matched', lines: [4], blocked: false })
  expect(result.values).toEqual(
    new Map([
      ['one', a],
      ['two', b],
    ]),
  )
  expect(result).toMatchObject({ uncovered: 0, rejected: 0, counts: { matched: 2 } })
})

it('does not normalize Unicode, case, or spaces and never uses a basename extracted from a path', () => {
  const names = ['e\u0301.vcf', 'É.vcf', 'é.VCF', selected[0].display_name.replace(' ', '  ')]
  const unsafe = [
    '/private/é.vcf',
    '../é.vcf',
    '.\\é.vcf',
    'C:é.vcf',
    '\\\\server\\é.vcf',
    'https://example.invalid/é.vcf',
    'é.vcf:stream',
    './é.vcf',
    'é.vcf ',
    ' é.vcf',
    '*é.vcf',
    '.',
    '..',
    'a\0b',
    'a\tb',
    'a\rb',
    'a\u007fb',
    'a\u0085b',
    'a\u200bb',
    'a\u202eb',
    'a\u2066b',
    'a\u2028b',
    'a\u2029b',
    'a\uFEFFb',
    'a\uFFFDb',
  ]
  const text = [...names, ...unsafe].map((name) => a + '  ' + name).join('\n')
  const r = reconcileManifest(text, selected, all)
  expect(r.counts).toMatchObject({ unselected: names.length, unsafe: unsafe.length })
  expect(r.values.size).toBe(0)
  expect(r.uncovered).toBe(2)
  expect(r.rows.every((row) => !row.id)).toBe(true)
  const diagnostics = JSON.stringify([r.rows, [...r.decisions]])
  for (const privateValue of ['private', 'server', 'example.invalid', 'é', '中文', a])
    expect(diagnostics).not.toContain(privateValue)
})

it('distinguishes unresolved files, a repeated selection name, absent coverage and invalid lines', () => {
  const more = [
    ...selected,
    { id: 'copy', display_name: selected[0].display_name },
    { id: 'other', display_name: 'not-in-list' },
  ]
  const input = [first, 'malformed', second, a + '  elsewhere', a + ' single-space'].join('\n')
  const r = reconcileManifest(input, more, new Set(['one', 'other']))
  expect(r.rows.map((row) => row.reason)).toEqual([
    'ambiguous',
    'invalid',
    'unavailable',
    'unselected',
    'invalid',
  ])
  expect(r.rows[0]).toEqual({ line: 1, reason: 'ambiguous' })
  for (const id of ['one', 'copy'])
    expect(r.decisions.get(id)).toEqual({ reason: 'ambiguous', blocked: true, lines: [1] })
  expect(r.decisions.get('two')).toEqual({ reason: 'unavailable', blocked: true, lines: [3] })
  expect(r.decisions.get('other')).toEqual({ reason: 'missing', blocked: false, lines: [] })
  expect(r).toMatchObject({ uncovered: 4, rejected: 5 })
  expect(Object.values(r.counts).reduce((sum, n) => sum + n)).toBe(5)
})

it('never uses two names for the same registration and recalculates when access changes', () => {
  const input = first + '\n' + second
  const repeated = [selected[0], { ...selected[1], id: 'one' }]
  const r = reconcileManifest(input, repeated, all)
  expect(r.decisions.get('one')).toMatchObject({ reason: 'ambiguous', blocked: true })
  expect(r.values.size).toBe(0)
  expect(r.counts.ambiguous).toBe(2)
  const lost = reconcileManifest(input, selected, new Set(['two']), { one: a })
  expect(lost.decisions.get('one')).toEqual({ reason: 'unavailable', blocked: true, lines: [1] })
  expect(lost.values.has('one')).toBe(false)
  expect(reconcileManifest(input, selected, all).uncovered).toBe(0)
})

it('treats unsafe selected names as untrusted even when the exact text and hash agree', () => {
  const display_name = 'test\u202e.vcf'
  const r = reconcileManifest(a + ' *' + display_name, [{ id: 'one', display_name }], all, { one: a })
  expect(r.values.size).toBe(0)
  expect(r.decisions.get('one')).toEqual({ reason: 'unsafe', blocked: true, lines: [1] })
  expect(r.rows).toEqual([{ reason: 'unsafe', line: 1, id: 'one' }])
})

it('blocks all occurrences of a name on equivalent, conflicting and malformed repeated digests', () => {
  for (const token of [a.toUpperCase(), b, 'bad', '1'.repeat(63), '-'.repeat(64)]) {
    const extra = token + ' *' + selected[0].display_name
    const reason = token === a.toUpperCase() ? 'duplicate' : 'conflict'
    for (const input of [
      [extra, second, first],
      [first, second, extra],
    ]) {
      const r = reconcileManifest(input.join('\n'), selected, all, { one: a })
      expect(r.decisions.get('one')).toEqual({ reason, blocked: true, lines: [1, 3] })
      expect(r.counts[reason]).toBe(2)
      expect(r.rows.map((row) => row.reason)).toEqual([reason, 'matched', reason])
      expect(r.values).toEqual(new Map([['two', b]]))
      expect(r.uncovered).toBe(1)
    }
  }
})

it('keeps manual inputs distinct from automatic values and blocks conflicting or invalid entries', () => {
  const text = first + '\n' + second
  const manual = Object.freeze({ one: ' ' + a.toUpperCase() + ' ', two: ' \t ' })
  const r = reconcileManifest(text, selected, all, manual)
  expect(r).toMatchObject({ rejected: 1, uncovered: 0, counts: { manual_match: 1, matched: 1 } })
  expect(r.values).toEqual(new Map([['two', b]]))
  expect(r.decisions.get('one')?.blocked).toBe(false)
  for (const typed of ['bad', b]) {
    const x = reconcileManifest(text, selected, all, { one: typed })
    expect(x.decisions.get('one')).toEqual({ reason: 'manual_conflict', blocked: true, lines: [1] })
    expect(x.values.has('one')).toBe(false)
    expect(x.uncovered).toBe(1)
  }
  const invalid = reconcileManifest('bad  ' + selected[0].display_name, selected, all, manual)
  expect(invalid.decisions.get('one')).toMatchObject({ reason: 'invalid', blocked: true })
  const cleared = reconcileManifest('\n \t\r\n', selected, all, manual)
  expect(cleared.decisions.get('one')).toEqual({ reason: 'missing', blocked: false, lines: [] })
  expect(cleared).toMatchObject({ error: null, rows: [], rejected: 0, uncovered: 2 })
})

it('counts only nonblank rows but rejects a whole oversized list without applying a valid prefix', async () => {
  const full = first + '\n' + '\n \t\nbad\n'.repeat(MANIFEST_MAX_LINES - 1)
  expect(reconcileManifest(full, selected, all).rows).toHaveLength(MANIFEST_MAX_LINES)
  expect((await readManifestFile(file(full))).ok).toBe(true)
  const overflow = full + second
  expect(await readManifestFile(file(overflow))).toEqual({ ok: false, error: 'lines' })
  const report = reconcileManifest(overflow, selected, all)
  expect(report).toMatchObject({ error: 'lines', rows: [], uncovered: 2 })
  expect(report.values.size).toBe(0)
  expect(report.decisions.get('one')?.blocked).toBe(true)
})

it('bounds bytes including the BOM before reading, including for non-ASCII input', async () => {
  const start = '\uFEFF' + first + '\n'
  const full = start + ' '.repeat(MANIFEST_MAX_BYTES - new TextEncoder().encode(start).length)
  expect((await readManifestFile(file(full))).ok).toBe(true)
  expect(reconcileManifest(full, selected, all).values.get('one')).toBe(a)
  const excess = full + '中'
  expect(excess.length).toBeLessThan(MANIFEST_MAX_BYTES)
  expect(reconcileManifest(excess, selected, all).error).toBe('size')
  const huge = file(excess)
  const read = vi.spyOn(huge, 'arrayBuffer')
  expect(await readManifestFile(huge)).toEqual({ ok: false, error: 'size' })
  expect(read).not.toHaveBeenCalled()
})

it('rejects failed and truncated reads, malformed UTF-8, extra BOMs and empty files without echoing input', async () => {
  const broken = file(first)
  vi.spyOn(broken, 'arrayBuffer')
    .mockRejectedValueOnce(new Error('private path'))
    .mockResolvedValueOnce(new ArrayBuffer(1))
  for (let i = 0; i < 2; i++) expect(await readManifestFile(broken)).toEqual({ ok: false, error: 'read' })
  for (const text of ['', '\uFEFF \t\r\n']) {
    expect(await readManifestFile(file(text))).toEqual({ ok: false, error: 'empty' })
  }
  for (const input of [
    file('\uFEFF\uFEFF' + first),
    new File([first, new Uint8Array([0xff])], 'private'),
    new File([first, new Uint8Array([0xe4, 0xb8])], 'private'),
  ]) {
    expect(await readManifestFile(input)).toEqual({ ok: false, error: 'encoding' })
  }
  expect(reconcileManifest(first + '\ud800', selected, all).error).toBe('encoding')
})
