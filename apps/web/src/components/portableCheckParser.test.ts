// SPDX-License-Identifier: AGPL-3.0-only
import { expect, it, vi } from 'vitest'
import { sumsText } from './packChecksums'
import { parseSums, readSums, selectedOutput } from './portableCheck'

const output = '01'.repeat(32)
const index = 'f'.repeat(64)
const zip = output + '  sample.zip\n'
const cram = output + '  run.cram\n' + index + '  run.cram.crai\n'

it.each(['reads_zip', 'instrument_zip', 'reads_cram'] as const)(
  'round-trips the exported %s format without requiring an original path',
  (kind) => {
    const withIndex = kind === 'reads_cram'
    const name = withIndex ? '演示 (1).CRAM' : 'demo A.ZIP'
    const record = { id: 'id', kind, output, index: withIndex ? index : null }
    const text = sumsText(record, 'C:\\origin\\' + name)!
    const sums = { name, sha256: output, index_sha256: record.index }
    expect(parseSums(text)).toEqual(sums)
    expect(parseSums(text.trimEnd())).toEqual(sums)
    expect(parseSums(text.replaceAll('\n', '\r\n'))).toEqual(sums)
    expect(selectedOutput('/mnt/备份/' + name, sums)).toBeNull()
    expect(selectedOutput('D:\\other\\' + name, sums)).toBeNull()
    expect(selectedOutput('/mnt/' + name.toLowerCase(), sums)).toBe('renamed')
    for (const path of ['../', '//host/', '/mnt/../', '/./', '/mnt//', '/mnt/\\', '/mnt/\u2066/', '/mnt/\0/'])
      expect(selectedOutput(path + name, sums)).toBe('selection')
  },
)

it('rejects path segments, unsupported, ambiguous, reserved, overlong and invisible names', () => {
  for (const file of [
    's/file.zip',
    'x\\f.zip',
    '/a.zip',
    'a:1.zip',
    '..\\f.zip',
    '../x.zip',
    '-a.zip',
    ' a.zip',
    '1*.zip',
    'CON.zip',
    'Lpt¹.ext.zip',
    'aux.zip',
    'f..zip',
    'foo .zip',
    'x.bam',
    'x.cram',
    'x.ZIP ',
    'a'.repeat(252) + '.zip',
    '私'.repeat(84) + '.zip',
    'x\u202ez.zip',
    'x\u200d.zip',
    'x\ufe0f.zip',
    'x\u034f.zip',
    'x\u3164.zip',
    'x\u0000.zip',
  ])
    expect(parseSums(output + '  ' + file + '\n')).toBeNull()
})

it('requires plain sha256sum records, correct count, order and matching index name', () => {
  for (const text of [
    '',
    '\n',
    zip + zip,
    zip + cram,
    '\ufeff' + zip,
    zip + '\n',
    'x' + zip,
    '\n' + zip,
    zip.replace('  ', ' *'),
    zip.replace('  ', '\t'),
    zip.replace('  ', ' '),
    zip.replace('  ', '   '),
    zip.replace('0', 'g'),
    zip + '# note',
    zip + index + '  sample.zip.crai',
    cram.replace(index, output),
    cram.replace('.cram.crai', '.crai'),
    cram.replace('run.cram.crai', 'RUN.cram.crai'),
    cram.replace('run.cram.crai', 'run.cram'),
    cram.split('\n').reverse().join('\n'),
    cram + zip,
    cram.replaceAll('\n', '\r'),
  ])
    expect(parseSums(text)).toBeNull()
})

it('checks size before reading a large file and rejects a truncated read', async () => {
  const arrayBuffer = vi.fn().mockResolvedValue(new TextEncoder().encode(zip).buffer)
  const file = (size: number) => ({ size, arrayBuffer }) as unknown as File
  expect(await readSums(file(2 ** 40))).toBeNull()
  expect(arrayBuffer).not.toHaveBeenCalled()
  expect(await readSums(file(zip.length + 1))).toBeNull()
  expect(await readSums(file(zip.length))).toEqual(parseSums(zip))
})
