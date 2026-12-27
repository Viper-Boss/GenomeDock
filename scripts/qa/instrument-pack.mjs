// SPDX-License-Identifier: AGPL-3.0-only
// Run against the current local server and Web build. All files are synthetic.
import assert from 'node:assert/strict'
import { createHash } from 'node:crypto'
import { existsSync, mkdirSync, readdirSync, readFileSync, statSync, writeFileSync } from 'node:fs'
import { basename, dirname, join, resolve } from 'node:path'
import { connect, digest, run, workspace } from './local-session.mjs'
import { zipEntries } from './zip-entries.mjs'
import { archiveChecks, capture } from './archive-checks.mjs'

let stage = 'environment'
const step = (label) => {
  stage = label
}

// Independently reconstruct the versioned inventory receipt in bytewise
// path order, including nested UTF-8 names. Count and lengths use u64 BE.
function inventoryDigest(inputs) {
  const sha = createHash('sha256')
  const number = (n) => {
    const buf = Buffer.alloc(8)
    buf.writeBigUInt64BE(BigInt(n))
    sha.update(buf)
  }
  sha.update('GenomeDock\0instrument-inventory\0v1\0')
  number(inputs.size)
  const entries = [...inputs].map(([name, path]) => [Buffer.from(name.slice('data/'.length)), path])
  for (const [relative, path] of entries.sort(([a], [b]) => Buffer.compare(a, b))) {
    number(relative.length)
    sha.update(relative)
    number(statSync(path).size)
    sha.update(Buffer.from(digest(path), 'hex'))
  }
  return sha.digest('hex')
}

function verifyZip(output, inputs, reference) {
  const archive = zipEntries(output, inputs.size)
  const files = []
  for (const [entry, { method, data }] of archive) {
    if (entry === 'manifest.json') continue
    const path = inputs.get(entry)
    assert(path)
    assert.equal(method, /\.(bcl|fast5|slow5)$/i.test(entry) ? 8 : 0)
    assert.deepEqual(data, readFileSync(path))
    files.push({ index: files.length, bytes: data.length, sha256: digest(path) })
  }
  assert.deepEqual(JSON.parse(archive.get('manifest.json').data.toString('utf8')), {
    schema: 1,
    layout: 'instrument',
    files,
    reference,
  })
}

async function main() {
  const session = workspace()
  const { pub, root } = session
  const shots = process.env.GD_QA_SHOTS ? resolve(process.env.GD_QA_SHOTS) : null
  if (shots) mkdirSync(shots, { recursive: true })
  step('synthetic instrument files')
  const source = join(pub, 'Demo-Source')
  const target = join(pub, 'Demo-Output')
  mkdirSync(target)
  const inputs = new Map()
  const originals = new Map()
  const checkOriginals = () => {
    for (const [path, hash] of originals) assert.equal(digest(path), hash)
  }
  const add = (name, included = true) => {
    const path = join(source, name)
    mkdirSync(dirname(path), { recursive: true })
    // Arbitrary bytes. The archive path must never require a signal parser.
    writeFileSync(path, Buffer.from([0, 255, originals.size, 1, 0, 9]), { flag: 'wx' })
    originals.set(path, digest(path))
    if (included) inputs.set('data/' + name, path)
  }
  add('Lane1/Demo-A.bcl')
  add('Lane2/Demo-A.bcl')
  add('Lane2/Demo-B.cbcl')
  add('Lane2/Demo-C.bcl.gz')
  add('示例/Demo-D.POD5')
  add('Demo-E.fast5')
  add('Demo-F.blow5')
  add('Demo-G.txt', false)
  add('.Demo-H.fast5', false)
  add('.hidden/Demo-I.pod5', false)
  // Exercise non-canonical case on Windows volumes when aliases resolve.
  const alias = join(pub, 'demo-SOURCE')
  const directory = process.platform === 'win32' && existsSync(alias) ? alias : source
  const fasta = join(pub, 'Demo-synthetic.fa')
  const sequence = 'ACTG'.repeat(32)
  writeFileSync(fasta, '>demo\n' + sequence + '\n')
  originals.set(fasta, digest(fasta))
  const reference = { sha256: digest(fasta), sequence_count: 1, bases: sequence.length, assembly: null }
  const { ctx, api, base, completed, externalRequests } = await connect(session, {}, step, 'zh-CN')
  const { low_water_bytes } = await api('/settings/storage')
  step('verified reference')
  const imported = await api('/references/import', { path: fasta, name: 'Demo' })
  await completed(imported.job.id)
  const ref = imported.reference.id
  const page = await ctx.newPage()
  const checks = archiveChecks({ page, base, api, pub, root, step })
  page.setDefaultTimeout(12000)
  const get = (s) => page.locator(s)
  const form = get('.instrument'),
    summary = get('#instrument-summary'),
    start = get('#instrument-start'),
    confirm = get('#instrument-confirm')
  const result = get('#read-pack-result')
  const post = (path) =>
    page.waitForResponse((r) => r.request().method() === 'POST' && r.url() === base + '/api/v1/' + path)
  const privateText = (text) =>
    text.includes(basename(root)) ||
    text.toLowerCase().includes(basename(source).toLowerCase()) ||
    [...originals.keys()].some((path) => text.includes(basename(path)))
  let errors = 0,
    probes = 0,
    scans = 0
  page.on('download', () => errors++)
  page.on('pageerror', () => errors++)
  page.on('request', (req) => {
    if (privateText(decodeURI(req.url()))) errors++
    if (req.url().endsWith('/instrument/preview')) scans++
    if (req.url() === base + '/api/v1/archive/space') probes++
  })
  page.on('console', (message) => {
    if (privateText(message.text())) errors++
  })
  const fit = async (node) => {
    for (const width of [390, 1380]) {
      await page.setViewportSize({ width, height: 960 })
      await node.evaluate(
        () => new Promise((ok) => requestAnimationFrame(() => requestAnimationFrame(() => ok()))),
      )
      assert(
        await node.evaluate(
          (el) =>
            el.scrollWidth <= el.clientWidth + 1 && document.documentElement.scrollWidth <= innerWidth + 1,
        ),
      )
    }
  }
  const screenshot = async (node, label) => {
    if (!shots) return
    const text = await node.innerText()
    assert(!privateText(text) && !/[a-f0-9]{64}/i.test(text))
    // Both absolute paths are in input values, not innerText. Redact the inputs too.
    const mask = node === form ? [get('#instrument-source'), get('#instrument-output')] : []
    const image = await capture(node, { mask, maskColor: '#dce8f7' })
    writeFileSync(join(shots, 'instrument-' + label + '.png'), image, { flag: 'wx' })
  }
  const scan = async () => {
    const [response] = await Promise.all([post('instrument/preview'), get('#instrument-scan').click()])
    assert.equal(response.status(), 200)
    assert.deepEqual(response.request().postDataJSON(), { directory })
    const data = await response.json()
    const size = [...inputs.values()].reduce((sum, path) => sum + statSync(path).size, 0)
    const formats = { bcl: 2, cbcl: 1, 'bcl.gz': 1, pod5: 1, fast5: 1, blow5: 1 }
    if (inputs.size === 8) formats.slow5 = 1
    assert.match(data.fingerprint, /^[a-f0-9]{64}$/)
    assert.deepEqual(data, {
      files: inputs.size,
      bytes: size,
      skipped: 3,
      skip_reasons: { hidden: 2, links_or_special: 0, unsupported: 1, excluded: 0 },
      formats,
      fingerprint: data.fingerprint,
      estimated_output_bytes: size + Math.ceil(size / 50) + 1024 * inputs.size + 16 * 1024 ** 2,
    })
    await summary.waitFor()
    assert.deepEqual((await summary.locator('dd').allTextContents()).slice(0, 2), [String(inputs.size), '3'])
    assert.deepEqual(await summary.locator('.reasons dt').allTextContents(), ['隐藏或系统项', '不支持的格式'])
    assert.deepEqual(await summary.locator('.reasons dd').allTextContents(), ['2', '1'])
    assert((await summary.innerText()).includes('内部文件未计数'))
    assert(!privateText(await summary.innerText()))
    assert.equal(await summary.locator('.formats li').count(), Object.keys(formats).length)
    assert(!(await form.innerText()).includes(data.fingerprint))
    assert(!(await confirm.isChecked()) && (await start.isDisabled()))
    return data
  }
  step('preview and destination boundary')
  await page.goto(base + '/personal', { waitUntil: 'domcontentloaded' })
  const options = get('[data-test=archive-options]')
  await options.waitFor()
  await fit(options)
  assert.equal(await get('[data-test=delivery-reads]').getAttribute('href'), '/convert?kind=reads_pack')
  await screenshot(options, 'choices')
  await get('[data-test=delivery-instrument]').focus()
  await page.keyboard.press('Enter')
  await page.waitForURL(base + '/convert?kind=instrument_zip')
  assert.equal(await get('#instrument-source').inputValue(), '')
  assert.equal(scans, 0)
  assert.equal(probes, 0)
  console.log('PASS keyboard selection of instrument ZIP, no automatic scan or path selection')
  await get('#instrument-source').fill(directory)
  assert(await start.isDisabled())
  const before = await scan()
  await get('#instrument-output').fill(join(source, 'Lane1'))
  assert(await confirm.isDisabled())
  await get('#instrument-output').fill(target)
  await get('#instrument-ref').selectOption(ref)
  await confirm.check()
  step('source changed after preview')
  add('示例/Demo-J.slow5')
  const [conflict] = await Promise.all([post('jobs'), start.click()])
  assert.equal(conflict.status(), 409)
  assert.equal((await conflict.json()).code, 'CONFLICT')
  await form.locator('[role=alert]').filter({ hasText: '重新扫描' }).waitFor()
  assert.equal(scans, 1)
  assert.equal(await summary.count(), 0)
  assert((await start.isDisabled()) && (await confirm.isDisabled()) && !(await confirm.isChecked()))
  assert(!privateText(await form.innerText()))
  assert.deepEqual(readdirSync(target), [])
  checkOriginals()
  console.log('PASS nested output guard, changed folder rejected, explicit rescan required')
  step('rescan, confirmation and layout')
  const preview = await scan()
  assert.notEqual(preview.fingerprint, before.fingerprint)
  assert.equal(await get('#instrument-ref').inputValue(), ref)
  await confirm.check()
  await fit(form)
  await screenshot(form, 'form')
  step('explicit output space check without instrument source, fingerprint or reference')
  const space = get('#archive-space-result')
  assert.equal(probes, 0)
  assert.equal(await space.count(), 0)
  const [probe] = await Promise.all([post('archive/space'), get('#archive-space-check').click()])
  assert.equal(probe.status(), 200)
  assert.equal(probes, 1)
  const needed = preview.estimated_output_bytes
  assert.deepEqual(probe.request().postDataJSON(), {
    items: [{ kind: 'instrument_zip', output_dir: target, estimated_output_bytes: needed }],
  })
  const snapshot = await probe.json()
  const free = snapshot.groups[0].available_bytes
  assert(Number.isSafeInteger(free) && free >= 0)
  assert.deepEqual(snapshot, {
    low_water_bytes,
    groups: [
      {
        rows: [0],
        grouped: true,
        available_bytes: free,
        needed_bytes: needed,
        shortfall_bytes: Math.max(0, needed + low_water_bytes - free),
      },
    ],
  })
  await space.locator('.volume').waitFor()
  const html = await space.innerHTML()
  assert(!privateText(html) && !html.includes(preview.fingerprint) && !html.includes(basename(target)))
  assert(await confirm.isChecked())
  assert.equal(scans, 2)
  assert.deepEqual(readdirSync(target), [])
  step('confirmed submission')
  const [response] = await Promise.all([post('jobs'), start.click()])
  assert.equal(response.status(), 200)
  assert.equal(scans, 2)
  const req = response.request().postDataJSON()
  assert.deepEqual(req.instrument, { directory, fingerprint: preview.fingerprint, confirmed: true })
  assert.equal(req.kind, 'instrument_zip')
  assert.equal(req.reference_id, ref)
  assert.equal(req.output_dir, target)
  assert.equal(req.output_name, null)
  const { id } = await response.json()
  await page.waitForURL(base + '/jobs?id=' + id)
  step('instrument job completion')
  const job = await completed(id)
  const output = join(target, 'instrument.zip')
  await checks.pathCheck(response, job, output, [source, target, ...originals.keys()])
  assert.deepEqual(readdirSync(target), ['instrument.zip'])
  assert.equal(job.kind, 'instrument_zip')
  assert.equal(job.params.reference_id, ref)
  assert.equal(job.params.estimated_output_bytes, preview.estimated_output_bytes)
  assert.equal(job.params.estimated_output_bytes, snapshot.groups[0].needed_bytes)
  assert(!JSON.stringify(job).toLowerCase().includes(basename(source).toLowerCase()))
  const hash = digest(output)
  step('result and reference')
  assert.deepEqual(job.result, {
    file_count: preview.files,
    inventory_sha256: inventoryDigest(inputs),
    formats: preview.formats,
    skipped: preview.skipped,
    input_bytes: preview.bytes,
    bytes: statSync(output).size,
    sha256: hash,
    reference,
  })
  step('archive paths, manifest and checksums')
  verifyZip(output, inputs, reference)
  checkOriginals()
  console.log('PASS 7 formats, nested duplicate names, hidden items excluded, original bytes and manifest')
  step('task details and collapsed digests')
  await result.waitFor()
  assert.equal(await result.locator('details[open]').count(), 0)
  assert(!/[a-f0-9]{64}/i.test(await result.innerText()))
  await screenshot(result, 'result')
  await result.locator('details summary').click()
  for (const [name, sha] of Object.entries({ output: hash, reference: reference.sha256 }))
    assert((await result.locator('[data-hash="' + name + '"]').innerText()).includes(sha))
  assert(!privateText(await result.innerText()))
  await fit(result)
  await result.locator('details summary').click()
  await checks.extracted(job, output, [...inputs.keys()])
  checkOriginals()
  await checks.verify(job, output, true)
  step('duplicate output without reference')
  await page.goto(base + '/convert?kind=instrument_zip', { waitUntil: 'domcontentloaded' })
  await get('#instrument-source').fill(directory)
  await get('#instrument-output').fill(target)
  await scan()
  await confirm.check()
  const [duplicate] = await Promise.all([post('jobs'), start.click()])
  assert.equal(duplicate.status(), 409)
  assert.equal((await duplicate.json()).code, 'OUTPUT_EXISTS')
  await form.locator('[role=alert]').filter({ hasText: '同名 ZIP 已存在' }).waitFor()
  assert.equal(digest(output), hash)
  assert(!(await confirm.isChecked()))
  step('custom name, reference omitted')
  const alternate = 'Demo-Copy.zip'
  await get('#instrument-name').fill(alternate)
  assert(await start.isDisabled())
  await confirm.check()
  const [copy] = await Promise.all([post('jobs'), start.click()])
  assert.equal(copy.status(), 200)
  assert.equal(copy.request().postDataJSON().reference_id, null)
  const copyId = (await copy.json()).id
  await page.waitForURL(base + '/jobs?id=' + copyId)
  const second = await completed(copyId)
  await checks.pathCheck(copy, second, join(target, alternate))
  assert.deepEqual(readdirSync(target).sort(), [alternate, 'instrument.zip'].sort())
  assert.equal(second.result.reference, null)
  assert.equal(second.result.sha256, digest(join(target, alternate)))
  verifyZip(join(target, alternate), inputs, null)
  await result.waitFor()
  await result.locator('details summary').click()
  assert.equal(await result.locator('[data-hash="reference"]').count(), 0)
  assert.equal(digest(output), hash)
  checkOriginals()
  console.log('PASS output conflict guard, custom archive without reference and original file hashes')
  assert.equal(probes, 1)
  assert.equal(errors, 0)
  assert.equal(externalRequests(), 0)
  console.log('PASS instrument archive, verified reference, local browser, responsive layout and privacy')
}
await run('instrument-pack', main, () => stage)
