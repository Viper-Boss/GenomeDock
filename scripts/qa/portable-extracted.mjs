// SPDX-License-Identifier: AGPL-3.0-only
// A new profile can check files against an independently saved receipt.
// Both profiles and all input files in this suite are disposable and synthetic.
import assert from 'node:assert/strict'
import { readFileSync, mkdirSync, writeFileSync, readdirSync } from 'node:fs'
import { basename, dirname, join, resolve } from 'node:path'
import { capture } from './archive-checks.mjs'
import { connect, digest, freshWorkspace, run, workspace } from './local-session.mjs'
import { fixtures } from './read-fixtures.mjs'
import { zipEntries } from './zip-entries.mjs'

const shots = process.env.GD_QA_SHOTS && resolve(process.env.GD_QA_SHOTS)
const receiptFile = 'GenomeDock-extracted.json'
const hash = /[a-f0-9]{64}/i
const noLeaks = (text, names) => {
  const lower = text.toLowerCase()
  for (const name of names) assert(!lower.includes(name.toLowerCase()))
  assert(!hash.test(lower))
}
let stage = 'setup'
const step = (s) => {
  stage = s
}
async function saveDownload(page, click, name) {
  const [download] = await Promise.all([page.waitForEvent('download'), click.click()])
  assert.equal(download.suggestedFilename(), name)
  assert(download.url().startsWith('blob:'))
  const data = readFileSync(await download.path())
  await download.delete()
  return data
}
async function source() {
  const session = workspace()
  const { root, pub } = session
  const { groups } = fixtures(pub)
  const { ctx, api, base, completed, externalRequests } = await connect(session, {}, step, 'en')
  const page = await ctx.newPage()
  page.setDefaultTimeout(12000)
  const get = (s) => page.locator(s)
  const plans = []
  for (const group of groups) {
    const paths = group.inputs.map((i) => i.path)
    const ids = []
    for (const path of paths) {
      const {
        registered: [file],
      } = await api('/files/register', { paths: [path] })
      ids.push(file.id)
    }
    plans.push({
      name: group.paired ? 'Hidden-paired.zip' : 'Hidden-single.zip',
      paths,
      entries: group.inputs.map((i) => i.manifest.entry),
      request: { kind: 'reads_zip', file_id: ids[0], second_file_id: ids[1] ?? null },
    })
  }
  const directory = join(pub, 'Run-sentinel')
  const inputs = ['Lane-A/Secret-raw.bcl', 'Lane-B/Hidden-signal.pod5']
  const paths = inputs.map((s, i) => {
    const p = join(directory, s)
    mkdirSync(dirname(p), { recursive: true })
    writeFileSync(p, Buffer.from(i ? '' : 'Synthetic payload'), { flag: 'wx' })
    return p
  })
  writeFileSync(join(directory, 'notes.txt'), 'skipped', { flag: 'wx' })
  const preview = await api('/instrument/preview', { directory })
  plans.push({
    name: 'Private-run.zip',
    paths,
    entries: inputs.map((x) => 'data/' + x),
    request: {
      kind: 'instrument_zip',
      instrument: { directory, confirmed: true, fingerprint: preview.fingerprint },
    },
  })
  const packs = []
  let errors = 0,
    downloads = 0
  page.on('pageerror', () => errors++)
  page.on('download', () => downloads++)
  for (const { name, paths, entries, request } of plans) {
    const before = paths.map(digest)
    step('source ' + request.kind + ' ' + entries.length)
    const job = await completed((await api('/jobs', { ...request, output_dir: pub, output_name: name })).id)
    const path = join(pub, name)
    const archive = readFileSync(path)
    await page.goto(base + '/jobs?id=' + job.id, { waitUntil: 'domcontentloaded' })
    await get('#read-pack-result details summary').click()
    await get('#extracted-export').click()
    await get('#extracted-export-cancel').click()
    assert.equal(downloads, packs.length * 2)
    const extractedNotice = get('#extracted-export-requested[role="status"]')
    assert.equal(await extractedNotice.count(), 0)
    await get('#extracted-export').click()
    const data = await saveDownload(page, get('#extracted-export-confirm'), receiptFile)
    await extractedNotice.waitFor()
    assert((await extractedNotice.innerText()).includes('Save requested for ' + receiptFile))
    assert(data.length <= 4096)
    const raw = data.toString('utf8')
    const record = JSON.parse(raw)
    assert.equal(raw, JSON.stringify(record) + '\n')
    assert.equal(record.format, 'GenomeDock-extracted-v1')
    assert.equal(record.archive_sha256, digest(path))
    assert.equal(record.archive_bytes, archive.length)
    assert.equal(record.kind, request.kind)
    assert.equal(
      record.input_bytes,
      paths.reduce((n, p) => n + readFileSync(p).length, 0),
    )
    for (const hidden of [
      basename(root),
      basename(directory),
      name,
      ...paths.map((p) => basename(p)),
      job.id,
    ])
      assert(!raw.includes(hidden))
    if (request.kind === 'reads_zip') {
      assert.deepEqual(
        record.files,
        entries.map((entry, i) => ({ entry, bytes: readFileSync(paths[i]).length, sha256: before[i] })),
      )
    } else {
      assert.equal(record.file_count, 2)
      assert.equal(record.skipped, 1)
      assert.equal(record.inventory_sha256, job.result.inventory_sha256)
      assert.deepEqual(record.formats, { bcl: 1, pod5: 1 })
    }
    await get('#pack-export').click()
    const sums = await saveDownload(page, get('#pack-export-confirm'), 'SHA256SUMS.txt')
    assert.equal(sums.toString(), digest(path) + '  ' + name + '\n')
    assert.deepEqual(paths.map(digest), before)
    packs.push({ name, archive, entries, sums, data })
  }
  assert.equal(downloads, packs.length * 2)
  assert.equal(externalRequests(), 0)
  assert.equal(errors, 0)
  console.log('PASS independent exports for single, paired and instrument ZIP without private metadata')
  return packs
}

// Write only predetermined fixture names, never paths read from an archive.
// Include an invalid manifest sentinel to prove it is not used as evidence.
function restore(pub, { name, archive, entries }, number) {
  const zip = join(pub, name)
  writeFileSync(zip, archive, { flag: 'wx' })
  const contents = zipEntries(zip, entries.length)
  const base = join(pub, 'New-local-' + number)
  const instrument = entries[0].startsWith('data/')
  const dir = instrument ? join(base, 'data') : base
  const files = entries.map((entry) => {
    const path = join(base, entry)
    mkdirSync(dirname(path), { recursive: true })
    writeFileSync(path, contents.get(entry).data, { flag: 'wx' })
    return path
  })
  const ignored = join(dir, 'manifest.json')
  writeFileSync(ignored, 'not a checksum baseline', { flag: 'wx' })
  const snapshot = () =>
    [...files, ignored, zip].map(digest).concat(readdirSync(dir, { recursive: true }).sort())
  return { zip, dir, files, snapshot, instrument, ignored }
}

async function main() {
  const packs = await source()
  const session = await freshWorkspace()
  const { pub, root } = session
  const { ctx, base, api, completed, externalRequests } = await connect(session, {}, step, 'zh-CN')
  const page = await ctx.newPage()
  page.setDefaultTimeout(13000)
  const get = (s) => page.locator(s)
  const select = async (id, path) => {
    await get(id).click()
    await get('#picker-path').fill(path)
    await get('.modal .mf .primary').click()
  }
  const post = () =>
    page.waitForResponse((r) => r.url() === base + '/api/v1/jobs' && r.request().method() === 'POST')
  const privateNames = [
    basename(root),
    ...packs.map((p) => p.name),
    'Secret-raw',
    'Hidden-signal',
    'New-local-',
    receiptFile + '?',
  ]
  let errors = 0,
    sent = 0
  page.on('pageerror', () => errors++)
  page.on('download', () => errors++)
  page.on('request', (req) => {
    try {
      noLeaks(decodeURI(req.url()), privateNames)
    } catch {
      errors++
    }
    if (req.url().endsWith('/archive-path')) errors++
    if (req.url() === base + '/api/v1/jobs' && req.method() === 'POST') sent++
  })
  const load = async (selector, name, buffer) =>
    get(selector).setInputFiles({
      name,
      mimeType: name.endsWith('.json') ? 'application/json' : 'text/plain',
      buffer,
    })
  async function panel(selector, shot) {
    const node = get(selector)
    await node.waitFor()
    for (const width of [320, 768, 1380]) {
      await page.setViewportSize({ width, height: 960 })
      await node.evaluate(async () => {
        await document.fonts.ready
        await new Promise((ok) => requestAnimationFrame(() => requestAnimationFrame(ok)))
      })
      assert(
        await node.evaluate(
          (el) =>
            el.scrollWidth <= el.clientWidth + 1 && document.documentElement.scrollWidth <= innerWidth + 1,
        ),
      )
      noLeaks(await node.innerText(), privateNames)
    }
    if (shots && shot) {
      mkdirSync(shots, { recursive: true })
      writeFileSync(join(shots, 'transfer-' + shot + '.png'), await capture(node), { flag: 'wx' })
    }
  }
  assert.equal((await api('/jobs?group=archive')).items.length, 0)
  for (const [i, pack] of packs.entries()) {
    step('verify archive on empty installation ' + i)
    const { zip, dir, files, snapshot, instrument, ignored } = restore(pub, pack, i)
    const original = snapshot()
    await page.goto(base + '/convert?kind=pack_verify', { waitUntil: 'domcontentloaded' })
    await load('#portable-file', 'SHA256SUMS.txt', pack.sums)
    await get('[data-test=portable-ready]').waitFor()
    await select('#portable-pick', zip)
    await get('#portable-consent').check()
    const [saved] = await Promise.all([post(), get('#portable-start').click()])
    assert.equal(saved.status(), 200)
    const baseId = (await saved.json()).id
    const checked = await completed(baseId)
    assert.equal(checked.result.index_bytes, 0)
    await get('#pack-verified[data-code=match]').waitFor()
    assert.match(await get('[data-test=checked-scope]').innerText(), /尚未核对解包/)
    const receipt = JSON.parse(pack.data.toString())
    const open = async (buffer, shot) => {
      const start = get('#portable-extracted-start')
      if ((await get('#portable-extracted-toggle').getAttribute('aria-expanded')) !== 'true')
        await get('#portable-extracted-toggle').click()
      await load('#portable-extracted-file', receiptFile, buffer)
      await get('#portable-extracted-ready').waitFor()
      assert(await start.isDisabled())
      await select('#portable-extracted-pick', dir)
      await get('#portable-extracted-selected').waitFor()
      assert(await start.isDisabled())
      await get('#portable-extracted-confirm').check()
      if (shot) await panel('.recovery', shot)
      return start
    }
    if (i === 0) {
      step('reject a manifest locally and a forged ZIP binding on the service')
      const before = sent
      await get('#portable-extracted-toggle').click()
      await load('#portable-extracted-file', 'manifest.json', readFileSync(ignored))
      await get('#portable-extracted-error').waitFor()
      assert.equal(sent, before)
      assert.equal(await get('#portable-extracted-pick').count(), 0)
      const foreign = { ...receipt, archive_sha256: 'f'.repeat(64) }
      const start = await open(Buffer.from(JSON.stringify(foreign) + '\n'))
      const [refused] = await Promise.all([post(), start.click()])
      assert.equal(refused.status(), 409)
      assert.equal((await refused.json()).code, 'CONFLICT')
      await get('#portable-extracted-error').waitFor()
      assert.equal((await api('/jobs?group=archive')).items.length, 1)
      assert.deepEqual(snapshot(), original)
      await get('#portable-extracted-toggle').click()
    }
    for (const ok of [true, false]) {
      step('select transferred receipt and folder ' + i + ' ' + ok)
      if (!ok) {
        const data = readFileSync(files[0])
        data[0] ^= 1
        writeFileSync(files[0], data)
      }
      const expected = snapshot()
      const before = sent
      const start = await open(pack.data, ok && instrument ? 'folder' : '')
      assert.equal(sent, before)
      const [reply] = await Promise.all([post(), start.click()])
      step('submit transferred receipt ' + i + ' ' + ok)
      assert.equal(reply.status(), 200)
      const body = reply.request().postDataJSON()
      assert.deepEqual(body.recovered, { source_job_id: baseId, directory: dir, receipt })
      assert.equal(body.kind, 'pack_verify')
      assert(body.client_request_id)
      assert.equal(sent, before + 1)
      const created = await reply.json()
      const result = get('#extract-result')
      await result.waitFor()
      const current = await api('/jobs/' + created.id)
      assert.deepEqual(current.params, {
        recovered: true,
        from_receipt: true,
        source_job_id: baseId,
        source_kind: receipt.kind,
      })
      assert.equal(current.state, ok ? 'completed' : 'failed')
      assert.equal(await result.getAttribute('data-code'), ok ? 'match' : 'mismatch')
      if (ok) {
        assert.equal(current.result.from_receipt, true)
        assert.equal(current.result.verified, true)
        assert.equal(current.result.files, files.length)
        assert.equal(current.result.bytes, receipt.input_bytes)
        assert.equal(current.result.skipped, instrument ? 1 : 0)
        if (instrument) assert.equal(current.result.source_skipped, 1)
        assert.match(await result.innerText(), /未重读 ZIP/)
      } else {
        assert.equal(current.error_code, 'CHECKSUM_FAILED')
        assert(!current.result?.verified)
      }
      step('public responses and source navigation ' + i + ' ' + ok)
      noLeaks(
        JSON.stringify([
          created,
          current,
          await api('/jobs?group=archive'),
          await api('/jobs/' + created.id + '/events'),
        ]),
        privateNames,
      )
      assert.deepEqual(snapshot(), expected)
      await panel('#extract-result', instrument ? (ok ? 'match' : 'mismatch') : '')
      await get('#extract-source').click()
      await page.waitForURL(base + '/jobs?id=' + baseId)
      await get('#portable-extracted-toggle').waitFor()
      assert.equal(await get('#portable-extracted-toggle').getAttribute('aria-expanded'), 'false')
    }
    console.log(
      'PASS ' +
        receipt.kind +
        ' ' +
        files.length +
        ' extracted file(s) checked on a new profile, corruption detected and inputs unchanged',
    )
  }
  assert.equal(errors, 0)
  assert.equal(externalRequests(), 0)
  console.log('PASS no private URLs, no external requests and no implicit exports or extraction')
}
await run('portable-extracted', main, () => stage)
