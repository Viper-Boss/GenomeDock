// SPDX-License-Identifier: AGPL-3.0-only
// Shared assertions for the two synthetic archive suites. Never log paths or API payloads.
import assert from 'node:assert/strict'
import { copyFileSync, mkdirSync, readFileSync, readdirSync, statSync, writeFileSync } from 'node:fs'
import { basename, dirname, join, resolve } from 'node:path'
import { zipEntries } from './zip-entries.mjs'
import { digest } from './local-session.mjs'

function assertHidden(value, names) {
  const text = JSON.stringify(value).toLowerCase()
  for (const name of names) assert(!text.includes(name.toLowerCase()))
}

// The global monitor stays open for four seconds after a job. Avoid capturing
// an overlay (including machine details) instead of the requested panel.
export async function capture(locator, options = {}) {
  await locator.page().locator('aside.monitor').waitFor({ state: 'hidden' })
  return locator.screenshot({ animations: 'disabled', ...options })
}

export function archiveChecks({ page, base, api, pub, root, step }) {
  const get = (s) => page.locator(s)
  const card = get('#read-pack-result')
  const post = (path) =>
    page.waitForResponse((r) => r.request().method() === 'POST' && r.url() === base + '/api/v1' + path)
  let pathRequests = 0
  let approved = 0
  let leaked = false
  const privateNames = [basename(root)]
  const shots = process.env.GD_QA_SHOTS ? resolve(process.env.GD_QA_SHOTS) : null
  async function inspect(node, label) {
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
    const text = await node.innerText()
    assertHidden(text, privateNames)
    assert(!/[a-f0-9]{64}/i.test(text))
    if (shots)
      writeFileSync(join(shots, label + '.png'), await capture(node), {
        flag: 'wx',
      })
  }
  page.on('request', (req) => {
    if (req.url().endsWith('/archive-path')) pathRequests++
    const url = decodeURI(req.url()).toLowerCase()
    if (privateNames.some((name) => url.includes(name.toLowerCase()))) leaked = true
  })
  async function protectedJob(created, job) {
    const { items } = await api('/jobs?group=all&page_size=100')
    const listing = items.find((entry) => entry.id === job.id)
    assert(listing)
    for (const item of [created, job, listing]) {
      assert.equal(item.output_path, null)
      assertHidden(item, privateNames)
      const request = item.params?.request
      if (request) {
        assert(!request.output_dir && !request.output_name && !request.instrument?.directory)
        assert(!request.verification?.copy_path && !request.recovered?.directory)
      }
    }
    assertHidden(await api('/jobs/' + job.id + '/events'), privateNames)
    assert(!leaked)
    assert.equal(pathRequests, approved)
  }
  async function pathCheck(response, job, output, inputs = []) {
    step(job.kind + ' protected list and job responses')
    privateNames.push(basename(output), ...inputs.map((file) => basename(file)))
    await protectedJob(await response.json(), job)
    step(job.kind + ' output path on explicit request only')
    await card.waitFor()
    const toggle = get('#pack-show-path')
    const path = '/jobs/' + job.id + '/archive-path'
    assertHidden(await card.innerHTML(), privateNames)
    approved++
    const [reply] = await Promise.all([post(path), toggle.click()])
    assert.equal(reply.status(), 200)
    assert.deepEqual(reply.request().postDataJSON(), {})
    const value = await reply.json()
    const a = statSync(value.path, { bigint: true }),
      b = statSync(output, { bigint: true })
    assert.equal(a.dev, b.dev)
    assert.equal(a.ino, b.ino)
    await card.getByText(value.path, { exact: true }).waitFor()
    await toggle.click()
    assertHidden(await card.innerHTML(), privateNames)
    assert.equal(pathRequests, approved)
    return exportCheck(job, output)
  }
  async function exportCheck(job, output) {
    step(job.kind + ' explicit sha256sum list')
    // Keep the principal page's separate no-download assertion active.
    const tab = await page.context().newPage()
    tab.setDefaultTimeout(15000)
    const path = '/api/v1/jobs/' + job.id
    let checksum, reference
    let paths = 0,
      downloads = 0,
      reads = 0,
      errors = 0
    tab.on('request', (r) => {
      if (r.url() === base + path + '/archive-path') paths++
      if (r.url() === base + path) reads++
      if (privateNames.some((name) => decodeURI(r.url()).toLowerCase().includes(name.toLowerCase()))) errors++
    })
    tab.on('download', () => downloads++)
    tab.on('pageerror', () => errors++)
    try {
      await tab.goto(base + '/jobs?id=' + job.id, { waitUntil: 'domcontentloaded' })
      await tab.locator('#read-pack-result details summary').click()
      const before = reads
      const ask = tab.locator('#pack-export')
      await ask.click()
      await tab.locator('#pack-export-cancel').click()
      await ask.click()
      assert.equal(paths, 0)
      assert.equal(downloads, 0)
      assert.equal(reads, before)
      const [download] = await Promise.all([
        tab.waitForEvent('download'),
        tab.locator('#pack-export-confirm').click(),
      ])
      assert.equal(download.suggestedFilename(), 'SHA256SUMS.txt')
      const packNotice = tab.locator('#pack-export-requested[role="status"]')
      await packNotice.waitFor()
      assert((await packNotice.innerText()).includes('SHA256SUMS.txt'))
      assert(download.url().startsWith('blob:'))
      const data = readFileSync(await download.path())
      const files = job.kind === 'reads_cram' ? [output, output + '.crai'] : [output]
      const expected = files.map((file) => digest(file) + '  ' + basename(file) + '\n').join('')
      assert.deepEqual(data, Buffer.from(expected, 'utf8'))
      assert.equal(reads, before + 1)
      assert.equal(paths, 1)
      assert.equal(downloads, 1)
      assert.equal(errors, 0)
      assert(!(await tab.locator('#read-pack-result').innerText()).includes(basename(output)))
      checksum = data
      await download.delete()
      const show = tab.locator('#reference-export')
      if (job.result.reference) {
        step(job.kind + ' confirmed reference receipt')
        await show.click()
        await tab.locator('#reference-export-cancel').click()
        assert.equal(downloads, 1)
        assert.equal(reads, before + 1)
        await show.click()
        const [receipt] = await Promise.all([
          tab.waitForEvent('download'),
          tab.locator('#reference-export-confirm').click(),
        ])
        assert.equal(receipt.suggestedFilename(), 'GenomeDock-reference.json')
        const referenceNotice = tab.locator('#reference-export-requested[role="status"]')
        await referenceNotice.waitFor()
        assert((await referenceNotice.innerText()).includes('GenomeDock-reference.json'))
        assert(receipt.url().startsWith('blob:'))
        reference = readFileSync(await receipt.path())
        assert(reference.length <= 2048)
        assert.deepEqual(JSON.parse(reference.toString('utf8')), {
          schema: 1,
          kind: job.kind,
          sha256: digest(output),
          index_sha256: job.kind === 'reads_cram' ? digest(output + '.crai') : null,
          reference: job.result.reference,
        })
        assertHidden(reference.toString('utf8'), privateNames)
        assert.equal(paths, 1)
        assert.equal(reads, before + 2)
        assert.equal(downloads, 2)
        assert.equal(errors, 0)
        await receipt.delete()
      } else assert.equal(await show.count(), 0)
    } finally {
      await tab.close()
    }
    console.log('PASS ' + job.kind + ' confirmed SHA256SUMS.txt matches output bytes and names only')
    return { checksum, reference }
  }
  async function verify(job, output, withCopy = false) {
    const cram = job.kind === 'reads_cram'
    const originals = cram ? [output, output + '.crai'] : [output]
    const before = originals.map(digest)
    const start = get('#verify-pack-start')
    const toggle = get('#verify-pack-toggle')
    const alert = get('.verify [role=alert]')
    const returnToJob = async () => {
      await get('#pack-verified button').click()
      await page.waitForURL(base + '/jobs?id=' + job.id)
      await toggle.waitFor()
      assert.equal(await toggle.getAttribute('aria-expanded'), 'false')
    }
    const submit = async (copy = null, expected = 200, mismatch = false) => {
      if ((await toggle.getAttribute('aria-expanded')) === 'false') await toggle.click()
      if (copy) {
        await get('#verify-pack-copy').check()
        assert(await start.isDisabled())
        await get('#verify-pack-pick').click()
        await get('#picker-path').fill(copy)
        await get('.modal .mf .primary').click()
        assertHidden(await card.innerHTML(), privateNames)
        if (expected === 200 && !mismatch) await inspect(get('.verify'), 'check-' + job.kind + '-copy')
      } else assert(await get('#verify-pack-original').isChecked())
      const [reply] = await Promise.all([post('/jobs'), start.click()])
      assert.equal(reply.status(), expected)
      const req = reply.request().postDataJSON()
      assert.equal(req.kind, 'pack_verify')
      assert.deepEqual(req.verification, { source_job_id: job.id, copy_path: copy })
      assert(req.client_request_id)
      const data = await reply.json()
      if (expected !== 200) {
        assert.equal(data.code, { 403: 'PATH_FORBIDDEN', 404: 'NOT_FOUND', 409: 'CONFLICT' }[expected])
        await alert.waitFor()
        assertHidden(await alert.innerText(), privateNames)
        assertHidden(data, privateNames)
        await toggle.click()
        return
      }
      await page.waitForURL(base + '/jobs?id=' + data.id)
      const result = get('#pack-verified')
      await result.waitFor()
      assert.equal(await result.getAttribute('data-code'), mismatch ? 'mismatch' : 'match')
      const current = await api('/jobs/' + data.id)
      assert.equal(current.kind, 'pack_verify')
      assert.equal(current.state, mismatch ? 'failed' : 'completed')
      if (mismatch) assert.equal(current.error_code, 'CHECKSUM_FAILED')
      else
        assert.deepEqual(current.result, {
          verified: true,
          source_job_id: job.id,
          source_kind: job.kind,
          bytes: job.result.bytes,
          index_bytes: job.result.index_bytes ?? 0,
          copy: !!copy,
        })
      await protectedJob(data, current)
      assertHidden(await result.innerText(), privateNames)
      if (copy) await inspect(result, 'check-' + job.kind + (mismatch ? '-mismatch' : '-match'))
      assert.deepEqual(originals.map(digest), before)
      assert.equal(await card.count(), 0)
    }
    step(job.kind + ' check original')
    await submit()
    if (!withCopy) return
    const dir = join(pub, 'Backup-' + job.kind)
    mkdirSync(dir)
    const file = join(dir, cram ? 'Backup.CRAM' : 'Backup.ZIP')
    privateNames.push(basename(dir), basename(file))
    copyFileSync(output, file)
    await returnToJob()
    if (!cram) {
      step('file outside authorized folders')
      const outside = join(root, 'OffLimits-' + job.kind + '.zip')
      copyFileSync(output, outside)
      privateNames.push(basename(outside))
      await submit(outside, 403)
      assert.equal(digest(outside), before[0])
    }
    if (cram) {
      step('missing CRAI')
      await submit(file, 404)
      copyFileSync(output + '.crai', file + '.crai')
    }
    const copies = cram ? [file, file + '.crai'] : [file]
    step(job.kind + ' check copy')
    await submit(file)
    assert.deepEqual(copies.map(digest), before)
    // Mutate only this test's disposable backup, never the packed output.
    const changed = cram ? file + '.crai' : file
    const bytes = readFileSync(changed)
    bytes[0] ^= 1
    writeFileSync(changed, bytes)
    const after = copies.map(digest)
    assert.notDeepEqual(after, before)
    await returnToJob()
    step(job.kind + ' same-size mutation')
    await submit(file, 200, true)
    assert.deepEqual(copies.map(digest), after)
    await returnToJob()
    step(job.kind + ' shorter backup rejected')
    writeFileSync(changed, bytes.subarray(1))
    const truncated = copies.map(digest)
    await submit(file, 409)
    assert.deepEqual(copies.map(digest), truncated)
    assert.deepEqual(originals.map(digest), before)
    assert.deepEqual(readdirSync(dir).sort(), copies.map((path) => basename(path)).sort())
    assert(!leaked)
    assert.equal(pathRequests, approved)
    console.log(
      'PASS ' + job.kind + ' explicit checks, same-length corruption and size guard without file writes',
    )
  }
  // Use names from this test's own fixtures only, never a path supplied by
  // the archive. Materialize a tiny known payload in a fresh private folder.
  async function extracted(job, output, fixtureNames) {
    const instrument = job.kind === 'instrument_zip'
    const label = job.kind + '-' + fixtureNames.length
    const restore = join(pub, 'Test-Extraction-' + label)
    const dir = instrument ? join(restore, 'data') : restore
    mkdirSync(restore)
    privateNames.push(basename(restore))
    const contents = zipEntries(output, fixtureNames.length)
    const paths = []
    for (const name of fixtureNames) {
      assert(name.split('/').every((part) => /^[\p{L}0-9_-][\p{L}0-9_.-]*$/u.test(part)))
      assert(instrument ? name.startsWith('data/') : /^R[12]\.fastq(\.gz)?$/.test(name))
      const path = join(restore, name)
      mkdirSync(dirname(path), { recursive: true })
      writeFileSync(path, contents.get(name).data, { flag: 'wx' })
      paths.push(path)
    }
    // This sentinel must not participate in validation. The task compares
    // trusted records from the original job rather than a local manifest.
    const ignored = join(dir, 'manifest.json')
    writeFileSync(ignored, 'Not a trusted receipt', { flag: 'wx' })
    const tracked = [...paths, output, ignored]
    let expected = tracked.map(digest)
    const toggle = get('#extract-toggle')
    const submit = async (match) => {
      step(label + ' extracted ' + (match ? 'match' : 'changed'))
      assert.equal(await toggle.getAttribute('aria-expanded'), 'false')
      await toggle.click()
      const start = get('#extract-start')
      assert(await start.isDisabled())
      await get('#extract-pick').click()
      await get('#picker-path').fill(dir)
      await get('.modal .mf .primary').click()
      await get('[data-test=extract-selected]').waitFor()
      assertHidden(await card.innerHTML(), privateNames)
      if (match) await inspect(card.locator('.extracted'), 'extracted-' + label)
      const [reply] = await Promise.all([post('/jobs'), start.click()])
      assert.equal(reply.status(), 200)
      const req = reply.request().postDataJSON()
      assert.equal(req.kind, 'pack_verify')
      assert(req.client_request_id)
      assert.deepEqual(req.recovered, { source_job_id: job.id, directory: dir })
      assert(!req.portable && !req.verification)
      const data = await reply.json()
      await page.waitForURL(base + '/jobs?id=' + data.id)
      const panel = get('#extract-result')
      await panel.waitFor()
      assert.equal(await panel.getAttribute('data-code'), match ? 'match' : 'mismatch')
      assert.equal(await get('#pack-verified').count(), 0)
      const current = await api('/jobs/' + data.id)
      assert.equal(current.kind, 'pack_verify')
      assert.equal(current.state, match ? 'completed' : 'failed')
      const params = { source_job_id: job.id, source_kind: job.kind, recovered: true }
      assert.deepEqual(current.params, params)
      if (match) {
        assert.deepEqual(current.result, {
          ...params,
          verified: true,
          files: paths.length,
          bytes: job.result.input_bytes,
          skipped: instrument ? 1 : 0,
          ...(instrument ? { source_skipped: 3 } : {}),
        })
        assert(
          (await api('/jobs/' + data.id + '/events')).some((e) =>
            JSON.stringify(e).includes('Check extracted files'),
          ),
        )
      } else {
        assert.equal(current.error_code, 'CHECKSUM_FAILED')
        assert(!current.result?.verified)
      }
      await protectedJob(data, current)
      await inspect(panel, 'extracted-' + label + (match ? '-match' : '-mismatch'))
      assert.deepEqual(tracked.map(digest), expected)
      await get('#extract-source').click()
      await page.waitForURL(base + '/jobs?id=' + job.id)
      await toggle.waitFor()
    }
    await submit(true)
    const testFile = paths.at(-1)
    const changed = readFileSync(testFile)
    assert(changed.length > 0)
    changed[changed.length - 1] ^= 1
    writeFileSync(testFile, changed)
    const after = tracked.map(digest)
    assert.equal(after.filter((value, i) => value !== expected[i]).length, 1)
    expected = after
    await submit(false)
    console.log('PASS ' + label + ' extracted checks, one changed byte, no writes or path leaks')
  }
  return { pathCheck, verify, extracted }
}
