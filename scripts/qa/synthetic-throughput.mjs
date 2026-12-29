// SPDX-License-Identifier: AGPL-3.0-only
// Synthetic I/O smoke benchmark. Never accept a data path or an existing server.
// See SYNTHETIC_THROUGHPUT.md for scope, dependencies and measurement limits.
import assert from 'node:assert/strict'
import { execFileSync } from 'node:child_process'
import { appendFileSync, lstatSync, mkdirSync, readFileSync, readdirSync, statfsSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { setTimeout as wait } from 'node:timers/promises'
import { gunzipSync } from 'node:zlib'
import { connect, digest, run, workspace } from './local-session.mjs'
import { fixtures, length } from './read-fixtures.mjs'

const pairs = 32_768
const MiB = 1024 ** 2
const sampleMs = 25
const pollMs = 50
let stage = 'settings'
const step = (label) => (stage = label)

function tool({ samtools, pub, env }, ...args) {
  return execFileSync(samtools, args, {
    cwd: pub,
    env,
    windowsHide: true,
    timeout: 60_000,
    encoding: 'utf8',
    stdio: ['ignore', 'pipe', 'ignore'],
    maxBuffer: 4096,
  }).trim()
}

// Fixed artificial reference, two repeated positions, deterministic qualities.
// This is deliberately unlike biological coverage or a real read distribution.
function synthetic(session) {
  const { pub } = session
  const {
    refs: [ref],
  } = fixtures(pub)
  const sam = join(pub, 'Synthetic.sam')
  const cram = join(pub, 'Synthetic.cram')
  writeFileSync(sam, '@HD\tVN:1.6\tSO:coordinate\n@SQ\tSN:chrDemo\tLN:' + ref.bases.length + '\n', { flag: 'wx' })
  let seed = 17
  const quality = Buffer.alloc(length)
  for (const [flags, start, next, span] of [
    [99, 101, 401, 450],
    [147, 401, 101, -450],
  ]) {
    const seq = ref.bases.slice(start - 1, start - 1 + length)
    const mapping = [flags, 'chrDemo', start, 60, length + 'M', '=', next, span, seq].join('\t')
    let batch = ''
    for (let n = 0; n < pairs; n++) {
      for (let i = 0; i < length; i++) {
        seed = (Math.imul(1664525, seed) + 1013904223) >>> 0
        quality[i] = 58 + (seed >>> 28)
      }
      batch += 'synthetic' + n + '\t' + mapping + '\t' + quality.toString('ascii') + '\n'
      if ((n + 1) % 1024 === 0 || n === pairs - 1) {
        appendFileSync(sam, batch)
        batch = ''
      }
    }
  }
  tool(session, 'faidx', ref.path)
  tool(session, 'view', '--no-PG', '-C', '-T', ref.path, '-o', cram, sam)
  tool(session, 'quickcheck', cram)
  const bytes = lstatSync(cram).size
  assert(bytes > 0 && bytes <= 32 * MiB)
  const originals = [sam, ref.path, cram]
  const before = originals.map(digest)
  return { ref: ref.path, cram, bytes, unchanged: () => assert.deepEqual(originals.map(digest), before) }
}

// Sum only regular files in this job's new, flat output directory. The
// default temp directory is the output directory. Never follow links.
function sample(dir) {
  const files = readdirSync(dir)
  let bytes = 0
  for (const name of files) {
    const item = lstatSync(join(dir, name))
    assert(item.isFile() && !item.isSymbolicLink())
    bytes += item.size
  }
  assert(bytes <= 256 * MiB)
  return bytes
}

function verifyFastq(path, expected) {
  const data = gunzipSync(readFileSync(path), { maxOutputLength: 16 * MiB })
  if (!expected) return assert.equal(data.length, 0)
  const lines = data.toString('ascii').split('\n')
  assert.equal(lines.length, expected * 4 + 1)
  assert.equal(lines.pop(), '')
  const seen = new Set()
  for (let i = 0; i < lines.length; i += 4) {
    const name = /^@synthetic(\d+)$/.exec(lines[i])
    assert(name && Number(name[1]) < expected)
    seen.add(Number(name[1]))
    assert.equal(lines[i + 1].length, length)
    assert.equal(lines[i + 2], '+')
    assert.equal(lines[i + 3].length, length)
  }
  assert.equal(seen.size, expected)
}

function verify(session, dir, bam) {
  if (bam) {
    const output = join(dir, 'Decoded.bam')
    assert.deepEqual(readdirSync(dir).sort(), ['Decoded.bam', 'Decoded.bam.bai'])
    tool(session, 'quickcheck', output)
    // An indexed region count also verifies that the published BAI is usable.
    assert.equal(tool(session, 'view', '-c', output, 'chrDemo'), String(2 * pairs))
  } else {
    const names = ['R1', 'R2', 'other', 'singleton'].map((suffix) => 'Decoded_' + suffix + '.fastq.gz')
    assert.deepEqual(readdirSync(dir).sort(), names)
    names.forEach((name, i) => verifyFastq(join(dir, name), i < 2 ? pairs : 0))
  }
}

async function measure(session, api, fixture, file, reference, kind) {
  const bam = kind === 'cram_to_bam'
  const dir = join(session.pub, kind)
  mkdirSync(dir)
  step(kind + ' submission')
  let peak = 0,
    samples = 0,
    missed = 0,
    failure = false
  const observe = () => {
    try {
      peak = Math.max(peak, sample(dir))
      samples++
    } catch (error) {
      // A staged file may be published or removed between readdir and lstat.
      if (error.code === 'ENOENT') missed++
      else failure = true
    }
  }
  const timer = setInterval(observe, sampleMs)
  const start = performance.now()
  let submitted, elapsed
  try {
    submitted = await api('/jobs', {
      kind,
      file_id: file,
      reference_id: reference,
      threads: 1,
      output_dir: dir,
      output_name: bam ? 'Decoded.bam' : 'Decoded.fastq.gz',
      create_index: bam,
      quickcheck_after: bam,
    })
    step(kind + ' completion')
    for (;;) {
      const job = await api('/jobs/' + submitted.id)
      assert(!failure && performance.now() - start < 120_000)
      if (job.state === 'completed') break
      assert(!['failed', 'interrupted', 'cancelled'].includes(job.state))
      await wait(pollMs)
    }
    elapsed = performance.now() - start
  } finally {
    clearInterval(timer)
  }
  step(kind + ' verification')
  const finalBytes = sample(dir)
  peak = Math.max(peak, finalBytes)
  verify(session, dir, bam)
  fixture.unchanged()
  const estimated = submitted.params.estimated_output_bytes
  assert(Number.isSafeInteger(estimated) && estimated > 0)
  assert.equal(submitted.params.threads, 1)
  return {
    operation: kind,
    elapsed_ms: Math.round(elapsed),
    input_mib_per_second: Number((((fixture.bytes / MiB) * 1000) / elapsed).toFixed(3)),
    estimated_output_bytes: estimated,
    final_bytes: finalBytes,
    observed_peak_bytes: peak,
    sample_count: samples,
    missed_samples: missed,
    estimate_minus_final_bytes: estimated - finalBytes,
    estimate_minus_observed_peak_bytes: estimated - peak,
    verified_records: 2 * pairs,
  }
}

async function benchmark() {
  assert.equal(process.argv.length, 2)
  const session = workspace()
  const { bavail, bsize } = statfsSync(session.pub)
  assert(bavail * bsize >= 6 * 1024 * MiB)
  step('synthetic fixture')
  const fixture = synthetic(session)
  const { api, completed, externalRequests } = await connect(session, {}, step)
  step('isolated service')
  const storage = await api('/settings/storage')
  assert.equal(storage.temp_dir, '')
  const about = await api('/about')
  assert(about.engines.samtools.ok)
  step('synthetic reference')
  const imported = await api('/references/import', { path: fixture.ref })
  await completed(imported.job.id)
  step('synthetic registration')
  const { registered, errors } = await api('/files/register', { paths: [fixture.cram] })
  assert.equal(errors.length, 0)
  assert.equal(registered.length, 1)
  assert.equal(registered[0].format, 'cram')
  assert.equal(registered[0].sort_order, 'coordinate')
  assert.equal(registered[0].byte_size, fixture.bytes)
  const results = []
  for (const kind of ['cram_to_bam', 'to_fastq']) {
    results.push(await measure(session, api, fixture, registered[0].id, imported.reference.id, kind))
  }
  assert.equal(externalRequests(), 0)
  const version = (value) =>
    typeof value === 'string' && /^\d{1,3}\.\d{1,3}(?:\.\d{1,3})?$/.test(value) ? value : null
  return {
    benchmark: 'GenomeDock.SyntheticThroughput.1',
    synthetic_only: true,
    not_a_30x_estimate: true,
    platform: ['win32', 'linux'].includes(process.platform) ? process.platform : null,
    app_version: version(about.version),
    samtools_version: version(about.engines.samtools.version),
    pairs,
    bases_per_read: length,
    input_bytes: fixture.bytes,
    threads_per_tool: 1,
    sample_interval_ms: sampleMs,
    poll_delay_ms: pollMs,
    memory_peak_bytes: null,
    space_scope: 'job_output_directory_logical_bytes',
    originals_unchanged: true,
    results,
  }
}

let report
await run(
  'synthetic-throughput',
  async () => {
    report = await benchmark()
  },
  () => stage,
)
if (!process.exitCode && report) console.log(JSON.stringify(report, null, 2))
