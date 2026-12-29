// SPDX-License-Identifier: AGPL-3.0-only
// The QA account, synthetic files, jobs and browser profile live only for this run.
import assert from 'node:assert/strict'
import { mkdirSync, utimesSync, writeFileSync } from 'node:fs'
import { basename, join, resolve } from 'node:path'
import { fixtures } from './read-fixtures.mjs'
import { capture } from './archive-checks.mjs'
import { connect, digest, freshWorkspace, run, workspace } from './local-session.mjs'

let stage = 'environment'
const step = (name) => (stage = name)
const shots = process.env.GD_QA_SHOTS ? resolve(process.env.GD_QA_SHOTS) : null

async function seed({ pub }, { api, completed }) {
  step('register a 51-file library in a new workspace')
  const paths = []
  const records = []
  const fastq = (length, base) => '@synthetic\n' + base.repeat(length) + '\n+\n' + 'I'.repeat(length) + '\n'
  const input = (dir, name, length, base = 'A') => {
    const parent = join(pub, dir)
    mkdirSync(parent, { recursive: true })
    const file = join(parent, name + '.fastq')
    writeFileSync(file, fastq(length, base), { flag: 'wx' })
    paths.push(file)
    return file
  }
  const a = input('Batch-A', 'Demo', 40)
  // Whole-second mtime is reproducible on both NTFS and Linux. Only the
  // synthetic first file will be temporarily replaced in the conflict test.
  const replaceA = (base) => {
    writeFileSync(a, fastq(40, base))
    utimesSync(a, 1700000000, 1700000000)
  }
  replaceA('A')
  const b = input('Backup', 'Demo-copy', 40)
  const c = input('Batch-C', 'Demo', 40, 'C')
  const d = input('Batch-D', 'Demo', 40, 'G')
  const e = input('Batch-E', 'Changed', 41)
  for (let n = 1; n <= 45; n++) input('Other', 'Filler-' + n, 50 + n)
  const last = input('Other', 'Z-Paging', 98)
  assert.equal(digest(a), digest(b))
  assert.notEqual(digest(a), digest(c))
  assert.notEqual(digest(c), digest(d))
  const hashes = paths.map(digest)
  const { registered, errors } = await api('/files/register', { paths })
  assert.equal(errors.length, 0)
  assert.equal(registered.length, 51)
  // Mutate only this fixture to model a replacement after registration.
  writeFileSync(e, '@synthetic\nTGCA\n+\nIIII\n')
  hashes[paths.indexOf(e)] = digest(e)
  const record = (path) => registered[paths.indexOf(path)]
  const check = async (path) => {
    const job = await api('/jobs', {
      kind: 'sha256',
      file_id: record(path).id,
      client_request_id: 'library-qa-' + records.length,
    })
    await completed(job.id)
    records.push(job.id)
    return job.id
  }
  step('compute real checksums and displace older history with a namesake')
  const history = []
  for (let n = 0; n < 7; n++) history.push(await check(a))
  await check(b)
  for (let n = 0; n < 21; n++) await check(c)
  const jobs = await api('/jobs?group=all&page_size=20')
  assert.equal(jobs.total, 29)
  assert(jobs.items.every((j) => !history.includes(j.id)))
  const entries = (await api('/files?page_size=100')).items
  for (const p of [a, b, c, d, e]) {
    const f = entries.find((f) => f.id === record(p).id)
    assert.equal(f.exists, p !== e)
    assert.equal(f.sha256, [a, b, c].includes(p) ? digest(p) : null)
  }
  return {
    files: [a, b, c, d, e, last].map(record),
    history,
    hashes,
    replaceA,
    async untouched(extra = 0) {
      step('original bytes and task count')
      assert.deepEqual(paths.map(digest), hashes)
      assert.equal((await api('/jobs?group=all&page_size=1')).total, records.length + extra)
    },
  }
}

async function review(language, width) {
  const session = language === 'en' ? workspace() : await freshWorkspace()
  const theme = language === 'en' ? 'dark' : 'light'
  const { base, api, ctx, externalRequests, completed } = await connect(session, {}, step, language)
  await api('/settings/general', { language, theme }, 'PUT')
  const { files, hashes, history, replaceA, untouched } = await seed(session, { api, completed })
  const [a, b, c, d, changed, last] = files
  const page = await ctx.newPage()
  page.setDefaultTimeout(12000)
  const get = (name) => page.locator('[data-test=' + name + ']')
  const check = (s) => step(language + ' ' + s)
  const size = (w) => page.setViewportSize({ width: w, height: 850 })
  const rows = get('file-list-row')
  const row = (f) => rows.filter({ hasText: f.path_redacted })
  const pick = (f) => row(f).locator('[data-test=compare-pick]')
  const search = page.locator('.toolbar input[type=search]')
  const focus = (el) => el.and(page.locator(':focus')).waitFor()
  const checkUrl = base + '/api/v1/library/check'
  let scans = 0
  let histories = 0
  let failures = 0
  const leaked = (value) =>
    [basename(session.root), ...hashes].some((v) => value.includes(v)) ||
    /[a-f0-9]{64}|\b[a-z]:[\\/]|\\\\|\/(?:tmp|home|users|var)\//i.test(value)
  ctx.on('weberror', () => failures++)
  ctx.on('request', (req) => {
    const url = decodeURIComponent(req.url())
    if (leaked(url) || /\.fastq|Batch-[ACDE]|Demo-copy/i.test(url)) failures++
    if (url === checkUrl) {
      scans++
      if (req.method() !== 'POST' || ![null, '{}'].includes(req.postData())) failures++
    }
    if (/\/files\/[^/]+\/jobs\?/.test(url)) histories++
  })
  const ensureLocal = async () => {
    const stores = await page.evaluate(() => JSON.stringify([localStorage, sessionStorage]))
    assert(!leaked(stores))
    assert(!files.some((f) => stores.includes(f.id) || stores.includes(f.display_name)))
  }
  const layout = async (panel, label) => {
    for (const w of [320, 375, 600, 768, 1280]) {
      check(label + ' width ' + w)
      await size(w)
      await panel.evaluate(() => new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(() => done()))))
      assert(await panel.evaluate((node) =>
        document.documentElement.scrollWidth <= innerWidth + 1 &&
        node.scrollWidth <= node.clientWidth + 1 &&
        [...node.querySelectorAll('button')].every((b) => b.scrollWidth <= b.clientWidth + 1),
      ))
      const text = await panel.innerText()
      assert(!leaked(text))
      if (shots && w === width) {
        mkdirSync(shots, { recursive: true })
        // Fit the entire scrollable drawer in the frame. Never capture any
        // surrounding workspace, navigation bar, monitor or hidden file path.
        await page.setViewportSize({ width: w, height: 1500 })
        const frame = label === 'history' ? page.locator('.drawer') :
          label === 'care' ? page.locator('.inventory') : panel
        assert(!leaked(await frame.innerText()))
        assert(await frame.evaluate((node) => node.scrollHeight <= node.clientHeight + 1))
        await page.mouse.move(0, 0)
        const path = join(shots, 'library-' + label + '-' + language + '-' + w + '-' + theme + '.png')
        writeFileSync(path, await capture(frame), { flag: 'wx' })
      }
    }
    await size(width)
  }
  const drawer = async (file, from) => {
    check('inspect and return focus')
    await from.press('Enter')
    await focus(page.locator('.drawer .dh'))
    assert.equal(await page.locator('.drawer .fname').innerText(), file.display_name)
    assert(await page.locator('.drawer .dh').evaluate((node) => {
      const box = node.getBoundingClientRect()
      return box.bottom > 0 && box.top < innerHeight
    }))
    if (file.id === changed.id) {
      assert.equal(await page.locator('.drawer .pad button.primary:enabled').count(), 0)
      await page.locator('.drawer .tabs button').nth(3).press('Enter')
      assert(await get('file-drawer-sha').isDisabled())
    }
    await get('file-drawer-close').press('Enter')
    await focus(from)
  }
  check('open a 51-record library and sort by name')
  await size(width)
  await page.goto(base + '/files', { waitUntil: 'domcontentloaded' })
  await rows.nth(49).waitFor()
  assert.equal(await page.locator('html').getAttribute('data-theme'), theme)
  assert.equal(await page.locator('html').getAttribute('lang'), language)
  const sorted = page.waitForResponse((resp) =>
    resp.url() === base + '/api/v1/files/search' && resp.request().postDataJSON().sort === 'name')
  await page.locator('.toolbar select').last().selectOption('name')
  assert.equal((await sorted).status(), 200)
  await rows.first().filter({ hasText: changed.display_name }).waitFor()
  assert(!/^(File missing|文件丢失|文件不存在|文件缺失)$/.test((await row(changed).locator('.err').innerText()).trim()))
  await drawer(a, row(a))
  assert.equal(histories, 0)
  assert.equal(scans, 0)
  console.log('PASS ' + language + ' keyboard drawer and changed registration, no automatic history or library scan')

  check('cancel in-flight metadata request')
  const held = Promise.withResolvers()
  const requested = page.waitForRequest(checkUrl)
  await page.route(checkUrl, async (route) => {
    await held.promise
    await route.abort().catch(() => {})
  }, { times: 1 })
  const results = get('library-results')
  const entries = get('library-entry')
  try {
    await get('library-start').press('Enter')
    await requested
    await get('library-cancel').press('Enter')
    await get('library-cancel').waitFor({ state: 'hidden' })
    assert(!(await results.isVisible()))
    assert.equal(scans, 1)
  } finally {
    held.resolve()
  }
  check('read-only library snapshot without paths or digests')
  const answer = page.waitForResponse(checkUrl)
  await get('library-start').press('Enter')
  const response = await answer
  assert.equal(response.status(), 200)
  const snapshot = await response.text()
  assert(!leaked(snapshot))
  assert(!/"(?:path|canonical_path|path_redacted|header|stats_json|sha256)"\s*:/i.test(snapshot))
  const { items } = JSON.parse(snapshot)
  assert.equal(items.length, 51)
  const idsInGroup = (field) => items.filter((f) => f[field] !== null).map((f) => f.id).sort()
  assert.deepEqual(idsInGroup('same_group'), [a.id, b.id].sort())
  assert.deepEqual(idsInGroup('size_group'), [a.id, b.id, c.id, d.id].sort())
  assert.equal(items.find((f) => f.id === changed.id).access, 'changed')
  assert.equal(items.filter((f) => f.has_digest).length, 3)
  await results.waitFor()
  const filter = async (kind, count) => {
    check('filter ' + kind)
    const btn = get('library-filter-' + kind)
    await btn.press('Enter')
    assert.equal(await entries.count(), count)
  }
  assert.equal(await get('library-filter-unavailable').getAttribute('aria-pressed'), 'true')
  await filter('all', 8)
  const next = results.locator('.pagination button').last()
  const seen = []
  for (let n = 1; n <= 7; n++) {
    check('library page ' + n)
    seen.push(...await entries.locator('bdi').allInnerTexts())
    if (n === 7) assert(await next.isDisabled())
    else await next.press('Enter')
  }
  assert.deepEqual(seen.sort(), items.map((f) => f.name).sort())
  await filter('unhashed', 8)
  await filter('warning', 0)
  await filter('possible', 4)
  await filter('unavailable', 1)
  assert((await entries.innerText()).includes(changed.display_name))
  assert.equal(await entries.locator('[data-test=library-pick]:enabled').count(), 0)
  await drawer(changed, entries.locator('[data-test=library-inspect]'))
  await filter('same', 2)
  assert.deepEqual((await entries.allInnerTexts()).map((text) => text.includes(b.display_name)).sort(), [false, true])
  await layout(results, 'care')
  await ensureLocal()
  assert.equal(scans, 2)
  const compare = get('file-compare')
  const open = async (state) => {
    check('file comparison ' + state)
    await get('compare-open').press('Enter')
    await page.locator('[data-test=compare-outcome][data-status=' + state + ']').waitFor()
    assert(!(await page.locator('.drawer').isVisible()))
    assert(!leaked(await compare.innerText()))
  }
  const reset = async () => {
    await get('compare-close').press('Enter')
    await compare.waitFor({ state: 'hidden' })
    await get('compare-clear').press('Enter')
  }
  check('choose matching records from scan results')
  for (const i of [0, 1]) {
    const button = entries.nth(i).locator('[data-test=library-pick]')
    await button.press('Enter')
    assert.equal(await button.getAttribute('aria-pressed'), 'true')
  }
  assert(await pick(c).isDisabled())
  await open('match')
  await layout(compare, 'match')
  await get('compare-differences').press('Enter')
  assert.equal(await get('compare-differences').getAttribute('aria-pressed'), 'true')
  assert(!(await get('compare-row-size').isVisible()))
  const reloaded = [a, b].map((f) => page.waitForResponse(base + '/api/v1/files/' + f.id))
  await get('compare-refresh').press('Enter')
  assert((await Promise.all(reloaded)).every((r) => r.status() === 200))
  await page.locator('[data-test=compare-outcome][data-status=match]').waitFor()
  await reset()
  assert.equal(scans, 2)
  console.log('PASS ' + language + ' cancel, metadata-only results, 4 same-size candidates, 2 recorded matches, 1 unavailable')

  check('remove only the last registration and invalidate the scan')
  await page.locator('.layout .pager button').last().press('Enter')
  await row(last).press('Enter')
  await focus(page.locator('.drawer .dh'))
  await page.locator('.drawer .pad .danger').click()
  await page.locator('dialog .danger').click()
  await get('library-stale').waitFor()
  await rows.nth(49).waitFor()
  await focus(search)
  assert.equal(await row(last).count(), 0)
  assert.equal(await page.locator('.layout .empty').isVisible(), false)
  assert.equal((await api('/files?page_size=1')).total, 50)
  assert.equal(scans, 2)
  const repeated = page.waitForResponse(checkUrl)
  await get('library-recheck').press('Enter')
  const review = await (await repeated).json()
  assert.equal(review.items.length, 50)
  assert(!review.items.some((f) => f.id === last.id))
  await get('library-stale').waitFor({ state: 'hidden' })
  await results.waitFor()
  assert.equal(scans, 3)
  await get('library-close').press('Enter')
  await results.waitFor({ state: 'hidden' })
  console.log('PASS ' + language + ' last-page correction, stale scan and manual recheck')

  check('preserve one pick through a private search')
  await pick(a).press('Enter')
  assert.equal(await pick(a).getAttribute('aria-pressed'), 'true')
  await search.fill(b.display_name)
  await row(b).waitFor()
  assert.equal(await rows.count(), 1)
  await pick(b).press('Enter')
  await open('match')
  await drawer(b, get('compare-inspect-b'))
  await ensureLocal()
  await reset()
  await search.fill('')
  await rows.nth(49).waitFor()
  for (const [second, state] of [[c, 'different'], [d, 'unknown']]) {
    check('pick different files with identical names')
    await pick(a).press('Enter')
    await pick(second).press('Enter')
    await open(state)
    assert.equal(await get('compare-row-size').getAttribute('data-comparison'), 'same')
    assert.equal(await get('compare-row-digest').getAttribute('data-comparison'), state)
    await reset()
  }
  assert.equal(histories, 0)
  assert.equal(scans, 3)
  console.log('PASS ' + language + ' cross-search selection, namesakes, different and missing checksums')

  check('file-specific task history outside the first jobs page')
  await row(a).press('Enter')
  await focus(page.locator('.drawer .dh'))
  await get('file-history-tab').press('Enter')
  const links = get('file-history-job')
  await links.nth(5).waitFor()
  const ids = () => links.evaluateAll((nodes) => nodes.map((a) => new URL(a.href).searchParams.get('id')))
  assert.deepEqual(await ids(), history.slice(1).reverse())
  await layout(get('file-history'), 'history')
  const previous = await ids()
  await get('file-history-next').press('Enter')
  await links.nth(5).waitFor({ state: 'hidden' })
  await links.first().waitFor()
  assert.deepEqual(await ids(), [history[0]])
  await get('file-history-prev').press('Enter')
  await links.nth(5).waitFor()
  assert.deepEqual(await ids(), previous)
  await get('file-history-next').press('Enter')
  await links.nth(5).waitFor({ state: 'hidden' })
  await links.first().press('Enter')
  await page.locator('.detail .check-result').waitFor()
  assert.equal(new URL(page.url()).searchParams.get('id'), history[0])
  assert.equal(await page.locator('.detail .short-id').innerText(), '#' + history[0].slice(0, 8))
  assert(!leaked(await page.locator('.detail').innerText()))
  check('a stale deep link cannot keep the previous file details')
  await page.goto(base + '/files?open=' + d.id, { waitUntil: 'domcontentloaded' })
  await page.locator('.drawer .fname').waitFor()
  await get('file-history-tab').press('Enter')
  await get('file-history-empty').waitFor()
  const other = await ctx.newPage()
  other.setDefaultTimeout(12000)
  await other.setViewportSize({ width, height: 850 })
  await other.goto(base + '/files', { waitUntil: 'domcontentloaded' })
  for (const file of [a, d]) {
    await other.locator('[data-test=file-list-row]').filter({ hasText: file.path_redacted })
      .locator('[data-test=compare-pick]').press('Enter')
  }
  await other.locator('[data-test=compare-open]').press('Enter')
  await other.locator('[data-test=compare-outcome][data-status=unknown]').waitFor()
  await api('/files/' + d.id + '/registration', undefined, 'DELETE')
  await other.locator('[data-test=compare-outcome][data-status=error]').waitFor()
  assert.equal(await other.locator('[data-test=compare-row-size]').count(), 0)
  await other.close()
  const failed = get('file-drawer-error')
  await failed.waitFor()
  assert.equal(await page.locator('.drawer .fname, .drawer .pad .danger').count(), 0)
  assert.equal(await get('file-history').count(), 0)
  await get('file-drawer-close').press('Enter')
  await failed.waitFor({ state: 'hidden' })
  await page.goto(base + '/files?open=' + d.id, { waitUntil: 'domcontentloaded' })
  await failed.waitFor()
  const retry = page.waitForResponse(base + '/api/v1/files/' + d.id)
  await get('file-drawer-retry').press('Enter')
  assert.equal((await retry).status(), 404)
  await failed.waitFor()
  await get('file-drawer-close').press('Enter')
  await page.locator('.drawer').waitFor({ state: 'hidden' })
  assert.equal((await api('/files?page_size=1')).total, 49)
  console.log('PASS ' + language + ' removed registration cleared from an open drawer and from an expired link')
  assert.equal(scans, 3)
  assert(histories >= 5)
  await ensureLocal()
  assert.equal(failures, 0)
  assert.equal(externalRequests(), 0)
  await untouched()
  console.log('PASS ' + language + ' exact primary file history, older task link, no extra jobs or changed originals')

  check('explicit recheck never starts from a preview or dismissal')
  await get('library-start').press('Enter')
  await results.waitFor()
  await filter('same', 2)
  for (const i of [0, 1]) await entries.nth(i).locator('[data-test=library-pick]').press('Enter')
  await open('match')
  const sent = []
  page.on('request', (r) => {
    if (r.method() === 'POST' && r.url() === base + '/api/v1/jobs') sent.push(r.postDataJSON())
  })
  const preview = get('compare-plan')
  await get('compare-rehash').press('Enter')
  await preview.waitFor()
  assert(!leaked(await preview.innerText()))
  await get('compare-dismiss').press('Enter')
  await preview.waitFor({ state: 'hidden' })
  assert.equal(sent.length, 0)
  await untouched()
  check('two sequential checksum jobs after explicit consent')
  await get('compare-rehash').press('Enter')
  await get('compare-confirm').press('Enter')
  await page.locator('[data-test=compare-check-state][data-state=match]').waitFor({ timeout: 30000 })
  await get('library-stale').waitFor()
  assert.equal(scans, 4)
  assert.equal(sent.length, 2)
  assert.deepEqual(sent.map((j) => j.file_id).sort(), [a.id, b.id].sort())
  assert(sent.every((j) => j.kind === 'sha256' && !leaked(JSON.stringify(j))))
  const jobs = await api('/jobs?group=all&page_size=2')
  assert.equal(jobs.total, 31)
  assert(jobs.items.every((j) => j.state === 'completed' && j.kind === 'sha256'))
  assert.deepEqual(jobs.items.map((j) => j.input_file_id).sort(), [a.id, b.id].sort())
  const [second, first] = jobs.items
  assert(Date.parse(first.finished_at) <= Date.parse(second.created_at))
  assert(!leaked(await compare.innerText()))
  await untouched(2)
  await ensureLocal()
  assert.equal(failures, 0)
  assert.equal(externalRequests(), 0)
  console.log('PASS ' + language + ' dismissal starts no jobs, confirmation starts two real sequential checksum jobs')


  if (language === 'zh-CN') {
    check('stop after one accepted job')
    const acknowledged = Promise.withResolvers()
    const release = Promise.withResolvers()
    await page.route(base + '/api/v1/jobs', async (route) => {
      try {
        assert.equal(route.request().method(), 'POST')
        const response = await route.fetch({ maxRedirects: 0, timeout: 10000 })
        assert.equal(response.status(), 200)
        acknowledged.resolve()
        await release.promise
        await route.fulfill({ response })
      } catch (e) {
        acknowledged.reject(e)
        await route.abort().catch(() => {})
      }
    }, { times: 1 })
    await get('compare-rehash').press('Enter')
    const request = page.waitForRequest(base + '/api/v1/jobs')
    try {
      await get('compare-confirm').press('Enter')
      await Promise.all([request, acknowledged.promise])
      await get('compare-stop').press('Enter')
    } finally {
      release.resolve()
    }
    await page.locator('[data-test=compare-check-state][data-state=stopped]').waitFor()
    assert.equal(sent.length, 3)
    assert.equal(sent[2].file_id, sent[0].file_id)
    const [job] = (await api('/jobs?group=all&page_size=1')).items
    assert.equal(job.input_file_id, sent[0].file_id)
    assert.equal(job.state, 'completed')
    await untouched(3)
    assert.equal(externalRequests(), 0)
    assert.equal(failures, 0)
    console.log('PASS stop lets the in-flight job finish without submitting a second file')
    return
  }
  check('same size and mtime, but changed bytes cannot pass a recheck')
  await reset()
  await get('library-recheck').press('Enter')
  await results.waitFor()
  await pick(a).press('Enter')
  await pick(b).press('Enter')
  await open('match')
  replaceA('T')
  await get('compare-rehash').press('Enter')
  await get('compare-confirm').press('Enter')
  await page.locator('[data-test=compare-check-state][data-state=conflict]').waitFor({ timeout: 30000 })
  assert.equal(sent.length, 3)
  assert.equal(sent[2].file_id, a.id)
  const { items: [failure] } = await api('/jobs?group=all&page_size=1')
  assert.equal(failure.error_code, 'CONFLICT')
  assert.equal(failure.input_file_id, a.id)
  await get('library-stale').waitFor()
  await get('compare-close').press('Enter')
  await open('disputed')
  assert.equal(await get('compare-row-digest').getAttribute('data-comparison'), 'unknown')
  await get('library-recheck').press('Enter')
  await results.waitFor()
  await filter('same', 0)
  await filter('warning', 1)
  await get('compare-inspect-a').press('Enter')
  await get('file-drawer-conflict').waitFor()
  await page.locator('.drawer .tabs button').nth(3).press('Enter')
  await get('file-drawer-old-digest').waitFor()
  assert(!leaked(await page.locator('.drawer').innerText()))
  check('restore the synthetic original and explicitly verify it')
  replaceA('A')
  assert.equal((await api('/files/' + a.id)).checksum_conflict, true)
  const submitted = page.waitForResponse((r) => r.request().method() === 'POST' && r.url() === base + '/api/v1/jobs')
  await get('file-drawer-sha').press('Enter')
  await completed((await (await submitted).json()).id)
  await get('file-drawer-conflict').waitFor({ state: 'hidden' })
  await page.locator('[data-test=compare-outcome][data-status=match]').waitFor()
  assert.equal((await api('/files/' + a.id)).checksum_conflict, false)
  assert.equal(sent.length, 4)
  assert.equal(sent[3].file_id, a.id)
  assert.equal(failures, 0)
  assert.equal(externalRequests(), 0)
  await untouched(4)
  console.log('PASS conflict halts before B, masks the old digest until the original is restored and verified')}

// Exercise both ends of real jobs. A ZIP uses two inputs, while a SAM
// conversion also creates a new registration with its own history.
async function provenance() {
  const session = await freshWorkspace()
  const { pub } = session
  const { base, ctx, api, completed, externalRequests } = await connect(session, {}, step)
  const { groups } = fixtures(pub)
  const [r1, r2] = groups.find((g) => g.paired).inputs
  const sam = join(pub, 'Synthetic.sam')
  const data = [
    '@HD\tVN:1.6\tSO:coordinate',
    '@SQ\tSN:syn1\tLN:120',
    'synthetic\t0\tsyn1\t1\t20\t4M\t*\t0\t0\tAAAA\tIIII',
    '',
  ]
  writeFileSync(sam, data.join('\n'), { flag: 'wx' })
  const paths = [r1.path, r2.path, sam]
  const before = paths.map(digest)
  step('register synthetic input files')
  const { registered: [a, b, c], errors } = await api('/files/register', { paths })
  assert.equal(errors.length, 0)
  async function create(body) {
    const job = await api('/jobs', { ...body, output_dir: pub })
    return completed(job.id)
  }
  step('pair two ZIP inputs and convert SAM to a registered BAM')
  const zip = await create({ kind: 'reads_zip', file_id: a.id, second_file_id: b.id, output_name: 'Sample.zip' })
  assert.equal(zip.result.paired, true)
  const bam = await create({ kind: 'sam_to_bam', file_id: c.id, output_name: 'FromSam.bam' })
  const { file } = await api('/files/' + bam.result.output_file_id)
  assert.equal(file.format, 'bam')
  const page = await ctx.newPage()
  page.setDefaultTimeout(12000)
  const get = (key) => page.locator('[data-test=file-history-' + key + ']')
  for (const [record, task, role] of [[a, zip, 'input'], [b, zip, 'second'], [c, bam, 'input'], [file, bam, 'output']]) {
    step('real ' + task.kind + ' job as ' + role)
    await page.goto(base + '/files?open=' + record.id, { waitUntil: 'domcontentloaded' })
    await page.locator('.drawer .fname').waitFor()
    await get('tab').press('Enter')
    const link = get('job')
    await link.waitFor()
    assert.equal(await link.getAttribute('data-role'), role)
    assert.equal(new URL(await link.getAttribute('href'), base).searchParams.get('id'), task.id)
    const output = role === 'output'
    await get(output ? 'input' : 'output').press('Enter')
    await get('empty').waitFor()
    await get(output ? 'output' : 'input').press('Enter')
    await link.waitFor()
    assert.equal(await link.getAttribute('data-role'), role)
  }
  assert.deepEqual(paths.map(digest), before)
  assert.equal((await api('/jobs?group=all&page_size=1')).total, 2)
  assert.equal(externalRequests(), 0)
  console.log('PASS paired ZIP and SAM to BAM history, including second input and registered output')
}

await run('library-care', async () => {
  await review('en', 320)
  await review('zh-CN', 1280)
  await provenance()
}, () => stage)
