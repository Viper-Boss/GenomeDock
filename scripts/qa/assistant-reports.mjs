// SPDX-License-Identifier: AGPL-3.0-only
// Node 22+, built-in offline planner. Set GD_QA_SERVER, GD_QA_SAMTOOLS,
// GD_QA_CHROMIUM and GD_QA_PLAYWRIGHT as for personal-workspace.mjs.
// GD_QA_SHOTS optionally selects an output directory for synthetic screenshots.
import assert from 'node:assert/strict'
import { execFileSync } from 'node:child_process'
import { createHash } from 'node:crypto'
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs'
import { basename, join, resolve } from 'node:path'
import { connect, digest, freshWorkspace, run, workspace } from './local-session.mjs'
import { PDFDocument, PDFName, qcLines } from './qc-pdf-text.mjs'

let stage = 'environment'
const step = (name) => {
  stage = name
}
const expectedBins = [32, 48, 96, 128, 96, 48]
const operations = ['quickcheck', 'flagstat', 'stats', 'coverage']

// Six disjoint blocks of constant depth, followed by 64 uncovered bases.
// All details are generated locally. Neither the SAM nor the BAM is a real sample.
function fixture({ pub, samtools, env }) {
  const seq = 'ACGTTAGC'.repeat(64)
  const md5 = createHash('md5').update(seq).digest('hex')
  const ref = join(pub, 'qa-reference.fa')
  const sam = join(pub, 'qa-records.sam')
  const bam = join(pub, 'Demo-01.bam')
  const depths = [2, 6, 12, 24, 32, 56]
  const name = 'qaSyntheticContig'
  writeFileSync(ref, '>' + name + '\n' + seq + '\n')
  const lines = ['@HD\tVN:1.6\tSO:coordinate', '@SQ\tSN:' + name + '\tLN:512\tM5:' + md5]
  let offset = 0
  for (const [i, length] of expectedBins.entries()) {
    for (let n = 0; n < depths[i]; n++) {
      lines.push(
        [
          'qaMachineRead' + lines.length,
          0,
          name,
          offset + 1,
          60,
          length + 'M',
          '*',
          0,
          0,
          seq.slice(offset, offset + length),
          'I'.repeat(length),
        ].join('\t'),
      )
    }
    offset += length
  }
  writeFileSync(sam, lines.join('\n') + '\n')
  for (const args of [
    ['view', '-b', '-o', bam, sam],
    ['index', bam],
  ]) {
    execFileSync(samtools, args, { cwd: pub, env, stdio: 'ignore', windowsHide: true, timeout: 15000 })
  }
  const paths = [sam, bam, bam + '.bai', ref]
  return { bam, ref, paths, before: paths.map(digest) }
}

async function setup(session, language) {
  step('synthetic inputs')
  const f = fixture(session)
  const local = await connect(session, {}, step, language)
  const { api, completed } = local
  step('local reference import and BAM registration')
  const ref = await api('/references/import', { path: f.ref, name: 'Demo reference' })
  await completed(ref.job.id)
  const files = await api('/files/register', { paths: [f.bam] })
  assert.equal(files.registered.length, 1)
  const file = files.registered[0]
  assert.equal(file.sort_order, 'coordinate')
  assert.equal(file.format, 'bam')
  assert.equal((await api('/workflows')).length, 0)
  return { ...local, fixture: f, file: file.id, reference: ref.reference.id }
}

async function verifyWorkflow(local, id) {
  const { api, file } = local
  const list = await api('/workflows')
  assert.equal(list.length, 1)
  assert.equal(list[0].id, id)
  const w = await api('/workflows/' + id)
  assert.equal(w.template_id, 'genome_qc')
  assert.equal(w.state, 'completed')
  assert.equal(w.input_file_id, file)
  assert.deepEqual(
    w.steps.map((s) => s.tool_id),
    operations,
  )
  assert.equal(new Set(w.steps.map((s) => s.job_id)).size, operations.length)
  const jobs = await Promise.all(
    w.steps.map(async (s) => {
      assert.equal(s.workflow_id, id)
      assert.equal(s.state, 'completed')
      const job = await api('/jobs/' + s.job_id)
      assert.equal(job.id, s.job_id)
      assert.equal(job.kind, s.tool_id)
      assert.equal(job.state, 'completed')
      assert.equal(job.input_file_id, file)
      return job
    }),
  )
  assert.equal(jobs[0].result.passed, true)
  assert.equal(jobs[1].result['QC-passed reads'].primary, 132)
  assert.deepEqual(jobs[2].result.depth_bins, expectedBins)
  assert.equal(jobs[3].result.rows.length, 1)
  const row = jobs[3].result.rows[0]
  assert.equal(row.end, 512)
  assert.equal(row.cov_bases, 448)
  assert.equal(row.coverage_pct, 87.5)
  assert(Math.abs(row.mean_depth - 20.1875) < 0.001)
  return jobs
}

async function save(page, button, name, root, language, sensitive) {
  const [download] = await Promise.all([page.waitForEvent('download'), button.click()])
  assert.equal(download.suggestedFilename(), name)
  const out = join(root, name)
  await download.saveAs(out)
  const bytes = readFileSync(out)
  assert(bytes.length > 1000)
  const doc = await PDFDocument.load(bytes)
  assert.equal(doc.getPageCount(), 1)
  assert.equal(doc.getCreator(), 'GenomeDock')
  assert.equal(sensitive(doc.getTitle()), false)
  const en = language === 'en'
  if (name === 'GenomeDock-Workspace.pdf') {
    assert(doc.getTitle().includes(en ? 'Workspace summary' : '工作区统计摘要'))
    assert(doc.getPage(0).node.Resources().lookup(PDFName.of('XObject')).keys().length > 0)
  } else {
    assert(doc.getTitle().includes(en ? 'Whole-genome quality report' : '全基因组综合质控'))
    const lines = qcLines(doc.getPage(0))
    assert(!sensitive(lines.join('\n')))
    const after = (label) => {
      const i = lines.indexOf(label)
      assert(i >= 0)
      return lines[i + 1]
    }
    assert.equal(after(en ? 'Mean depth' : '平均深度'), '20.19×')
    assert.equal(after(en ? 'Breadth ≥1×' : '覆盖广度 ≥1×'), '87.5%')
    assert.equal(after(en ? 'Primary reads' : '主读段数'), '132')
    const labels = ['1–4×', '5–9×', '10–19×', '20–29×', '30–49×', '≥50×']
    assert.deepEqual(
      labels.map((label) => Number(after(label))),
      expectedBins,
    )
    assert(lines.join('|').includes('1|512|448|20.19×|87.5%'))
  }
}

async function scenario(session, language, width) {
  const mark = (label) => step(language + ' ' + width + 'px ' + label)
  const en = language === 'en'
  const local = await setup(session, language)
  const { ctx, api, file, reference, fixture: f, base, externalRequests } = local
  const page = await ctx.newPage()
  const expected = {
    template_id: 'genome_qc',
    file_id: file,
    reference_id: reference,
    target_reference_id: null,
    confirm_realign: false,
    resumable: false,
  }
  const requests = [],
    previews = []
  const followup = en
    ? 'Draw a depth distribution chart for that report again'
    : '再帮我把刚才这份报告的深度分布画成图'
  const privateWords = [
    basename(session.root),
    'qaMachineRead',
    'qaSyntheticContig',
    'ACGTTAGCACGTTAGC',
    ...f.paths.map((x) => basename(x)),
    ...f.before,
  ]
  const sensitive = (text) => privateWords.some((v) => String(text).toLowerCase().includes(v.toLowerCase()))
  let pageErrors = 0,
    unexpected = 0,
    downloads = 0
  page.on('pageerror', () => pageErrors++)
  page.on('download', () => downloads++)
  page.on('websocket', () => unexpected++)
  if (ctx.routeWebSocket)
    await ctx.routeWebSocket('**/*', (socket) => {
      unexpected++
      return socket.close()
    })
  await ctx.route(base + '/api/v1/assistant/plan', (route) => {
    unexpected++
    return route.abort()
  })
  page.on('request', (req) => {
    const url = new URL(req.url())
    const body = req.postData() || ''
    if (
      url.origin !== base ||
      sensitive(decodeURIComponent(url.href)) ||
      sensitive(body) ||
      body.includes('做一次综合质控') ||
      body.includes('run QC then make a chart') ||
      body.includes(followup)
    )
      unexpected++
    if (url.pathname === '/api/v1/workflows' && req.method() === 'POST') requests.push(JSON.parse(body))
    if (url.pathname === '/api/v1/workflows/genome/preview' && req.method() === 'POST')
      previews.push(JSON.parse(body))
    if (
      req.method() === 'POST' &&
      (url.pathname === '/api/v1/jobs' || /chat|completion|model|assistant/i.test(url.pathname))
    )
      unexpected++
  })
  page.setDefaultTimeout(20000)
  await page.setViewportSize({ width, height: en ? 1020 : 850 })
  const by = (name) => page.locator('[data-test=assistant-' + name + ']')
  const surface = page.locator('.assistant-surface:not(.enter)')
  const send = async (text) => {
    await by('input').fill(text)
    await by('input').press('Enter')
  }
  const open = async () => {
    await page.goto(base + '/', { waitUntil: 'domcontentloaded' })
    await by('open').click()
    await surface.waitFor()
    await by('input').waitFor()
  }
  const verifyPage = async () => {
    assert.equal(pageErrors, 0)
    assert.equal(unexpected, 0)
    assert.equal(externalRequests(), 0)
    const persisted = await page.evaluate(() => JSON.stringify([localStorage, sessionStorage]))
    assert(
      !sensitive(persisted) &&
        !persisted.includes('做一次综合质控') &&
        !persisted.includes('run QC then make a chart') &&
        !persisted.includes(followup),
    )
    assert(!sensitive(page.url()))
    assert(!(await page.evaluate(() => document.documentElement.scrollWidth > window.innerWidth + 1)))
    assert(!(await surface.evaluate((el) => el.scrollWidth > el.clientWidth + 1)))
    assert(
      !(await by('results').evaluateAll((cards) => cards.some((el) => el.scrollWidth > el.clientWidth + 1))),
    )
  }
  const shot = async (suffix, target) => {
    const dir = process.env.GD_QA_SHOTS
    if (!dir) return
    await page.evaluate(() => document.fonts.ready)
    if (target) await target.evaluate((node) => node.scrollIntoView({ behavior: 'instant', block: 'center' }))
    // No full path is ever needed. All names shown in the picker are synthetic.
    assert(!(await surface.innerText()).toLowerCase().includes(basename(session.root).toLowerCase()))
    mkdirSync(resolve(dir), { recursive: true })
    await page.screenshot({
      path: join(resolve(dir), 'assistant-' + suffix + '-' + language + '-' + width + '.png'),
      animations: 'disabled',
    })
  }

  mark('aggregate PDF before any report is selected')
  await open()
  await send(en ? 'Prepare a PDF' : '生成 PDF 报告')
  await by('download').waitFor()
  assert.equal(downloads, 0)
  assert.equal(requests.length, 0)
  assert((await by('results').innerText()).includes(en ? 'No personal QC results' : '不含个人质控'))
  assert(!sensitive(await by('results').innerHTML()))
  await verifyPage()
  await shot('workspace', by('download'))
  await save(page, by('download'), 'GenomeDock-Workspace.pdf', session.root, language, sensitive)
  assert.equal(downloads, 1)

  mark('new local conversation and explicit choices')
  await open()
  assert.equal(await by('download').count(), 0)
  await send(en ? 'run QC then make a chart and a pdf report' : '做一次综合质控，再画图并出 PDF 报告')
  await by('qc-file').waitFor()
  assert(await by('qc-start').isDisabled())
  assert.equal(await by('qc-file').inputValue(), '')
  await by('qc-file').selectOption(file)
  assert.equal(await by('qc-reference').inputValue(), '')
  await by('qc-reference').selectOption(reference)
  mark('verified reference and preview without starting a job')
  await by('qc-preview').waitFor()
  assert.deepEqual(previews, [expected])
  assert.equal(await by('qc-confirm').isChecked(), false)
  assert(await by('qc-start').isDisabled())
  assert.equal((await api('/workflows')).length, 0)
  assert.equal(await by('qc-paths').getAttribute('aria-expanded'), 'false')
  await verifyPage()
  await shot('preview', by('qc-start'))
  await by('qc-confirm').check()
  assert.equal(requests.length, 0)
  assert.equal(downloads, 1)
  mark('one confirmed workflow with four jobs')
  const [created] = await Promise.all([
    page.waitForResponse((r) => r.request().method() === 'POST' && r.url() === base + '/api/v1/workflows'),
    by('qc-start').click(),
  ])
  assert.equal(created.status(), 200)
  const receipt = await created.json()
  assert.equal(receipt.input_file_id, file)
  assert.deepEqual(requests, [expected])
  assert.deepEqual(previews, [expected, expected])
  await by('progress').waitFor()
  await page.locator('[data-test=assistant-progress][data-state=completed]').waitFor({ timeout: 60000 })
  const jobs = await verifyWorkflow(local, receipt.id)
  assert((await by('progress').innerText()).includes(receipt.id.slice(0, 8)))

  mark('same workflow for chart and PDF preview')
  await by('download').waitFor()
  assert.equal(downloads, 1)
  const cards = by('results')
  assert.equal(await cards.count(), 2)
  for (const card of [cards.first(), cards.last()]) {
    await card.locator('.graph').waitFor()
    assert.equal(await card.locator('[data-test=assistant-run]').inputValue(), receipt.id)
    assert(!sensitive(await card.innerHTML()))
    const metrics = await card.locator('dd').allTextContents()
    assert.equal(metrics[0], jobs[3].result.mean_depth.toFixed(2) + '×')
    assert.equal(metrics[1], '87.5%')
    assert.equal(metrics[4], '132')
    assert.equal(metrics[5], '512')
    assert.deepEqual((await card.locator('.bar b').allTextContents()).map(Number), expectedBins)
  }
  const chart = cards.first()
  await chart.locator('.bar').nth(3).click()
  assert((await chart.locator('.annotation').innerText()).includes('28.57%'))
  await verifyPage()
  await shot('chart', chart.locator('.graph'))
  await chart.locator('[data-test=assistant-sequences]').click()
  assert.equal(await chart.locator('.bar').count(), 1)
  await chart.locator('.bar').click()
  assert((await chart.locator('.annotation').innerText()).includes('448 / 512 bp'))
  assert(!sensitive(await chart.innerText()))
  await verifyPage()
  await shot('qc-pdf', by('download'))
  mark('user download and PDF content checks')
  await save(page, by('download'), 'GenomeDock-WGS-QC.pdf', session.root, language, sensitive)
  mark('follow-up in the same conversation reuses the selected QC workflow')
  const linked = by('forget')
  assert((await linked.innerText()).includes(receipt.id.slice(0, 8)))
  const originalJobs = (await api('/jobs?group=all')).total
  await send(followup)
  const repeated = cards.nth(2)
  await repeated.locator('.graph').waitFor()
  assert.equal(await cards.count(), 3)
  assert.equal(await repeated.locator('[data-test=assistant-run]').inputValue(), receipt.id)
  assert.deepEqual(
    await repeated.locator('dd').allTextContents(),
    await chart.locator('dd').allTextContents(),
  )
  assert.deepEqual((await repeated.locator('.bar b').allTextContents()).map(Number), expectedBins)
  assert.equal(await repeated.locator('[data-test=assistant-download]').count(), 0)
  assert(!sensitive(await repeated.innerHTML()))
  await verifyPage()
  if (!en && process.env.GD_QA_SHOTS) {
    mark('Chinese desktop follow-up screenshot')
    // Use Chromium's viewport scale (like zooming out), without changing the
    // DOM or hiding controls. Fit the prompt and complete card in one frame.
    const cdp = await ctx.newCDPSession(page)
    const viewport = page.viewportSize()
    try {
      await page.setViewportSize({ width: 1440, height: 1080 })
      const bubble = surface.locator('.bubble').last()
      assert.equal(await bubble.innerText(), followup)
      await page.evaluate(() => document.fonts.ready)
      const stream = by('stream')
      let fits = false
      for (const scale of [1, 0.9, 5 / 6, 0.8, 0.75]) {
        await cdp.send('Emulation.setDeviceMetricsOverride', {
          width: Math.round(1440 / scale),
          height: Math.round(1080 / scale),
          deviceScaleFactor: scale,
          mobile: false,
        })
        await bubble.evaluate((node) => node.scrollIntoView({ block: 'start', behavior: 'instant' }))
        const [box, prompt, card] = await Promise.all(
          [stream, bubble, repeated].map((el) => el.boundingBox()),
        )
        if (prompt.y >= box.y - 1 && card.y + card.height <= box.y + box.height - 2) {
          fits = true
          break
        }
      }
      assert(fits)
      assert(!sensitive(await surface.innerText()))
      await verifyPage()
      // Playwright's page.screenshot reapplies its own viewport. Capture the
      // current device viewport directly so the validated bounds still apply.
      await page.evaluate(() => new Promise((ok) => requestAnimationFrame(() => requestAnimationFrame(ok))))
      const shot = Buffer.from(
        (await cdp.send('Page.captureScreenshot', { format: 'png', fromSurface: true })).data,
        'base64',
      )
      assert.equal(shot.readUInt32BE(16), 1440)
      assert.equal(shot.readUInt32BE(20), 1080)
      writeFileSync(join(resolve(process.env.GD_QA_SHOTS), 'assistant-followup-zh-CN-1440.png'), shot)
    } finally {
      await cdp.send('Emulation.clearDeviceMetricsOverride')
      await cdp.detach()
      await page.setViewportSize(viewport)
    }
  }
  mark('unlink QC and require a fresh explicit selection')
  await linked.click()
  await linked.waitFor({ state: 'detached' })
  await send(en ? 'Draw another depth chart' : '再画一张深度分布图')
  const unlinked = cards.nth(3)
  const picker = unlinked.locator('[data-test=assistant-run]')
  await picker.waitFor()
  assert.equal(await picker.inputValue(), '')
  assert.equal(await unlinked.locator('.graph').count(), 0)
  assert.equal(await unlinked.locator('dd').count(), 0)
  assert.equal(await linked.count(), 0)
  assert.equal(await repeated.locator('[data-test=assistant-run]').inputValue(), receipt.id)
  await picker.selectOption(receipt.id)
  await unlinked.locator('.graph').waitFor()
  assert((await linked.innerText()).includes(receipt.id.slice(0, 8)))
  assert.deepEqual((await unlinked.locator('.bar b').allTextContents()).map(Number), expectedBins)
  assert.equal((await api('/jobs?group=all')).total, originalJobs)
  assert.deepEqual(previews, [expected, expected])
  assert.equal(downloads, 2)
  assert.equal(requests.length, 1)
  assert.equal((await api('/workflows')).length, 1)
  const settings = await api('/usage-stats')
  assert.equal(settings.enabled, false)
  assert.equal(settings.offline, true)
  assert.deepEqual(f.paths.map(digest), f.before)
  await verifyPage()
  console.log(
    'PASS assistant reports: ' +
      language +
      ' ' +
      width +
      'px; one synthetic workflow, 20.19x / 87.5%, 6 bins, 2 PDFs, follow-up / unlink / reselect, no outbound requests',
  )
}

await run(
  'assistant-reports',
  async () => {
    await scenario(workspace(), 'en', 1280)
    await scenario(await freshWorkspace(), 'zh-CN', 320)
  },
  () => stage,
)
