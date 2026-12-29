// SPDX-License-Identifier: AGPL-3.0-only
// Two independent local accounts and databases. Only generated files cross over.
import assert from 'node:assert/strict'
import { mkdirSync, readFileSync, writeFileSync, readdirSync } from 'node:fs'
import { basename, join, resolve } from 'node:path'
import { archiveChecks, capture } from './archive-checks.mjs'
import { connect, digest, freshWorkspace, required, run, workspace } from './local-session.mjs'
import { fixtures } from './read-fixtures.mjs'

let stage = 'environment'
const step = (label) => {
  stage = label
}

async function generate() {
  const session = workspace()
  const { root, pub } = session
  const { groups } = fixtures(pub)
  const { ctx, api, completed, base, externalRequests } = await connect(
    session,
    { GENOMEDOCK_MINIMAP2: required('MINIMAP2') },
    step,
    'en',
  )
  const page = await ctx.newPage()
  page.setDefaultTimeout(15000)
  const checks = archiveChecks({ page, base, api, pub, root, step })
  const group = groups[0]
  const input = group.inputs[0].path
  const paths = [group.ref.path, input]
  const original = paths.map(digest)
  step('collect source data')
  const {
    registered: [file],
  } = await api('/files/register', { paths: [input] })
  const { job: imported, reference: ref } = await api('/references/import', { path: group.ref.path })
  await completed(imported.id)
  const packs = []
  for (const kind of ['reads_zip', 'reads_cram']) {
    step(kind + ' create')
    const name = 'Demo 测试-42.' + (kind === 'reads_zip' ? 'zip' : 'cram')
    const path = join(pub, name)
    const created = await api('/jobs', { kind, file_id: file.id, reference_id: ref.id, output_name: name })
    const job = await completed(created.id)
    await page.goto(base + '/jobs?id=' + job.id, { waitUntil: 'domcontentloaded' })
    const { checksum, reference } = await checks.pathCheck({ json: async () => created }, job, path, paths)
    assert.equal(JSON.parse(reference.toString()).reference.sha256, original[0])
    packs.push({
      name,
      checksum,
      reference,
      data: readFileSync(path),
      index: kind === 'reads_cram' ? readFileSync(path + '.crai') : null,
    })
  }
  assert.deepEqual(paths.map(digest), original)
  assert.equal(externalRequests(), 0)
  return { packs, fasta: readFileSync(group.ref.path) }
}
async function main() {
  const { packs, fasta } = await generate()
  step('new service session')
  const session = await freshWorkspace()
  const { pub, root } = session
  const { ctx, api, base, completed, externalRequests } = await connect(session, {}, step, 'zh-CN')
  const shots = process.env.GD_QA_SHOTS ? resolve(process.env.GD_QA_SHOTS) : null
  if (shots) mkdirSync(shots, { recursive: true })
  step('new database is empty')
  assert.equal((await api('/jobs?group=all')).total, 0)
  const refs = []
  const forbidden = [basename(root)]
  for (const [name, data] of [
    ['Renamed.fa', fasta],
    ['Rewrapped.fa', fasta.toString().replaceAll('\n', '\r\n')],
  ]) {
    const path = join(pub, name)
    step('import candidate ' + (refs.length + 1))
    forbidden.push(name)
    writeFileSync(path, data, { flag: 'wx' })
    const { job, reference } = await api('/references/import', { path })
    await completed(job.id)
    refs.push(reference.id)
  }
  assert.notEqual(refs[0], refs[1])
  assert.notEqual(digest(join(pub, forbidden[1])), digest(join(pub, forbidden[2])))
  const [zip, cram] = packs
  for (const item of packs) {
    forbidden.push(item.name)
    const path = join(pub, item.name)
    writeFileSync(path, item.data, { flag: 'wx' })
    if (item.index) writeFileSync(path + '.crai', item.index, { flag: 'wx' })
  }
  step('record transferred files and all public subdirectories')
  const snapshot = () =>
    readdirSync(pub, { withFileTypes: true, recursive: true })
      .map((file) => [
        join(file.parentPath, file.name),
        file.isFile() ? digest(join(file.parentPath, file.name)) : null,
      ])
      .sort(([a], [b]) => a.localeCompare(b))
  const baseline = snapshot()
  const page = await ctx.newPage()
  page.setDefaultTimeout(15000)
  const get = (s) => page.locator(s)
  const form = get('#portable-check')
  const go = get('#portable-start')
  let errors = 0,
    jobs = 0
  const clean = (text) =>
    !forbidden.some((s) => text.toLowerCase().includes(s.toLowerCase())) && !/[a-f0-9]{64}/i.test(text)
  page.on('pageerror', () => errors++)
  page.on('download', () => errors++)
  page.on('request', (r) => {
    if (!clean(decodeURI(r.url())) || r.url().endsWith('/archive-path')) errors++
    if (r.url() === base + '/api/v1/jobs' && r.method() === 'POST') jobs++
    if (r.postData()?.includes('GenomeDock-reference.json') || r.postData()?.includes('SHA256SUMS.txt'))
      errors++
  })
  async function fit(node, shot) {
    for (const width of [360, 768, 1380]) {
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
    assert(clean(await node.innerText()))
    if (shot && shots) writeFileSync(join(shots, shot + '.png'), await capture(node), { flag: 'wx' })
  }
  step('archive check entry from empty history')
  await page.goto(base + '/jobs?group=archive', { waitUntil: 'domcontentloaded' })
  await get('#jobs-verify-list').click()
  await form.waitFor()
  assert.equal(await get('.check-entry').getAttribute('aria-pressed'), 'true')
  const load = async (field, name, buffer) =>
    get(field).setInputFiles({
      name,
      mimeType: name.endsWith('.json') ? 'application/json' : 'text/plain',
      buffer,
    })
  const paste = async (text) => {
    await get('#portable-paste').click()
    await get('#portable-text').fill(text)
    await get('#portable-parse').click()
  }
  const choose = async (path) => {
    await get('#portable-pick').click()
    await get('#picker-path').fill(path)
    await get('.modal .mf .primary').click()
  }
  step('reject untrusted paths without requesting a job')
  await paste(zip.checksum.toString().replace(zip.name, '../' + zip.name))
  await get('#portable-error').waitFor()
  await get('#portable-clear').click()
  await load('#portable-file', 'SHA256SUMS.txt', cram.checksum)
  await choose(join(pub, zip.name))
  await get('#portable-error').waitFor()
  assert(await go.isDisabled())
  await get('#portable-clear').click()
  assert.equal(jobs, 0)
  const runCheck = async (item, ref, expected, shot, pasted = false) => {
    const before = jobs
    step('prepare ' + expected)
    if (pasted) await paste(item.checksum.toString())
    else await load('#portable-file', 'SHA256SUMS.txt', item.checksum)
    await get('[data-test=portable-ready]').waitFor()
    const path = join(pub, item.name)
    await choose(path)
    assert(await go.isDisabled())
    if (ref) {
      await get('#portable-reference').check()
      if (shot) {
        step('mismatched reference receipt must stop submission')
        await load('#portable-json', 'GenomeDock-reference.json', zip.reference)
        await get('#portable-reference-error').waitFor()
        assert(await go.isDisabled())
      }
      await load('#portable-json', 'GenomeDock-reference.json', item.reference)
      await get('[data-test=portable-reference-ready]').waitFor()
      await get('#portable-reference-id').selectOption(ref)
    }
    await get('#portable-consent').check()
    step('form layout ' + expected)
    await fit(form, shot)
    assert.equal(jobs, before)
    step('submit ' + expected)
    const [response] = await Promise.all([
      page.waitForResponse((r) => r.request().method() === 'POST' && r.url() === base + '/api/v1/jobs'),
      go.click(),
    ])
    assert.equal(response.status(), 200)
    const req = response.request().postDataJSON()
    const receipt = JSON.parse(item.reference.toString())
    assert.deepEqual(req.portable, {
      path,
      sha256: receipt.sha256,
      index_sha256: receipt.index_sha256,
      ...(ref ? { reference_sha256: receipt.reference.sha256 } : {}),
    })
    assert.equal(req.reference_id, ref)
    assert(!('verification' in req))
    const created = await response.json()
    assert.equal(jobs, before + 1)
    step('live result ' + expected)
    const result = get('#pack-verified')
    await result.waitFor()
    assert.equal(await result.getAttribute('data-code'), expected)
    assert.equal(
      await result.locator('[data-test=reference-verified]').count(),
      Number(!!ref && expected === 'match'),
    )
    const current = await api('/jobs/' + created.id)
    assert.equal(current.state, expected === 'match' ? 'completed' : 'failed')
    if (expected === 'match') {
      assert.equal(current.result.verified, true)
      assert.equal(current.result.portable, true)
      assert.equal(current.result.reference_verified, ref ? true : undefined)
      assert.equal(current.result.bytes, item.data.length)
      assert.equal(current.result.index_bytes, item.index?.length ?? 0)
    } else
      assert.equal(current.error_code, expected === 'reference' ? 'REFERENCE_MISMATCH' : 'CHECKSUM_FAILED')
    for (const entry of [created, current, ...(await api('/jobs?group=archive')).items]) {
      assert.equal(entry.kind, 'pack_verify')
      assert.deepEqual(entry.params, { portable: true })
      assert(clean(JSON.stringify(entry)))
    }
    assert(clean(JSON.stringify(await api('/jobs/' + created.id + '/events'))))
    await fit(result, shot ? 'portable-result' : null)
    await result.locator('button').click()
    await form.waitFor()
    assert.equal(await get('[data-test=portable-ready]').count(), 0)
  }
  await runCheck(zip, undefined, 'match', null, true)
  await runCheck(cram, refs[0], 'match', 'portable-reference')
  await runCheck(cram, refs[1], 'reference')
  await runCheck(zip, refs[0], 'match')
  assert.deepEqual(snapshot(), baseline)
  step('CRAI corruption')
  const target = join(pub, cram.name + '.crai')
  const corrupt = Buffer.from(cram.index)
  corrupt[0] ^= 1
  writeFileSync(target, corrupt)
  const changed = snapshot()
  await runCheck(cram, undefined, 'mismatch')
  assert.deepEqual(snapshot(), changed)
  assert.equal(jobs, 5)
  assert.equal(externalRequests(), 0)
  assert.equal(errors, 0)
  console.log(
    'PASS two isolated accounts, exported ZIP and CRAM lists, exact renamed FASTA, rejected rewrapped reference and wrong receipt',
  )
  console.log(
    'PASS mismatched CRAI, no file changes during verification, private jobs, responsive layout and no external browser requests',
  )
}
await run('portable-backup', main, () => stage)
