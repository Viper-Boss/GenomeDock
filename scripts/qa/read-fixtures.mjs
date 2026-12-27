// SPDX-License-Identifier: AGPL-3.0-only
// Deterministic synthetic test inputs shared between archive QA sessions.
import { createHash } from 'node:crypto'
import { statSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { gzipSync } from 'node:zlib'
import { digest } from './local-session.mjs'

export const length = 150
const rc = (bases) =>
  [...bases]
    .reverse()
    .map((c) => 'TGCA'['ACGT'.indexOf(c)])
    .join('')

export function fixtures(pub) {
  // Two unique artificial strings with the same sequence name and length.
  // Matching by label or length alone would select the wrong digest.
  const refs = ['Alpha', 'Beta'].map((name) => {
    const path = join(pub, 'demo-' + name + '.fa')
    const bases = Array.from({ length: 128 }, (_, i) =>
      [
        ...createHash('sha256')
          .update(name + '-' + i)
          .digest(),
      ]
        .map((n) => 'ACGT'[n % 4])
        .join(''),
    ).join('')
    writeFileSync(path, '>chrDemo\n' + bases.match(/.{1,64}/g).join('\n') + '\n')
    return {
      name,
      path,
      bases,
      m5: createHash('md5').update(bases).digest('hex'),
      summary: { sha256: digest(path), sequence_count: 1, bases: bases.length, assembly: null },
    }
  })
  const groups = refs.map((ref, i) => {
    const paired = i === 1
    const inputs = (paired ? [100, 400] : [100]).map((offset, j) => {
      const seq = ref.bases.slice(offset, offset + length)
      const qual = (j ? 'ABC' : 'IHG').repeat(50)
      const name = paired ? 'Demo-R' + (j + 1) + '.fq.gz' : 'Demo-Single.fastq'
      const path = join(pub, name)
      const header = '@demo-read' + (paired ? '/' + (j + 1) : '') + ' synthetic-comment'
      const data = [header, j ? rc(seq) : seq, '+', j ? [...qual].reverse().join('') : qual, ''].join('\n')
      writeFileSync(path, paired ? gzipSync(data) : data)
      const entry = 'R' + (j + 1) + '.fastq' + (paired ? '.gz' : '')
      return {
        path,
        seq,
        qual,
        offset,
        manifest: { entry, bytes: statSync(path).size, sha256: digest(path), reads: 1, bases: length },
      }
    })
    return { ref, paired, inputs }
  })
  return { refs, groups }
}
