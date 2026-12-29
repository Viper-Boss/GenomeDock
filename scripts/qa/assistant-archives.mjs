// SPDX-License-Identifier: AGPL-3.0-only
// Node 22+, same GD_QA_SERVER, GD_QA_CHROMIUM, GD_QA_PLAYWRIGHT,
// GD_QA_SAMTOOLS and GD_QA_MINIMAP2 as read-pack.mjs. No personal inputs.
import assert from 'node:assert/strict'
import { execFileSync } from 'node:child_process'
import { readFileSync, statSync } from 'node:fs'
import { basename, join } from 'node:path'
import { connect, digest, required, run, workspace } from './local-session.mjs'
import { fixtures, length } from './read-fixtures.mjs'
import { zipEntries } from './zip-entries.mjs'

let stage = 'environment'
const step = (label) => { stage = label }

function verifyCram(session, path, ref, input) {
  const sam = (...args) => execFileSync(session.samtools, args, {
    cwd: session.pub,
    env: session.env,
    windowsHide: true,
    encoding: 'utf8',
    timeout: 15000,
    stdio: ['ignore', 'pipe', 'ignore'],
  })
  sam('quickcheck', path)
  const view = (...args) => sam('view', '--no-PG', '-T', ref.path, ...args).trim()
  const header = view('-H', path)
  assert(header.split(/\r?\n/).some((line) =>
    line.startsWith('@SQ\tSN:chrDemo\t') && line.split('\t').includes('M5:' + ref.m5)))
  assert(!/\t(UR|CL|SM):/.test(header) && !header.includes(basename(session.root)))
  const primary = view('-F', '0x900', path).split(/\r?\n/)
  assert.equal(primary.length, 1)
  const fields = primary[0].split('\t')
  assert.equal(fields[0], 'demo-read')
  assert.equal(Number(fields[1]) & 0x15, 0)
  assert.equal(fields[2], 'chrDemo')
  assert.equal(Number(fields[3]), input.offset + 1)
  assert.equal(fields[9], input.seq)
  assert.equal(fields[10], input.qual)
  // Region queries require a usable index, independently of its recorded hash.
  assert.equal(view('-c', path, 'chrDemo:101-250'), '1')
  assert.equal(view('-c', path, 'chrDemo:701-900'), '0')
}

async function main() {
  const session = workspace()
  const { root, pub } = session
  const { refs, groups } = fixtures(pub)
  const [{ ref, inputs: [input] }, { inputs: pair }] = groups
  const reads = [input, ...pair]
  const paths = [...refs, ...reads].map((item) => item.path)
  const originals = paths.map(digest)
  const { ctx, base, api, completed, externalRequests } = await connect(
    session, { GENOMEDOCK_MINIMAP2: required('MINIMAP2') }, step, 'zh-CN',
  )
  step('offline engines and synthetic inputs')
  const engines = await api('/engines')
  assert(engines.samtools.ok && engines.minimap2.ok)
  assert.equal(engines.minimap2.version, '2.31-r1302')
  const { registered, errors } = await api('/files/register', { paths: reads.map((item) => item.path) })
  assert.equal(errors.length, 0)
  assert.equal(registered.length, reads.length)
  for (const item of reads) item.id = registered.find((f) => f.path === item.path).id
  // Same chromosome name and length, different content. Only an explicit
  // selection of the first reference is correct for the single-end fixture.
  for (const r of refs) {
    const imported = await api('/references/import', { path: r.path, name: r.name })
    await completed(imported.job.id)
    r.id = imported.reference.id
    assert.equal((await api('/references/' + r.id + '/contigs'))[0].md5, r.m5)
  }
  assert.notEqual(refs[0].m5, refs[1].m5)
  const jobCount = async () => (await api('/jobs?group=all')).total
  const initial = await jobCount()
  assert.equal(initial, 2)

  const page = await ctx.newPage()
  page.setDefaultTimeout(20000)
  const jobs = base + '/api/v1/jobs'
  const posted = []
  const commands = ['计算 SHA-256', '原样打包 FASTQ', '选择参考压缩为 CRAM']
  const zipName = 'Demo-Single.reads.zip'
  const cramName = 'Demo-Single.reads.cram'
  const names = [basename(root), ...paths.map((path) => basename(path)), zipName, cramName, 'manual-only.zip']
  const privateWords = [...commands, ...names, ...originals, ...refs.map((r) => r.m5), input.seq, 'demo-read']
  const privateText = (text) => privateWords.some((word) => text.includes(word))
  let violations = 0
  for (const event of ['download', 'pageerror', 'popup', 'websocket']) page.on(event, () => violations++)
  page.on('console', (message) => {
    if (privateText(message.text())) violations++
  })
  page.on('request', (req) => {
    const url = decodeURIComponent(req.url())
    if (privateText(url) || url.includes('/assistant/plan') || url.endsWith('/archive-path')) violations++
    if (req.url() === jobs && req.method() === 'POST') posted.push(req.postDataJSON())
    else if (privateText(req.postData() ?? '')) violations++
  })
  const manualURL = base + '/convert?kind=reads_pack'
  const manual = page.locator('.manual-surface')
  const assistant = page.locator('.assistant-surface:not(.enter):not(.leave)')
  const action = assistant.locator('[data-test=assistant-action]')
  const first = '[data-test=read-first]'
  const second = '[data-test=read-second]'
  const pack = action.locator('[data-test=pack-start]')
  const manualLayout = manual.locator('input[name=read-layout][value=paired]')
  const checkManual = async () => {
    assert(await manualLayout.isChecked())
    assert.equal(await manual.locator(first).inputValue(), pair[0].id)
    assert.equal(await manual.locator(second).inputValue(), pair[1].id)
    assert.equal(await manual.locator('#pack-name').inputValue(), 'manual-only.zip')
  }
  const checkState = async (count) => {
    assert.equal(page.url(), manualURL)
    assert.equal(posted.length, count)
    assert.equal(await jobCount(), initial + count)
    assert.equal(violations, 0)
    assert.equal(externalRequests(), 0)
    const state = await page.evaluate(async () => ({
      local: { ...localStorage }, session: { ...sessionStorage }, history: history.state,
      db: await indexedDB.databases(), caches: await caches.keys(),
    }))
    assert(!privateText(JSON.stringify(state)))
    assert.equal(state.db.length + state.caches.length, 0)
    assert.deepEqual(paths.map(digest), originals)
    await checkManual()
  }
  step('park a different paired-end manual draft')
  await page.goto(manualURL, { waitUntil: 'domcontentloaded' })
  await manualLayout.check()
  await manual.locator(first).selectOption(pair[0].id)
  await manual.locator(second).selectOption(pair[1].id)
  await manual.locator('#pack-name').fill('manual-only.zip')
  await checkState(0)
  await manual.locator('[data-test=assistant-open]').click()
  await assistant.waitFor()
  assert(await manual.evaluate((el) => el.inert))

  const send = async (index) => {
    const box = assistant.locator('[data-test=assistant-input]')
    await box.fill(commands[index])
    await box.press('Enter')
    await action.waitFor()
    await checkState(index)
  }
  const submit = async (index, button, expected) => {
    await checkState(index)
    const [reply] = await Promise.all([
      page.waitForResponse((r) => r.url() === jobs && r.request().method() === 'POST'),
      button.click(),
    ])
    assert.equal(reply.status(), 200)
    assert.match(reply.headers()['cache-control'] ?? '', /no-store/)
    const request = posted[index]
    assert.equal(reply.request().postData(), JSON.stringify(request))
    assert.match(request.client_request_id, /^[a-zA-Z0-9_-]{1,128}$/)
    assert.equal(new Set(posted.map((r) => r.client_request_id)).size, index + 1)
    assert.deepEqual(request, { ...expected, file_id: input.id, client_request_id: request.client_request_id })
    const created = await reply.json()
    const job = await completed(created.id)
    assert.equal(job.kind, expected.kind)
    assert.equal(job.input_file_id, input.id)
    assert.equal(job.output_path, null)
    assert(!privateText(JSON.stringify({ ...job, result: undefined })))
    assert(!privateText(JSON.stringify(await api('/jobs/' + job.id + '/events'))))
    const receipt = assistant.locator('[data-test=assistant-progress]').nth(index)
    await receipt.locator('.pass').waitFor()
    assert.equal(await receipt.getAttribute('data-state'), 'completed')
    assert((await receipt.innerText()).includes('#' + job.id.slice(0, 8)))
    assert(!privateText(await receipt.innerText()))
    await action.waitFor({ state: 'detached' })
    await checkState(index + 1)
    return { job, receipt }
  }

  step('explicit SHA-256 and private digest reveal')
  await send(0)
  const sha = action.locator('[data-test=assistant-submit]')
  await action.locator('[data-test=assistant-file]').selectOption(input.id)
  assert(await sha.isDisabled())
  await action.locator('[data-test=assistant-confirm]').check()
  const { job: checked, receipt } = await submit(0, sha, { kind: 'sha256' })
  assert.equal(checked.result.sha256, input.manifest.sha256)
  const reveal = receipt.locator('[data-test=assistant-digest]')
  assert.equal(await reveal.getAttribute('aria-expanded'), 'false')
  assert.equal(await receipt.locator('code').count(), 0)
  await reveal.click()
  assert.equal(await receipt.locator('code').innerText(), input.manifest.sha256)
  await reveal.click()
  assert.equal(await receipt.locator('code').count(), 0)

  const setupReads = async (index, outputName) => {
    await send(index)
    await action.locator('[data-test=pack-target][data-origin=first]').waitFor()
    assert.equal(await action.locator(first).inputValue(), input.id)
    assert.equal(await action.locator('input[name=assistant-read-layout]:checked').count(), 0)
    assert(await pack.isDisabled())
    await action.locator('input[name=assistant-read-layout][value=single]').check()
    assert.equal(await action.locator(second).count(), 0)
    assert.equal(await action.locator('#assistant-pack-name').getAttribute('placeholder'), outputName)
    assert(await pack.isDisabled())
    await checkState(index)
  }
  const archive = async (index, outputName, reference, threads) => {
    const { job } = await submit(index, pack, {
      kind: reference ? 'reads_cram' : 'reads_zip', second_file_id: null, output_dir: pub,
      output_name: null, reference_id: reference?.id ?? null, threads,
    })
    const out = join(pub, outputName)
    const data = job.result
    assert.equal(data.sha256, digest(out))
    assert.equal(data.bytes, statSync(out).size)
    assert.equal(data.input_bytes, input.manifest.bytes)
    assert.equal(data.reads, 1)
    assert.equal(data.bases, length)
    assert.equal(data.paired, false)
    assert.deepEqual(data.files, [input.manifest])
    assert.deepEqual(data.reference, reference?.summary ?? null)
    assert(!names.some((n) => JSON.stringify(data).includes(n)))
    privateWords.push(data.sha256)
    return { out, data }
  }
  step('reuse only the checksum input, explicitly authorize a single-end ZIP')
  await setupReads(1, zipName)
  await action.locator('[data-test=assistant-zip-confirm]').check()
  const zip = await archive(1, zipName, null, null)
  step('read back the original FASTQ bytes without extracting')
  const entries = zipEntries(zip.out, 1)
  const entry = entries.get(input.manifest.entry)
  assert.equal(entry.method, 8)
  assert.deepEqual(entry.data, readFileSync(input.path))
  assert.deepEqual(JSON.parse(entries.get('manifest.json').data.toString('utf8')), {
    schema: 1, layout: 'single', files: [input.manifest], reference: null,
  })

  step('choose the correct reference and check that edits reset CRAM consent')
  await setupReads(2, cramName)
  const select = action.locator('[data-test=pack-reference]')
  const consent = action.locator('[data-test=confirm-cram]')
  assert.equal(await select.inputValue(), '')
  assert(await consent.isDisabled())
  await select.selectOption(refs[1].id)
  await consent.check()
  await select.selectOption(ref.id)
  assert(!(await consent.isChecked()))
  assert(await pack.isDisabled())
  await action.locator('#assistant-pack-threads').selectOption('2')
  await consent.check()
  const cram = await archive(2, cramName, ref, 2)
  step('verify CRAM, CRAI and registered output with local samtools')
  assert.equal(cram.data.index_sha256, digest(cram.out + '.crai'))
  assert.equal(cram.data.index_bytes, statSync(cram.out + '.crai').size)
  assert.equal(cram.data.mapped_reads, 1)
  assert.equal(cram.data.minimap2, '2.31-r1302')
  privateWords.push(cram.data.index_sha256)
  const { file } = await api('/files/' + cram.data.output_file_id)
  assert.equal(file.path, cram.out)
  assert.equal(file.format, 'cram')
  verifyCram(session, cram.out, ref, input)
  assert.equal(digest(zip.out), zip.data.sha256)
  assert.equal(digest(cram.out), cram.data.sha256)
  assert.equal(digest(cram.out + '.crai'), cram.data.index_sha256)
  step('return to manual mode with no draft loss or automatic job')
  await assistant.locator('[data-test=assistant-exit]').click()
  await assistant.waitFor({ state: 'detached' })
  await page.locator('.manual-surface:not([inert])').waitFor()
  await checkState(3)
  console.log('PASS local assistant: SHA-256 reveal, byte-exact ZIP, CRAM + CRAI readback, original files and manual draft preserved')
}

await run('assistant-archives', main, () => stage)
