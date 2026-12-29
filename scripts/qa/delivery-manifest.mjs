// SPDX-License-Identifier: AGPL-3.0-only
// Node 22+, same GD_QA_* settings as personal-workspace.mjs. Synthetic, offline, no real files.
import assert from 'node:assert/strict'
import { copyFileSync, mkdirSync, readFileSync, statSync, writeFileSync } from 'node:fs'
import { basename, join, resolve } from 'node:path'
import { setTimeout as sleep } from 'node:timers/promises'
import { capture } from './archive-checks.mjs'
import { connect, digest, freshWorkspace, run, workspace } from './local-session.mjs'
import { fixtures } from './read-fixtures.mjs'
import { zipEntries } from './zip-entries.mjs'

let stage = 'environment'
const shots = process.env.GD_QA_SHOTS ? resolve(process.env.GD_QA_SHOTS) : null
const marker = 'delivery-canary'
const badHash = 'fd'.repeat(32)
const filename = marker + '-SHA256SUMS.txt'

// Read the actual browser download, never navigate to an untrusted file or
// attach its contents to the application. Check the source and the parsed DOM.
async function reportContents(page, download, language, mismatch, privateValue) {
  assert.equal(download.suggestedFilename(), 'GenomeDock-Delivery.html')
  const stream = await download.createReadStream()
  const chunks = []
  for await (const chunk of stream) chunks.push(chunk)
  const html = new TextDecoder('utf-8', { fatal: true }).decode(Buffer.concat(chunks))
  await download.delete()
  assert(!privateValue(html))
  assert(
    !/<script|<iframe|<object|<embed|<form|<svg|<link|<img|https?:|javascript:|@import|url\s*\(|\s(?:src|href|on\w+)\s*=/i.test(
      html,
    ),
  )
  const report = await page.evaluate((source) => {
    const doc = new DOMParser().parseFromString(source, 'text/html')
    const policies = [...doc.querySelectorAll('meta[http-equiv]')]
    const rows = [...doc.querySelectorAll('tbody tr')]
    return {
      language: doc.documentElement.lang,
      title: doc.querySelector('h1')?.textContent.trim(),
      text: doc.body.textContent,
      policy:
        policies.length === 1 && policies[0].httpEquiv.toLowerCase() === 'content-security-policy'
          ? policies[0].content.split(';').map((d) => d.trim().toLowerCase())
          : [],
      tables: doc.querySelectorAll('table').length,
      rows: rows.map((row) => [...row.cells].map((cell) => cell.textContent.trim())),
      numbered: rows.every((row) => row.cells[0]?.tagName === 'TH'),
    }
  }, html)
  for (const name of ['default-src', 'script-src', 'connect-src', 'base-uri', 'form-action'])
    assert(report.policy.includes(name + " 'none'"))
  assert(!privateValue(report.text))
  const en = language === 'en'
  assert.equal(report.language, language)
  assert.equal(report.title, en ? 'Delivery check summary' : '交付核对单')
  assert.equal(report.tables, 1)
  assert(report.numbered)
  assert.equal(report.rows.length, 3)
  const matched = en ? 'Matched' : '一致'
  const expected = mismatch
    ? [matched, en ? 'Mismatch' : '不一致', en ? 'Pending' : '待核对']
    : [matched, matched, matched]
  for (const [i, row] of report.rows.entries()) {
    assert.equal(row.length, 4)
    assert.equal(row[0], '#' + (i + 1))
    assert.equal(row[1], expected[i])
    assert(row[2])
    // The local manifest deliberately runs in reverse order to the ledger.
    assert.deepEqual(row[3].match(/\d+/g), [String(3 - i)])
  }
  // Render only the validated synthetic document, outside the app session.
  // No cookies, script execution, network access or saved print output.
  const isolated = await page.context().browser().newContext({
    offline: true,
    javaScriptEnabled: false,
    serviceWorkers: 'block',
  })
  try {
    let requests = 0
    isolated.on('request', () => requests++)
    const sheet = await isolated.newPage()
    await sheet.setContent(html)
    for (const width of [320, 1280]) {
      await sheet.setViewportSize({ width, height: 900 })
      assert.equal(await sheet.locator('tbody tr').count(), 3)
      assert(await sheet.evaluate(() => document.documentElement.scrollWidth <= innerWidth + 1))
      if (shots && mismatch) {
        const file = 'delivery-print-' + language + '-' + width + '.png'
        writeFileSync(join(shots, file), await sheet.screenshot({ fullPage: true }), { flag: 'wx' })
      }
    }
    const pdf = await sheet.pdf({ format: 'A4', displayHeaderFooter: false, printBackground: true })
    assert.equal(pdf.subarray(0, 5).toString(), '%PDF-')
    assert.equal(requests, 0)
  } finally {
    await isolated.close()
  }
}

async function scenario(session, language, width) {
  const step = (name) => {
    stage = language + ' ' + name
  }
  const { pub, root } = session
  const { ctx, base, api, completed, externalRequests } = await connect(session, {}, step, language)
  // Exercise the system-theme setting without altering the ledger between captures.
  if (shots) await api('/settings/general', { language, theme: 'system' }, 'PUT')
  step('synthetic registration')
  const { groups } = fixtures(pub)
  const inputs = groups.flatMap((group) => group.inputs.map((f) => f.path))
  const ambiguous = 'Demo-Shared.fastq'
  const unselected = 'Demo-Extra.fastq'
  const paths = [...inputs]
  for (const [dir, name] of [
    ['a', ambiguous],
    ['b', ambiguous],
    ['c', unselected],
  ]) {
    const folder = join(pub, marker + '-' + dir)
    mkdirSync(folder)
    const path = join(folder, name)
    copyFileSync(inputs[0], path)
    paths.push(path)
  }
  const original = paths.map(digest)
  const mates = groups.find((g) => g.paired).inputs
  const outputName = basename(mates[0].path).replace(/\.(?:fq|fastq)(?:\.gz)?$/i, '') + '.reads.zip'
  const { registered } = await api('/files/register', { paths })
  assert.equal(registered.length, paths.length)
  const records = new Map(registered.map((file) => [file.id, file]))
  const jobsURL = base + '/api/v1/jobs'
  const jobs = () => api('/jobs?group=all')
  assert.equal((await jobs()).total, 0)

  // Registration above is local fixture setup. Start watching before opening the product UI.
  const privateNames = [basename(root), marker, outputName, ...paths.map((p) => basename(p))]
  const privateWords = [...privateNames, badHash, ...original].map((s) => s.toLowerCase())
  const sensitive = (value) => {
    const text = String(value).toLowerCase()
    return privateWords.some((word) => text.includes(word))
  }
  const page = await ctx.newPage()
  page.setDefaultTimeout(15000)
  await page.setViewportSize({ width, height: 960 })
  if (shots) await page.emulateMedia({ colorScheme: 'light' })
  const panel = page.locator('.delivery')
  const choices = panel.locator('.choice input')
  const by = (id) => panel.locator('[data-test=delivery-' + id + ']')
  const ledger = by('ledger')
  const details = ledger
    .locator('details')
    .filter({ has: page.locator('[data-test=delivery-manifest-file]') })
  const text = details.locator('textarea')
  const posted = []
  let confirmZip = false
  let expectingReport = false
  let reports = 0
  let errors = 0
  page.on('pageerror', () => errors++)
  page.on('download', () => {
    if (!expectingReport) errors++
    expectingReport = false
    reports++
  })
  page.on('console', (msg) => {
    if (sensitive(msg.text())) errors++
  })
  page.on('request', (req) => {
    let body = req.postData() ?? ''
    if (req.url() === jobsURL && req.method() === 'POST') {
      posted.push(req.postDataJSON())
      // A single explicit ZIP submission pins the reviewed local destination.
      // Check the exact request below. No other field or request may carry this path.
      if (confirmZip) {
        confirmZip = false
        body = body.replace('"output_dir":' + JSON.stringify(pub), '"output_dir":null')
      }
    }
    if (sensitive(decodeURIComponent(req.url())) || sensitive(body)) errors++
    if (req.url().endsWith('/archive-path')) errors++
  })
  page.on('response', (res) => {
    if (res.url().startsWith(jobsURL) && !res.headers()['cache-control']?.includes('no-store')) errors++
  })
  const privacy = async () => {
    const state = await page.evaluate(async () => ({
      url: location.href,
      history: history.state,
      session: { ...sessionStorage },
      local: { ...localStorage },
      databases: await indexedDB.databases(),
      cache: await caches.keys(),
    }))
    assert(!sensitive(JSON.stringify(state)))
    assert.equal(state.databases.length, 0)
    assert.equal(state.cache.length, 0)
    assert(!sensitive(JSON.stringify(await ctx.cookies())))
    assert.equal(errors, 0)
    assert.equal(externalRequests(), 0)
  }
  const fit = async () => {
    assert(
      await panel.evaluate(
        (el) =>
          el.scrollWidth <= el.clientWidth + 1 && document.documentElement.scrollWidth <= innerWidth + 1,
      ),
    )
  }
  const stable = async (screenWidth, scheme) => {
    const actual = await ledger.evaluate(async (node) => {
      await document.fonts.ready
      await new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve)))
      return [innerWidth, getComputedStyle(node).colorScheme]
    })
    assert.deepEqual(actual, [screenWidth, scheme])
    await fit()
  }
  const saveLedger = async (label, screenWidth, scheme) => {
    step('capture ' + label + ' ' + screenWidth + 'px ' + scheme)
    await stable(screenWidth, scheme)
    const content = await ledger.innerText()
    assert(![basename(root), marker, ...paths, ...original, badHash].some((s) => content.includes(s)))
    assert(!/[a-z]:[\\/]|\\\\|(?:^|\s)\/[a-z_]|[a-f0-9]{64}/i.test(content))
    assert.equal(await text.count(), 0) // file imports only, never capture pasted text
    assert.equal(await by('manifest-file').inputValue(), '')
    const suffix = scheme === 'dark' ? '-dark' : ''
    const file = 'delivery-' + label + '-' + language + '-' + screenWidth + suffix + '.png'
    writeFileSync(join(shots, file), await capture(ledger), { flag: 'wx' })
  }
  const shot = async (label) => {
    if (!shots) return
    mkdirSync(shots, { recursive: true })
    await saveLedger(label, width, 'light')
    const initial = page.viewportSize()
    try {
      if (width !== 1280) {
        await page.setViewportSize({ ...initial, width: 1280 })
        await saveLedger(label, 1280, 'light')
      }
      await page.emulateMedia({ colorScheme: 'dark' })
      await saveLedger(label, 1280, 'dark')
    } finally {
      await page.emulateMedia({ colorScheme: 'light' })
      if (width !== 1280) await page.setViewportSize(initial)
      await stable(width, 'light')
    }
  }
  const summary = async (total, ready, matched = 0, mismatch = 0) => {
    const selector =
      '[data-test=delivery-summary]' +
      Object.entries({ total, ready, matched, mismatch })
        .map(([key, n]) => '[data-' + key + '="' + n + '"]')
        .join('')
    await panel.locator(selector).waitFor()
    await fit()
  }
  const status = (name) => panel.locator('[data-test=delivery-state][data-status=' + name + ']').waitFor()
  const review = async () => {
    await panel.locator('.scope .primary').click()
    const toggle = details.locator('summary').first()
    await toggle.waitFor()
    if (!(await details.evaluate((el) => el.open))) await toggle.click()
    await text.waitFor()
  }
  const load = (lines) =>
    by('manifest-file').setInputFiles({
      name: filename,
      mimeType: 'text/plain',
      buffer: Buffer.from('\ufeff' + lines.join('\r\n') + '\r\n'),
    })
  const submit = async (before, preview = false) => {
    await by('review').click()
    await by('confirm').waitFor()
    assert(!(await by('confirm').isChecked()))
    assert(!(await by('start').isVisible()) || (await by('start').isDisabled()))
    assert.deepEqual(
      await ledger.locator('ol li bdi').allTextContents(),
      group.slice(before === 3 ? 2 : 0).map((file) => file.display_name),
    )
    await fit()
    if (preview) await shot('review')
    step('explicit confirmation after ' + before + ' jobs')
    await by('confirm').check()
    assert.equal(posted.length, before)
    assert.equal((await jobs()).total, before)
    await by('start').click()
  }

  step('open delivery and choose same-name files')
  await page.goto(base + '/personal', { waitUntil: 'domcontentloaded' })
  await choices.nth(paths.length - 1).waitFor()
  assert.equal(await choices.count(), records.size)
  assert.match(await panel.locator('h2').first().innerText(), language === 'en' ? /Delivery/i : /验收/)
  const order = await choices.evaluateAll((nodes) => nodes.map((n) => n.value))
  assert.deepEqual(new Set(order), new Set(records.keys()))
  const group = order.map((id) => records.get(id)).filter((f) => inputs.includes(f.path))
  assert.equal(group.length, 3)
  // Fixture order defines R1/R2. Registration, UI and manifest order can differ.
  const [r1, r2] = mates.map((input) => group.find((f) => f.path === input.path))
  assert(r1 && r2 && r1.id !== r2.id)
  const choicesPanel = panel.locator('[data-test=archive-options]')
  await choicesPanel.waitFor()
  assert.equal(await by('instrument').getAttribute('href'), '/convert?kind=instrument_zip')
  assert.equal(await by('reads').getAttribute('href'), '/convert?kind=reads_pack')
  await fit()
  const packPair = by('pack-pair')
  const select = async (target) => {
    // Select in reverse to distinguish displayed order from click order.
    for (let i = order.length - 1; i >= 0; i--) await choices.nth(i).setChecked(target(records.get(order[i])))
    await review()
  }
  await select((f) => f.display_name !== unselected)
  assert.equal(await choicesPanel.count(), 0)
  const [a, b, c] = group
  const sum = (f) => original[paths.indexOf(f.path)]
  const line = (f, hash = sum(f)) => hash + '  ' + f.display_name
  const correct = [line(c), line(b), sum(a).toUpperCase() + ' *' + a.display_name]
  const report = by('report')
  const preview = by('report-preview')
  const reportUnavailable = async () => {
    assert(!(await report.isVisible()) || (await report.isDisabled()))
    assert(!(await by('report-confirm').isVisible()))
  }
  // Observe only the browser, after synchronization and before the separate
  // export confirmation. No lookups or navigation are needed to focus a row.
  async function localNavigation(test) {
    const url = page.url()
    const before = posted.length
    const count = reports
    let requests = 0
    let navigations = 0
    const request = () => requests++
    const navigate = () => navigations++
    page.on('request', request)
    page.on('framenavigated', navigate)
    try {
      await test()
      await fit()
      await privacy()
      assert.equal(requests, 0)
      assert.equal(navigations, 0)
      assert.equal(page.url(), url)
      assert.equal(posted.length, before)
      assert.equal(reports, count)
    } finally {
      page.off('request', request)
      page.off('framenavigated', navigate)
    }
  }
  async function jumpBack(button, number, keyboard = false) {
    assert.equal(await button.getAttribute('data-number'), String(number))
    assert(await button.evaluate((el) => el instanceof HTMLButtonElement))
    if (keyboard) await button.press('Enter')
    else await button.click()
    const file = panel.locator('#delivery-file-' + number)
    await file.and(page.locator(':focus')).waitFor()
    const back = panel.locator('button[data-test=delivery-return]:visible')
    await back.waitFor()
    assert.equal(await back.count(), 1)
    await fit()
    if (keyboard) {
      await page.keyboard.press('Tab')
      assert(await back.evaluate((el) => el === document.activeElement))
      await page.keyboard.press('Enter')
    } else await back.click()
    await button.and(page.locator(':focus')).waitFor()
  }
  const filter = (key) => by('report-filter-' + key)
  const reportJump = preview.locator('button[data-test=delivery-report-jump]:visible')
  async function verifyFilter(key, numbers) {
    for (const state of ['all', 'mismatch', 'pending', 'review']) {
      const control = filter(state)
      assert(await control.evaluate((el) => el instanceof HTMLButtonElement))
      assert.equal(await control.getAttribute('aria-pressed'), String(key === state))
      assert(
        await control.locator('span').evaluate((count) => {
          const range = document.createRange()
          range.selectNodeContents(count)
          return range.getClientRects().length === 1 && count.scrollWidth <= count.clientWidth + 1
        }),
      )
    }
    assert.deepEqual(
      await reportJump.evaluateAll((rows) => rows.map((row) => Number(row.dataset.number))),
      numbers,
    )
    await fit()
  }
  async function browseReport(mismatch, privateValue) {
    step('local report filters, file focus and return')
    await localNavigation(async () => {
      await verifyFilter('all', [1, 2, 3])
      assert(await filter('review').isDisabled())
      if (!mismatch) {
        assert(await filter('mismatch').isDisabled())
        assert(await filter('pending').isDisabled())
        return
      }
      for (const [state, number] of [
        ['pending', 3],
        ['mismatch', 2],
      ]) {
        await filter(state).click()
        await verifyFilter(state, [number])
        await jumpBack(reportJump, number, state === 'pending')
        await verifyFilter(state, [number])
        assert(!privateValue(await preview.innerText()))
        if (state === 'pending') {
          await filter('all').click()
          await verifyFilter('all', [1, 2, 3])
        }
      }
      // Keep the single mismatching row selected during download. The existing
      // HTML checks below must still find all three original numbered entries.
      if (shots) {
        await stable(width, 'light')
        assert(!privateValue(await preview.innerText()))
        const file = 'delivery-filter-' + language + '-' + width + '.png'
        writeFileSync(join(shots, file), await capture(preview), { flag: 'wx' })
      }
    })
  }
  function privacyCheck(snapshot) {
    const privateIds = [
      ...records.keys(),
      ...snapshot.items.map((job) => job.id),
      ...posted.map((req) => req.client_request_id),
    ].map((id) => id.slice(0, 8).toLowerCase())
    return (value) =>
      sensitive(value) ||
      privateIds.some((id) => value.toLowerCase().includes(id)) ||
      /[a-f0-9]{64}|[a-z]:[\\/]|\\\\|\/api\/v1\/|\/(?:home|tmp|users|var)\/|\.(?:fastq|fq)(?:\.gz)?\b/i.test(
        value,
      )
  }
  async function exportReport(mismatch) {
    const measured = mismatch ? [a, b] : group
    const snapshot = await jobs()
    const before = reports
    const privateValue = privacyCheck(snapshot)

    // A files_changed event can trigger an independent refresh at the end of a batch.
    // Wait for the export control, then watch only requests issued during confirmation.
    step('stable report preview, dismiss without download')
    await by('refreshing').waitFor({ state: 'hidden' })
    await report.click()
    await preview.waitFor()
    await fit()
    assert(!privateValue(await preview.innerText()))
    if (shots && mismatch) {
      await stable(width, 'light')
      const file = 'delivery-report-' + language + '-' + width + '.png'
      writeFileSync(join(shots, file), await capture(preview), { flag: 'wx' })
    }
    await by('report-cancel').click()
    await preview.waitFor({ state: 'hidden' })
    assert.equal(reports, before)
    await privacy()

    step('explicit download, recheck measured registrations only')
    await report.click()
    await by('report-confirm').waitFor()
    assert.equal(reports, before)
    await browseReport(mismatch, privateValue)
    step('download every entry regardless of preview filter')
    const reads = []
    const responses = []
    const detailsURL = base + '/api/v1/files/'
    const watch = (req) => {
      const url = req.url()
      if (!url.startsWith(base + '/api/v1/')) return
      if (req.method() !== 'GET' || req.postData() !== null) errors++
      if (url.startsWith(detailsURL)) reads.push(url)
    }
    const response = (res) => {
      if (res.url().startsWith(detailsURL) && res.status() === 200) responses.push(res.url())
    }
    page.on('request', watch)
    page.on('response', response)
    expectingReport = true
    let download
    try {
      ;[download] = await Promise.all([page.waitForEvent('download'), by('report-confirm').click()])
    } finally {
      expectingReport = false
      page.off('request', watch)
      page.off('response', response)
    }
    const expected = measured.map((f) => detailsURL + f.id).sort()
    assert.deepEqual(reads.sort(), expected)
    assert.deepEqual(responses.sort(), expected)
    assert.equal(reports, before + 1)
    step(mismatch ? 'partial report with pending and mismatched files' : 'matched report after repair')
    await reportContents(page, download, language, mismatch, privateValue)
    assert.equal((await jobs()).total, snapshot.total)
    assert.equal(posted.length, snapshot.total)
    await privacy()
  }
  step('reject unsafe, ambiguous, duplicate, invalid, conflicting and unselected lines')
  await load([
    sum(a) + '  ' + ambiguous,
    sum(b) + '  ../' + marker + '/' + b.display_name,
    line(a),
    line(a),
    'oops  ' + b.display_name,
    sum(a) + '  ' + unselected,
    line(c),
    line(c, badHash),
  ])
  await by('issue').nth(7).waitFor()
  const reasons = await by('issue').evaluateAll((nodes) => nodes.map((node) => node.dataset.reason))
  assert.deepEqual(reasons, [
    'ambiguous',
    'unsafe',
    'duplicate',
    'duplicate',
    'invalid',
    'unselected',
    'conflict',
    'conflict',
  ])
  await summary(5, 0)
  await reportUnavailable()
  assert.equal(await by('review').count(), 0)
  assert.equal(posted.length, 0)
  await privacy()
  await shot('issues')
  step('only unambiguous issue lines can jump back and forth')
  const selected = order.filter((id) => records.get(id).display_name !== unselected)
  await localNavigation(async () => {
    const targets = [null, null, a, a, b, null, c, c]
    for (const [index, target] of targets.entries()) {
      const line = by('issue').nth(index)
      const button = line.locator('[data-test=delivery-issue-jump]')
      assert.equal(await button.count(), target ? 1 : 0)
      if (target) await jumpBack(button, selected.indexOf(target.id) + 1, index === 3)
    }
  })
  await summary(5, 0)
  step('4096 nonblank entries, filtered page 512 and exact physical line numbers')
  await localNavigation(async () => {
    // The valid first line is not an issue. Blank lines still count for lookup,
    // even though only the nonblank entries count towards the import limit.
    await load([
      line(b),
      ...Array(4089).fill(marker),
      line(c),
      '\r\n'.repeat(100000) + line(c, badHash),
      sum(b) + '  ../' + marker,
      line(a),
      line(a),
      sum(a) + '  ' + unselected,
    ])
    await summary(5, 1)
    const issues = by('issues')
    const reason = by('issue-reason')
    const input = by('issue-line')
    const current = by('issue').and(page.locator('[aria-current=true]'))
    const numbers = () => by('issue').evaluateAll((rows) => rows.map((r) => Number(r.dataset.line)))
    const locate = async (number) => {
      await input.fill(String(number))
      await input.press('Enter')
      await current.and(page.locator(':focus')).waitFor()
      assert.equal(await current.getAttribute('data-line'), String(number))
      assert(!sensitive(await issues.innerHTML()))
      assert(
        await issues.evaluate((node) =>
          [node, ...node.querySelectorAll('[data-test=delivery-issue], button')].every(
            (el) => el.scrollWidth <= el.clientWidth + 1,
          ),
        ),
      )
      await fit()
    }
    // The wrapped label is decorative. Native names and key handling must work.
    const picker = issues.getByRole('combobox', {
      name: language === 'en' ? 'Filter by reason' : '按原因筛选',
      exact: true,
    })
    await picker.press('ArrowDown')
    assert.equal(await reason.inputValue(), 'invalid')
    await picker.press('Tab')
    assert(await input.evaluate((el) => el === document.activeElement))
    await locate(4090)
    assert.equal(await reason.inputValue(), 'invalid')
    assert.deepEqual(await numbers(), [4090])
    step('readable filter counts at twice the text size')
    const viewport = page.viewportSize()
    const initialFont = await page.evaluate(() => document.documentElement.style.fontSize)
    try {
      await page.setViewportSize({ ...viewport, width: 320 })
      await page.evaluate(() => {
        document.documentElement.style.fontSize = '32px'
      })
      const selectedLabel = issues.locator('.selected')
      const option = await reason.evaluate((el) => el.selectedOptions[0].textContent.trim())
      assert.equal((await selectedLabel.textContent()).trim(), option)
      assert.equal(await selectedLabel.locator('.amount').innerText(), '· 4089')
      assert(
        await selectedLabel.evaluate((el) => {
          const amount = el.querySelector('.amount')
          const rect = amount.getBoundingClientRect()
          const bounds = el.getBoundingClientRect()
          return (
            amount.getClientRects().length === 1 &&
            rect.left >= bounds.left &&
            rect.right <= el.querySelector('svg').getBoundingClientRect().left &&
            rect.top >= bounds.top &&
            rect.bottom <= bounds.bottom &&
            el.scrollWidth <= el.clientWidth + 1 &&
            el.scrollHeight <= el.clientHeight + 1
          )
        }),
      )
      await reason.focus()
      assert.equal(await reason.evaluate((el) => el === document.activeElement), true)
    } finally {
      await page.evaluate((font) => {
        document.documentElement.style.fontSize = font
      }, initialFont)
      await page.setViewportSize(viewport)
    }
    step('invalid drafts and blank lines preserve the current issue page')
    // Simulate actual keystrokes. A numeric suffix must not become a new query.
    for (const draft of ['4.2', '4e3', '123456789']) {
      await input.fill('')
      await input.pressSequentially(draft)
      await input.press('Enter')
      assert.equal(await current.count(), 0)
      assert.equal(await input.getAttribute('aria-invalid'), 'true')
      assert.deepEqual(await numbers(), [4090])
    }
    // Supply the event's own synthetic payload without touching the system clipboard.
    await input.fill('2')
    const rejected = await input.evaluate((el) => {
      const data = new DataTransfer()
      data.setData('text/plain', '1\r\n2')
      return !el.dispatchEvent(new ClipboardEvent('paste', { clipboardData: data, cancelable: true }))
    })
    assert(rejected)
    await input.press('Enter')
    assert.equal(await current.count(), 0)
    assert.deepEqual(await numbers(), [4090])
    for (const missing of ['100000', '1']) {
      await input.fill(missing)
      await by('issue-find').click()
      await by('issue-notice').waitFor()
      assert((await by('issue-notice').innerText()).trim())
      assert(!sensitive(await issues.innerHTML()))
      assert.equal(await reason.inputValue(), 'invalid')
      assert.deepEqual(await numbers(), [4090])
      await fit()
    }
    step('lookup outside the filter, keyboard file focus and exact return')
    await reason.selectOption('duplicate')
    assert.deepEqual(await numbers(), [104094, 104095])
    await locate(104092)
    assert.equal(await reason.inputValue(), 'all')
    assert.deepEqual(await numbers(), [4090, 4091, 104092, 104093, 104094, 104095, 104096])
    if (shots) {
      await stable(width, 'light')
      const file = 'delivery-lookup-' + language + '-' + width + '.png'
      writeFileSync(join(shots, file), await capture(issues), { flag: 'wx' })
    }
    const jump = current.locator('[data-test=delivery-issue-jump]')
    await page.keyboard.press('Tab')
    assert(await jump.evaluate((button) => button === document.activeElement))
    await jumpBack(jump, selected.indexOf(c.id) + 1, true)
    assert.equal(await current.getAttribute('data-line'), '104092')
    await reason.selectOption('unsafe')
    assert.equal(await input.inputValue(), '')
    assert.deepEqual(await numbers(), [104093])
    await locate(104093)
    assert.equal(await reason.inputValue(), 'unsafe')
    assert.equal(await by('issue-jump').count(), 0)
    await page.keyboard.press('Escape')
    assert.equal(await current.count(), 0)
    assert.equal(await reason.inputValue(), 'unsafe')
    assert.deepEqual(await numbers(), [104093])
    await by('issue-reset').click()
    assert.equal(await reason.inputValue(), 'all')
    assert.equal(await input.inputValue(), '')
    assert.deepEqual(await numbers(), [2, 3, 4, 5, 6, 7, 8, 9])
    assert(await reason.evaluate((el) => document.activeElement === el))
    await by('issue-next').press('Enter')
    await by('issue').first().and(page.locator(':focus')).waitFor()
    assert.deepEqual(await numbers(), [10, 11, 12, 13, 14, 15, 16, 17])
    await summary(5, 1)
    await reportUnavailable()
  })
  assert.equal((await jobs()).total, 0)
  await by('manifest-clear').click()
  assert.equal(await text.inputValue(), '')
  assert.equal(await by('issue').count(), 0)

  step('stop after one dispatched request')
  await select((f) => inputs.includes(f.path))
  await summary(3, 0)
  await text.fill(correct.join('\n'))
  await summary(3, 3)
  await reportUnavailable()
  // Hold the first real response. The server creates the job; the UI cannot yet advance.
  const release = Promise.withResolvers()
  const arrived = Promise.withResolvers()
  let held = false
  await page.route(jobsURL, async (route) => {
    if (route.request().method() !== 'POST' || held) return route.fallback()
    held = true
    try {
      const response = await route.fetch({ maxRedirects: 0, timeout: 10000 })
      assert.equal(response.status(), 200)
      arrived.resolve()
      await release.promise
      await route.fulfill({ response })
    } catch {
      errors++
      arrived.resolve()
      await route.abort().catch(() => {})
    }
  })
  try {
    await submit(0)
    step('hold the first real job response')
    const result = await Promise.race([arrived.promise, sleep(12000, 'timeout', { ref: false })])
    assert.notEqual(result, 'timeout')
    await status('running')
    await reportUnavailable()
    await by('stop').click()
    assert.equal(posted.length, 1)
    assert.equal((await jobs()).total, 1)
  } finally {
    release.resolve()
  }
  await status('stopped')
  await summary(3, 2, 1)
  await page.unroute(jobsURL)
  const stopped = await jobs()
  assert.equal(stopped.total, 1)
  const firstJob = stopped.items[0]
  assert.equal(firstJob.input_file_id, a.id)
  assert.equal(firstJob.state, 'completed')
  const jobHref = await by('job').getAttribute('href')
  assert.equal(jobHref, '/jobs?id=' + firstJob.id)
  assert.equal(await packPair.count(), 0)

  step('fresh check ignores old cached hashes and stops at the first mismatch')
  await review()
  await load([line(c), line(b, badHash), line(a)])
  await summary(3, 3)
  await reportUnavailable()
  await submit(1, true)
  step('first mismatch stops the remaining list')
  await status('mismatch')
  await summary(3, 1, 1, 1)
  assert.equal(await packPair.count(), 0)
  assert.equal(await by('review').count(), 0)
  assert.deepEqual(
    posted.map((p) => p.file_id),
    [a.id, a.id, b.id],
  )
  assert.equal((await jobs()).total, 3)
  await privacy()
  await exportReport(true)

  step('pin the mismatched list and compare its correction without starting jobs')
  await by('refreshing').waitFor({ state: 'hidden' })
  const privateValue = privacyCheck(await jobs())
  await localNavigation(async () => {
    const comparison = by('comparison')
    const checkRows = async (expected) => {
      const actual = await by('compare-row').evaluateAll((rows) =>
        rows.map(({ dataset }) => [Number(dataset.number), dataset.before, dataset.after]),
      )
      assert.deepEqual(actual, expected)
      assert(!privateValue(await comparison.innerText()))
      // The SVG namespace in inline icons is not a drive path.
      assert(!privateValue((await comparison.innerHTML()).replaceAll('http://www.w3.org/2000/svg', '')))
      assert(
        await comparison.evaluate((node) =>
          [node, ...node.querySelectorAll('[data-test=delivery-compare-row], button')].every(
            (el) => el.scrollWidth <= el.clientWidth + 1,
          ),
        ),
      )
      await fit()
    }
    const pending = [3, 'pending', 'pending']
    const resolved = [2, 'mismatch', 'match']
    const count = (key) =>
      by('compare-' + key)
        .locator('span')
        .innerText()
    await by('compare-start').click()
    await comparison.waitFor()
    assert.equal(await count('open'), '2')
    assert.equal(await count('resolved'), '0')
    await checkRows([[2, 'mismatch', 'mismatch'], pending])
    step('replace the local list, reconcile existing reads and confirm only the remainder')
    await load(correct)
    await summary(3, 1, 2)
    await checkRows([pending])
    assert.equal(await count('open'), '1')
    assert.equal(await count('resolved'), '1')
    await by('compare-resolved').click()
    await checkRows([resolved])
    if (shots) {
      await stable(width, 'light')
      assert.equal(await text.count(), 0)
      assert(!privateValue(await comparison.innerText()))
      const file = 'delivery-compare-' + language + '-' + width + '.png'
      writeFileSync(join(shots, file), await capture(comparison), { flag: 'wx' })
    }
    step('return to the resolved row by keyboard and end the comparison')
    await jumpBack(by('compare-jump'), 2, true)
    await checkRows([resolved])
    await by('compare-open').click()
    await checkRows([pending])
    await by('compare-end').click()
    await comparison.waitFor({ state: 'hidden' })
    await summary(3, 1, 2)
  })
  assert.equal((await jobs()).total, 3)
  await submit(3)
  await status('complete')
  await summary(3, 0, 3)
  assert.deepEqual(
    posted.map((p) => p.file_id),
    [a.id, a.id, b.id, c.id],
  )
  assert.equal(new Set(posted.map((p) => p.client_request_id)).size, 4)
  for (const p of posted) {
    assert.deepEqual(Object.keys(p).sort(), ['client_request_id', 'file_id', 'kind'])
    assert.equal(p.kind, 'sha256')
    assert(p.client_request_id)
  }
  await shot('manifest')
  await exportReport(false)
  step('authenticated readback, event log privacy and original bytes')
  const { items, total } = await jobs()
  assert.equal(total, 4)
  assert.equal(items.length, 4)
  for (const job of items) {
    assert.equal(job.kind, 'sha256')
    assert.equal(job.state, 'completed')
    const { sha256, ...metadata } = job.result
    assert.equal(sha256, sum(records.get(job.input_file_id)))
    assert(!sensitive(JSON.stringify({ ...job, result: metadata })))
    assert(!sensitive(JSON.stringify(await api('/jobs/' + job.id + '/events'))))
  }
  const unauthorized = await fetch(jobsURL + '/' + items[0].id, {
    redirect: 'error',
    signal: AbortSignal.timeout(5000),
  })
  assert.equal(unauthorized.status, 401)
  assert.match(unauthorized.headers.get('cache-control') ?? '', /no-store/)
  assert(!sensitive(await unauthorized.text()))
  assert.deepEqual(paths.map(digest), original)
  await privacy()

  step('changing just R2 revokes the pair, restoring the list reuses the completed checks')
  await packPair.waitFor()
  await load(group.map((f) => line(f, f.id === r2.id ? badHash : sum(f))))
  await summary(3, 0, 2, 1)
  assert.equal(await packPair.count(), 0)
  await load(correct)
  await summary(3, 0, 3)
  await packPair.waitFor()
  assert.equal(await packPair.count(), 1)
  assert.equal(
    await packPair.evaluate((el) => el.closest('article')?.id),
    'delivery-file-' + (group.indexOf(r1) + 1),
  )
  const pairHref = '/convert?kind=reads_pack&file=' + r1.id + '&mate=' + r2.id
  assert.equal(await packPair.getAttribute('href'), pairHref)
  assert(!sensitive(pairHref))
  assert.equal(posted.length, 4)
  await privacy()

  step('handoff by ID only, with both mates preselected but no archive submission')
  await packPair.click()
  await page.waitForURL(base + pairHref)
  await page.locator('[data-test=read-pair-prefilled]').waitFor()
  assert.equal(await page.locator('[data-test=read-pair-rejected]').count(), 0)
  const paired = async (expectedJobs = 4) => {
    assert(await page.locator('input[name=read-layout][value=paired]').isChecked())
    assert.equal(await page.locator('[data-test=read-first]').inputValue(), r1.id)
    assert.equal(await page.locator('[data-test=read-second]').inputValue(), r2.id)
    assert.equal(page.url(), base + pairHref)
    assert(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth + 1))
    assert.equal(posted.length, expectedJobs)
    assert.equal((await jobs()).total, expectedJobs)
    await privacy()
  }
  assert(await page.locator('input[name=read-mode][value=reads_zip]').isChecked())
  await paired()
  await page.locator('input[name=read-mode][value=reads_cram]').check()
  assert.equal(await page.locator('[data-test=pack-reference]').inputValue(), '')
  assert(await page.locator('[data-test=pack-start]').isDisabled())
  await paired()

  step('back to delivery clears selections, checks and manifest before any reload')
  await page.goBack()
  await page.waitForURL(base + '/personal')
  await choices.nth(paths.length - 1).waitFor()
  assert.equal(await panel.locator('.choice input:checked').count(), 0)
  assert.equal(await ledger.count(), 0)
  assert.equal(await by('job').count(), 0)
  assert.equal(await packPair.count(), 0)
  assert.equal(await panel.locator('.hash').count(), 0)
  await privacy()
  await select((f) => inputs.includes(f.path))
  await summary(3, 0)
  assert.equal(await text.inputValue(), '')
  await load(correct)
  await summary(3, 3)
  assert.equal(await packPair.count(), 0)
  await privacy()
  await page.reload({ waitUntil: 'domcontentloaded' })
  await choices.nth(paths.length - 1).waitFor()
  assert.equal(await panel.locator('.choice input:checked').count(), 0)
  assert.equal(await text.count(), 0)
  await privacy()

  step('open saved checksum link on the same tab, reveal only the basename, then hide it')
  const lookups = []
  page.on('request', (req) => {
    if (req.method() === 'GET' && req.url().startsWith(base + '/api/v1/files/')) lookups.push(req.url())
  })
  await page.goto(base + jobHref, { waitUntil: 'domcontentloaded' })
  const toggle = page.locator('#check-input-toggle')
  const name = page.locator('#check-input-name')
  await toggle.waitFor()
  const task = page.locator('.task-title[aria-current=true]')
  await task.waitFor()
  const short = '#' + firstJob.id.slice(0, 8)
  assert.equal(await task.locator('.short-id').innerText(), short)
  assert.equal(await page.locator('.detail .short-id').innerText(), short)
  assert.equal(page.url(), base + jobHref)
  assert.equal(await toggle.getAttribute('aria-expanded'), 'false')
  assert.equal(await name.count(), 0)
  assert(!sensitive(await page.locator('.split').innerText()))
  assert.equal(lookups.length, 0)
  await toggle.click()
  await name.waitFor()
  assert.equal(await name.innerText(), a.display_name)
  assert.equal(await toggle.getAttribute('aria-expanded'), 'true')
  assert(!sensitive((await page.locator('.split').innerText()).replace(a.display_name, '')))
  await toggle.click()
  await name.waitFor({ state: 'detached' })
  assert.deepEqual(lookups, [base + '/api/v1/files/' + a.id])
  assert.equal(await toggle.getAttribute('aria-expanded'), 'false')
  assert(!sensitive(await page.locator('.split').innerText()))
  assert.equal(posted.length, 4)
  assert.equal((await jobs()).total, 4)
  assert.deepEqual(paths.map(digest), original)
  await privacy()

  step('reopen verified mates and explicitly submit ZIP to the reviewed input folder')
  await page.goto(base + pairHref, { waitUntil: 'domcontentloaded' })
  await page.locator('[data-test=read-pair-prefilled]').waitFor()
  await page.locator('[data-test=pack-target][data-origin=first]').waitFor()
  assert(await page.locator('input[name=read-mode][value=reads_zip]').isChecked())
  assert.equal(await page.locator('#pack-name').getAttribute('placeholder'), outputName)
  assert.equal(await page.locator('#pack-name').inputValue(), '')
  assert.equal(await page.locator('#pack-dir').inputValue(), '')
  await paired()
  const start = page.locator('[data-test=pack-start]')
  assert(await start.isEnabled())
  confirmZip = true
  const [reply] = await Promise.all([
    page.waitForResponse((res) => res.url() === jobsURL && res.request().method() === 'POST'),
    start.click(),
  ])
  assert.equal(reply.status(), 200)
  assert.equal(posted.length, 5)
  const request = posted.at(-1)
  assert.equal(reply.request().postData(), JSON.stringify(request))
  assert.match(request.client_request_id, /^[a-z0-9-]{1,64}$/i)
  assert.equal(new Set(posted.map((p) => p.client_request_id)).size, 5)
  assert.deepEqual(request, {
    kind: 'reads_zip',
    file_id: r1.id,
    second_file_id: r2.id,
    reference_id: null,
    output_dir: pub,
    output_name: null,
    threads: null,
    client_request_id: request.client_request_id,
  })
  const created = await reply.json()
  await page.waitForURL(base + '/jobs?id=' + created.id)
  const zip = await completed(created.id)
  const listing = await jobs()
  assert.equal(listing.total, 5)
  assert.equal(zip.kind, 'reads_zip')
  assert.equal(zip.input_file_id, r1.id)
  assert.equal(zip.params.second_file_id, r2.id)
  const output = join(pub, outputName)
  const files = mates.map((f) => f.manifest)
  assert.equal(zip.result.paired, true)
  assert.equal(zip.result.reference, null)
  assert.deepEqual(zip.result.files, files)
  assert.equal(zip.result.sha256, digest(output))
  assert.equal(zip.result.bytes, statSync(output).size)
  privateWords.push(zip.result.sha256)
  for (const item of [created, zip, listing.items.find((job) => job.id === zip.id)]) {
    assert(item)
    assert.equal(item.output_path, null)
    assert(!item.params?.request?.output_dir && !item.params?.request?.output_name)
    const snapshot = JSON.stringify(item).toLowerCase()
    assert(!privateNames.some((word) => snapshot.includes(word.toLowerCase())))
    assert(!sensitive(JSON.stringify({ ...item, result: undefined })))
  }
  assert(!sensitive(JSON.stringify(await api('/jobs/' + zip.id + '/events'))))
  const result = page.locator('#read-pack-result')
  await result.waitFor()
  assert(!sensitive(await result.innerText()))

  step('read both stored FASTQ members and their manifest without extraction')
  const entries = zipEntries(output, mates.length)
  assert.deepEqual(JSON.parse(entries.get('manifest.json').data.toString('utf8')), {
    schema: 1,
    layout: 'paired',
    files,
    reference: null,
  })
  for (const mate of mates) {
    const entry = entries.get(mate.manifest.entry)
    assert(entry)
    assert.equal(entry.method, 0)
    assert.deepEqual(entry.data, readFileSync(mate.path))
  }
  assert.equal(posted.length, 5)
  assert.deepEqual(paths.map(digest), original)
  await privacy()

  step('open the saved pair with a live event stream, without submitting another ZIP')
  await Promise.all([
    page.waitForResponse((r) => r.url() === base + '/api/v1/events' && r.status() === 200),
    page.goto(base + pairHref, { waitUntil: 'domcontentloaded' }),
  ])
  await page.locator('[data-test=read-pair-prefilled]').waitFor()
  await page.locator('[data-test=pack-target][data-origin=first]').waitFor()
  await paired(5)
  assert(await start.isEnabled())

  // Only the registration of the synthetic R2 in this disposable service is removed.
  // Wait for a real browser recheck, independently of the API client doing the removal.
  const missing = () =>
    page.waitForResponse(
      (res) =>
        res.url() === base + '/api/v1/files/' + r2.id &&
        res.request().method() === 'GET' &&
        res.status() === 404,
    )
  const rejected = async () => {
    const warning = page.locator('[data-test=read-pair-rejected]')
    await warning.waitFor()
    assert(!sensitive(await warning.innerText()))
    assert.equal(await page.locator('[data-test=read-pair-prefilled]').count(), 0)
    assert.equal(await page.locator('input[name=read-layout]:checked').count(), 0)
    const first = page.locator('[data-test=read-first]')
    const second = page.locator('[data-test=read-second]')
    // The first select must have finished refreshing, not just be temporarily empty.
    await first.locator('option[value="' + r2.id + '"]').waitFor({ state: 'detached' })
    await first.locator('option[value="' + r1.id + '"]').waitFor({ state: 'attached' })
    assert.equal(await first.inputValue(), '')
    assert.equal(await second.count(), 0)
    assert(await start.isDisabled())
    await page.locator('input[name=read-layout][value=paired]').check()
    assert.equal(await first.inputValue(), '')
    assert.equal(await second.inputValue(), '')
    assert.equal(await second.locator('option[value="' + r2.id + '"]').count(), 0)
    assert(await start.isDisabled())
    assert.equal(page.url(), base + pairHref)
    assert.equal(posted.length, 5)
    assert.equal((await jobs()).total, 5)
    assert.deepEqual(paths.map(digest), original)
    assert.equal(digest(output), zip.result.sha256)
    await privacy()
  }
  step('registration event invalidates both ends on the open page')
  assert(pub === join(root, 'public') && r2.path === join(pub, 'Demo-R2.fq.gz'))
  assert.match(r2.id, /^[a-zA-Z0-9_-]+$/)
  const [, removed] = await Promise.all([
    missing(),
    api('/files/' + r2.id + '/registration', undefined, 'DELETE'),
  ])
  assert.equal(removed.ok, true)
  await rejected()
  step('reopening the saved link cannot reuse the removed end or fall back to a single read')
  await Promise.all([missing(), page.goto(base + pairHref, { waitUntil: 'domcontentloaded' })])
  await rejected()
  assert.equal(reports, 2)
  console.log(
    'PASS delivery manifest: ' +
      language +
      ' ' +
      width +
      'px, issue lookup / stop / mismatch / correction / retry / file focus / filtered preview / full HTML / pair / task / ZIP / stale link',
  )
}

await run(
  'delivery-manifest',
  async () => {
    await scenario(workspace(), 'en', 1280)
    await scenario(await freshWorkspace(), 'zh-CN', 320)
  },
  () => stage,
)
