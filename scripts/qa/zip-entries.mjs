// SPDX-License-Identifier: AGPL-3.0-only
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { crc32, inflateRawSync } from 'node:zlib'

// Read only small, comment-free ZIP32 archives generated in this test.
// No extraction to disk. Compare both STORE and DEFLATE results independently.
export function zipEntries(path, count) {
  const archive = readFileSync(path)
  const u16 = (i) => archive.readUInt16LE(i)
  const u32 = (i) => archive.readUInt32LE(i)
  const end = archive.length - 22
  assert.equal(u32(end), 0x06054b50)
  assert.equal(u16(end + 10), count + 1)
  let cursor = u32(end + 16)
  const entries = new Map()
  for (let i = 0; i <= count; i++) {
    assert.equal(u32(cursor), 0x02014b50)
    const method = u16(cursor + 10)
    const compressed = u32(cursor + 20)
    const nameLength = u16(cursor + 28)
    const name = archive.toString('utf8', cursor + 46, cursor + 46 + nameLength)
    assert(!entries.has(name))
    const local = u32(cursor + 42)
    assert.equal(u32(local), 0x04034b50)
    assert.equal(u16(local + 8), method)
    assert.equal(archive.toString('utf8', local + 30, local + 30 + u16(local + 26)), name)
    const start = local + 30 + u16(local + 26) + u16(local + 28)
    const payload = archive.subarray(start, start + compressed)
    assert(method === 0 || method === 8)
    const data = method === 8 ? inflateRawSync(payload, { maxOutputLength: 16384 }) : payload
    assert.equal(data.length, u32(cursor + 24))
    assert.equal(crc32(data), u32(cursor + 16))
    entries.set(name, { method, data })
    cursor += 46 + nameLength + u16(cursor + 30) + u16(cursor + 32)
  }
  assert.equal(cursor, end)
  assert(entries.has('manifest.json'))
  return entries
}
