// SPDX-License-Identifier: AGPL-3.0-only
// Node 22+, the five GD_QA_* binaries/modules used by assistant-archives.
// One local command, two separate authorizations, one explicit PDF download.
import assert from 'node:assert/strict'
import { mkdirSync, readFileSync } from 'node:fs'
import { basename, join, resolve } from 'node:path'
import { connect, digest, required, run, workspace } from './local-session.mjs'
import { fixtures, length } from './read-fixtures.mjs'
import { PDFDocument, qcLines } from './qc-pdf-text.mjs'

let stage = 'environment'
const step = (label) => { stage = label }
const prompt = '将双端 FASTQ 压缩为 CRAM，再做综合质控，画图出 PDF'
const name = 'Demo-chain.cram'
const bins = [length * 2, 0, 0, 0, 0, 0]

async function main() {
  const session = workspace()
  const { pub, root } = session
  const { refs, groups } = fixtures(pub)
  const { ref, inputs } = groups[1]
  const sources = [...refs, ...groups.flatMap((g) => g.inputs)].map((f) => f.path)
  const originals = sources.map(digest)
  const { ctx, api, base, completed, externalRequests } = await connect(
    session, { GENOMEDOCK_MINIMAP2: required('MINIMAP2') }, step, 'zh-CN',
  )
  step('isolated synthetic read pair and two references')
  const { registered, errors } = await api('/files/register', { paths: inputs.map((f) => f.path) })
  assert.equal(errors.length, 0)
  assert.equal(registered.length, 2)
  const [r1, r2] = inputs.map((f) => registered.find((r) => r.path === f.path).id)
  for (const r of refs) {
    step('local reference import and verified contig')
    const imported = await api('/references/import', { name: r.name, path: r.path })
    await completed(imported.job.id)
    r.id = imported.reference.id
    assert.equal((await api('/references/' + r.id + '/contigs'))[0].md5, r.m5)
  }
  assert.equal(refs[0].bases.length, ref.bases.length)
  assert.notEqual(refs[0].m5, ref.m5)
  const forbidden = [
    basename(root), name, 'chrDemo', 'demo-read', prompt, ...originals,
    ...sources.map((p) => basename(p)), ...refs.map((r) => r.m5), ...inputs.map((f) => f.seq),
  ]
  const sensitive = (s) => forbidden.some((word) => s.includes(word))
  step('browser setup')
  const page = await ctx.newPage()
  page.setDefaultTimeout(25000)
  const jobs = [], previews = [], workflows = []
  let errorsSeen = 0, downloads = 0
  for (const event of ['pageerror', 'popup', 'websocket']) page.on(event, () => errorsSeen++)
  if (ctx.routeWebSocket) await ctx.routeWebSocket('**/*', (socket) => {
    errorsSeen++
    return socket.close()
  })
  await ctx.route(base + '/api/v1/assistant/plan', (route) => {
    errorsSeen++
    return route.abort()
  })
  page.on('download', () => downloads++)
  page.on('console', (m) => { if (sensitive(m.text())) errorsSeen++ })
  page.on('request', (request) => {
    const url = new URL(request.url())
    if (url.origin !== base || sensitive(decodeURIComponent(url.href))) errorsSeen++
    if (request.method() === 'GET') return
    if (request.method() !== 'POST') { errorsSeen++; return }
    // Only the confirmed, separately checked local job may name an output.
    if (url.pathname === '/api/v1/jobs') jobs.push(request.postDataJSON())
    else {
      if (sensitive(request.postData() || '')) errorsSeen++
      if (url.pathname === '/api/v1/workflows') workflows.push(request.postDataJSON())
      else if (url.pathname === '/api/v1/workflows/genome/preview') previews.push(request.postDataJSON())
      else if (url.pathname !== '/api/v1/files/search') errorsSeen++
    }
  })
  const check = async (nJobs, nPreviews, nFlows, nDownloads = 0) => {
    assert.deepEqual([jobs.length, previews.length, workflows.length, downloads], [nJobs, nPreviews, nFlows, nDownloads])
    assert.equal((await api('/jobs?group=all')).total, 2 + nJobs + 4 * nFlows)
    assert.equal((await api('/workflows')).length, nFlows)
    assert.deepEqual(sources.map(digest), originals)
    assert.equal(errorsSeen + externalRequests(), 0)
  }
  const assistant = page.locator('.assistant-surface:not(.enter):not(.leave)')
  const by = (suffix) => assistant.locator('[data-test=assistant-' + suffix + ']')
  const shot = async (suffix, target) => {
    if (!process.env.GD_QA_SHOTS) return
    await page.evaluate(() => document.fonts.ready)
    await target.evaluate((el) => el.scrollIntoView({ block: 'center', behavior: 'instant' }))
    assert(!(await assistant.innerText()).includes(basename(root)))
    const dir = resolve(process.env.GD_QA_SHOTS)
    mkdirSync(dir, { recursive: true })
    await page.screenshot({ path: join(dir, 'assistant-chain-' + suffix + '.png'), animations: 'disabled' })
  }
  const submit = async (button, endpoint) => {
    const [response] = await Promise.all([
      page.waitForResponse((r) => r.request().method() === 'POST' && r.url() === base + '/api/v1/' + endpoint),
      button.click(),
    ])
    assert.equal(response.status(), 200)
    return response.json()
  }
  step('one local command and explicit paired FASTQ choices')
  await page.goto(base + '/', { waitUntil: 'domcontentloaded' })
  await page.locator('[data-test=assistant-open]').click()
  await by('input').fill(prompt)
  await by('input').press('Enter')
  const action = by('action')
  await action.waitFor()
  assert.equal(await action.locator('input[name=assistant-read-layout]:checked').count(), 0)
  await action.locator('input[name=assistant-read-layout][value=paired]').check()
  await action.locator('[data-test=read-first]').selectOption(r1)
  await action.locator('[data-test=read-second]').selectOption(r2)
  await action.locator('[data-test=pack-reference]').selectOption(ref.id)
  await action.locator('#assistant-pack-name').fill(name)
  await action.locator('#assistant-pack-threads').selectOption('2')
  const pack = action.locator('[data-test=pack-start]')
  assert(await pack.isDisabled())
  assert.equal(await by('qc-file').count(), 0)
  await action.locator('[data-test=confirm-cram]').check()
  await check(0, 0, 0)

  step('only one CRAM job, authorized reference and registered output')
  const created = await submit(pack, 'jobs')
  assert.match(jobs[0].client_request_id, /^[a-zA-Z0-9_-]{1,128}$/)
  assert.deepEqual(jobs, [{
    kind: 'reads_cram', file_id: r1, second_file_id: r2, reference_id: ref.id, threads: 2,
    output_dir: pub, output_name: name, client_request_id: jobs[0].client_request_id,
  }])
  const cram = await completed(created.id)
  const data = cram.result
  const path = join(pub, name)
  assert.equal(data.reads, 2)
  assert.equal(data.mapped_reads, 2)
  assert.equal(data.paired, true)
  assert.deepEqual(data.files, inputs.map((f) => f.manifest))
  assert.deepEqual(data.reference, ref.summary)
  assert.equal(digest(path), data.sha256)
  assert.equal(digest(path + '.crai'), data.index_sha256)
  forbidden.push(data.sha256, data.index_sha256)
  const { file } = await api('/files/' + data.output_file_id)
  assert.equal(file.path, path)
  assert.equal(file.sort_order, 'coordinate')
  assert.equal(file.format, 'cram')

  step('the CRAM ID and exact reference are carried into QC, awaiting fresh consent')
  await by('qc-preview').waitFor()
  assert.equal(await by('qc-file').inputValue(), file.id)
  assert.equal(await by('qc-reference').inputValue(), ref.id)
  assert.equal(await by('qc-paths').getAttribute('aria-expanded'), 'false')
  assert(!await by('qc-confirm').isChecked())
  assert(await by('qc-start').isDisabled())
  assert.equal(await by('results').count(), 0)
  const expected = {
    template_id: 'genome_qc', file_id: file.id, reference_id: ref.id, target_reference_id: null,
    confirm_realign: false, resumable: false,
  }
  assert.deepEqual(previews, [expected])
  await check(1, 1, 0)
  await shot('preview', by('qc-preview'))
  await by('qc-confirm').check()
  await check(1, 1, 0)

  step('one confirmed QC workflow and four completed child jobs')
  const flow = await submit(by('qc-start'), 'workflows')
  assert.deepEqual(workflows, [expected])
  assert.deepEqual(previews, [expected, expected])
  await by('progress').nth(1).locator('.pass').waitFor({ timeout: 60000 })
  assert.equal(await by('progress').count(), 2)
  for (const [i, id] of [created.id, flow.id].entries()) {
    const receipt = by('progress').nth(i)
    assert.equal(await receipt.getAttribute('data-state'), 'completed')
    assert((await receipt.innerText()).includes('#' + id.slice(0, 8)))
  }
  const qc = await api('/workflows/' + flow.id)
  assert.equal(qc.state, 'completed')
  assert.equal(qc.input_file_id, file.id)
  assert.deepEqual(qc.steps.map((s) => s.tool_id), ['quickcheck', 'flagstat', 'stats', 'coverage'])
  const child = await Promise.all(qc.steps.map(async (s) => {
    const job = await api('/jobs/' + s.job_id)
    assert.equal(s.workflow_id, flow.id)
    assert.equal(s.state, 'completed')
    assert.equal(job.kind, s.tool_id)
    assert.equal(job.state, 'completed')
    assert.equal(job.input_file_id, file.id)
    return job.result
  }))
  // The two 150 bp reads do not overlap on a single synthetic 4096 bp contig.
  assert(child[0].passed)
  assert.equal(child[1]['QC-passed reads'].primary, 2)
  assert.deepEqual(child[2].depth_bins, bins)
  assert.equal(child[3].rows.length, 1)
  assert.equal(child[3].rows[0].end, ref.bases.length)
  assert.equal(child[3].rows[0].cov_bases, length * 2)
  assert(Math.abs(child[3].rows[0].mean_depth - length * 2 / ref.bases.length) < 0.0001)

  step('matching report IDs, metrics and chart bins before download')
  await by('download').waitFor()
  const cards = by('results')
  assert.equal(await cards.count(), 2)
  for (const card of [cards.first(), cards.last()]) {
    await card.locator('.graph').waitFor()
    assert.equal(await card.locator('[data-test=assistant-run]').inputValue(), flow.id)
    assert(!sensitive(await card.innerText()))
    const metrics = await card.locator('dd').allTextContents()
    assert.deepEqual([metrics[0], metrics[1], metrics[4], metrics[5]], ['0.07×', '7.32%', '2', '4,096'])
    assert.deepEqual((await card.locator('.bar b').allTextContents()).map(Number), bins)
  }
  await check(1, 2, 1)
  await shot('report', cards.last())

  step('explicit download and independent readback of the generated PDF')
  const [download] = await Promise.all([page.waitForEvent('download'), by('download').click()])
  assert.equal(download.suggestedFilename(), 'GenomeDock-WGS-QC.pdf')
  const out = join(root, 'verified.pdf')
  await download.saveAs(out)
  const pdf = await PDFDocument.load(readFileSync(out))
  assert.equal(pdf.getPageCount(), 1)
  assert.equal(pdf.getCreator(), 'GenomeDock')
  assert(pdf.getTitle().includes('全基因组综合质控'))
  const lines = qcLines(pdf.getPage(0))
  assert(!sensitive([pdf.getTitle(), ...lines].join('\n')))
  for (const [key, value] of [['平均深度', '0.07×'], ['覆盖广度 ≥1×', '7.32%'], ['主读段数', '2'], ['1–4×', '300']]) {
    const index = lines.indexOf(key)
    assert(index >= 0)
    assert.equal(lines[index + 1], value)
  }
  assert.equal(digest(path), data.sha256)
  assert.equal(digest(path + '.crai'), data.index_sha256)
  await check(1, 2, 1, 1)
  console.log('PASS offline assistant chain: synthetic paired FASTQ, CRAM + CRAI, QC, chart and PDF; two distinct confirmations')
}

await run('assistant-chain', main, () => stage)
