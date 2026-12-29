// SPDX-License-Identifier: AGPL-3.0-only
// Node 22+. Only the first successful POST's browser response is dropped.
// All requests, including lookup, use the disposable loopback server.
import assert from 'node:assert/strict'
import { mkdirSync, readFileSync, readdirSync, statSync, writeFileSync } from 'node:fs'
import { basename, dirname, join, resolve } from 'node:path'
import { capture } from './archive-checks.mjs'
import { connect, digest, run, workspace } from './local-session.mjs'
import { fixtures } from './read-fixtures.mjs'
import { zipEntries } from './zip-entries.mjs'

let stage = 'environment'
const step = (label) => {
  stage = label
}
function sameFile(actual, expected) {
  const a = statSync(actual, { bigint: true })
  const b = statSync(expected, { bigint: true })
  assert.equal(a.dev, b.dev)
  assert.equal(a.ino, b.ino)
}
function verifyArchive(group, job) {
  const files = group.inputs.map((f) => f.manifest)
  const reference = group.ref.summary
  const entries = zipEntries(group.output, files.length)
  const manifest = JSON.parse(entries.get('manifest.json').data.toString('utf8'))
  assert.deepEqual(manifest, { schema: 1, layout: group.paired ? 'paired' : 'single', files, reference })
  for (const input of group.inputs) {
    const entry = entries.get(input.manifest.entry)
    assert.equal(entry.method, group.paired ? 0 : 8)
    assert.deepEqual(entry.data, readFileSync(input.path))
  }
  assert.equal(job.result.sha256, digest(group.output))
  assert.equal(job.result.bytes, statSync(group.output).size)
  assert.equal(
    job.result.input_bytes,
    files.reduce((sum, f) => sum + f.bytes, 0),
  )
  assert.deepEqual(job.result.files, files)
  assert.deepEqual(job.result.reference, reference)
  assert.equal(job.result.paired, group.paired)
}

async function main() {
  const session = workspace()
  const { pub, root } = session
  const shots = process.env.GD_QA_SHOTS ? resolve(process.env.GD_QA_SHOTS) : null
  if (shots) mkdirSync(shots, { recursive: true })
  step('synthetic ZIP inputs')
  const {
    refs,
    groups: [single, pair],
  } = fixtures(pub)
  const thirdPath = join(pub, 'Demo-Second.fastq')
  const raw = single.inputs[0]
  writeFileSync(thirdPath, readFileSync(raw.path, 'utf8').replace('@demo-read', '@demo-extra'), {
    flag: 'wx',
  })
  const third = {
    path: thirdPath,
    manifest: { ...raw.manifest, sha256: digest(thirdPath), bytes: statSync(thirdPath).size },
  }
  const alternate = join(pub, 'extra-output')
  mkdirSync(alternate)
  const groups = [
    { ...pair, output: join(pub, 'Demo-R1.reads.zip') },
    { ...single, output: join(pub, 'Demo-Archive.zip') },
    { paired: false, ref: single.ref, inputs: [third], output: join(alternate, 'Demo-Archive.zip') },
  ]
  const inputs = groups.flatMap((g) => g.inputs)
  const sources = [...refs, ...inputs].map((item) => item.path)
  const originals = sources.map(digest)
  const privateNames = [
    basename(root),
    basename(alternate),
    ...sources.map((path) => basename(path)),
    ...groups.map((g) => basename(g.output)),
  ]
  const hidden = (value) =>
    !privateNames.some((n) => JSON.stringify(value).toLowerCase().includes(n.toLowerCase()))
  const { ctx, base, api, completed, externalRequests } = await connect(session, {}, step, 'zh-CN')
  const listing = () => api('/jobs?group=archive&page=1&page_size=20')
  step('import local reference snapshots')
  for (const ref of refs) {
    const imported = await api('/references/import', { path: ref.path })
    await completed(imported.job.id)
    ref.id = imported.reference.id
    const contigs = await api('/references/' + ref.id + '/contigs')
    assert.equal(contigs.length, 1)
    assert.equal(contigs[0].md5, ref.m5)
  }
  assert.notEqual(refs[0].id, refs[1].id)
  assert.notEqual(refs[0].summary.sha256, refs[1].summary.sha256)
  const page = await ctx.newPage()
  page.setDefaultTimeout(15000)
  const get = (selector) => page.locator(selector)
  const planner = get('#read-batch')
  const rows = planner.locator('[data-test=batch-row]')
  const first = get('[data-test=read-first]')
  const second = get('[data-test=read-second]')
  const reference = get('[data-test=pack-reference]')
  const add = get('#batch-add')
  const submit = get('#batch-submit')
  const confirm = get('#batch-confirm')
  const jobs = base + '/api/v1/jobs'
  const space = base + '/api/v1/archive/space'
  const report = get('#archive-space-result')
  const checkSpace = get('#archive-space-check')
  const probes = []
  const sent = []
  const lookups = []
  const responses = []
  let errors = 0
  page.on('pageerror', () => errors++)
  page.on('download', () => errors++)
  page.on('request', (r) => {
    if (!hidden(decodeURI(r.url())) || r.url().endsWith('/archive-path')) errors++
    if (r.url() === space) probes.push(r)
    if (r.method() !== 'POST') return
    if (r.url() === jobs) sent.push(r.postDataJSON())
    if (r.url() === jobs + '/lookup') lookups.push(r.postDataJSON())
  })
  page.on('response', (r) => {
    if (r.url() === jobs && r.request().method() === 'POST') responses.push(r)
  })
  const waitPost = (url) => page.waitForResponse((r) => r.url() === url && r.request().method() === 'POST')
  const state = () => rows.evaluateAll((nodes) => nodes.map((n) => n.dataset.state))
  step('open multi-group ZIP planner')
  await page.goto(base + '/convert?kind=reads_pack', { waitUntil: 'domcontentloaded' })
  await get('.packing').waitFor()
  assert(await get('[value=reads_zip]').isChecked())
  await get('#batch-mode').check()
  await planner.waitFor()
  step('one real NAS picker registration with no auto-pairing')
  await get('[data-test=import-reads]').click()
  const dialog = get('dialog[open]')
  const roots = dialog.locator('.entry')
  await roots.first().waitFor()
  const index = await roots.evaluateAll(
    (nodes, folder) =>
      nodes.findIndex(
        (n) => n.querySelector('bdi.identity')?.textContent?.toLowerCase() === folder.toLowerCase(),
      ),
    pub,
  )
  assert(index >= 0)
  await roots.nth(index).click()
  // Pick out of order. Registration order must never determine a pair.
  for (const item of [...inputs].reverse()) {
    await dialog.getByText(basename(item.path), { exact: true }).click()
  }
  const [registration] = await Promise.all([
    waitPost(base + '/api/v1/files/register'),
    dialog.locator('.mf .primary').click(),
  ])
  assert.equal(registration.status(), 200)
  const { registered, errors: failed } = await registration.json()
  assert.equal(failed.length, 0)
  assert.equal(registered.length, inputs.length)
  for (const input of inputs) {
    const record = registered.find((item) => item.display_name === basename(input.path))
    sameFile(record.path, input.path)
    input.id = record.id
    await first.locator('option[value="' + input.id + '"]').waitFor({ state: 'attached' })
  }
  assert.equal(new Set(inputs.map((item) => item.id)).size, inputs.length)
  assert.equal(await first.inputValue(), '')
  assert.equal(await rows.count(), 0)
  assert.equal(sent.length, 0)
  console.log('PASS one local multi-selection registered four files without pairing or submitting')

  const disabledOption = (select, id) =>
    select.locator('option[value="' + id + '"]').evaluate((option) => option.disabled)
  for (const [i, group] of groups.entries()) {
    step('manual grouping ' + (i + 1))
    await get(group.paired ? '[value=paired]' : '[value=single]').check()
    assert.equal(await first.inputValue(), '')
    for (const earlier of groups.slice(0, i)) {
      for (const used of earlier.inputs) assert(await disabledOption(first, used.id))
    }
    await first.selectOption(group.inputs[0].id)
    if (group.paired) {
      assert.equal(await second.inputValue(), '')
      assert(await disabledOption(second, group.inputs[0].id))
      await second.selectOption(group.inputs[1].id)
    }
    if (i < 2) await reference.selectOption(group.ref.id)
    assert.equal(await reference.inputValue(), group.ref.id)
    const name = get('#pack-name')
    assert.equal(await name.inputValue(), '')
    if (!i) assert.equal(await name.getAttribute('placeholder'), basename(group.output))
    if (i === 1) {
      await name.fill(basename(groups[0].output).toLowerCase())
      await get('#batch-error').waitFor()
      assert(await add.isDisabled())
    }
    if (i === 2) await get('#pack-dir').fill(alternate)
    if (i) await name.fill(basename(group.output))
    await add.click()
    await rows.nth(i).waitFor()
    assert.equal(await first.inputValue(), '')
    assert.equal(await reference.inputValue(), group.ref.id)
    assert((await rows.nth(i).innerText()).includes(basename(group.output)))
    assert(await submit.isDisabled())
    assert.equal(sent.length, 0)
  }
  step('stay on page, no implicit jobs, path disclosure only on request')
  await get('#batch-next').click()
  assert.deepEqual(await state(), ['draft', 'draft', 'draft'])
  await planner.locator('a[href*="/jobs"]').first().click()
  await get('#batch-leave-stay').click()
  assert.deepEqual(await state(), ['draft', 'draft', 'draft'])
  assert.equal((await listing()).total, 0)
  assert.equal(sent.length, 0)
  const masked = async () => {
    const html = await planner.innerHTML()
    assert(!html.toLowerCase().includes(basename(root).toLowerCase()))
    assert(!html.includes(basename(alternate)))
    assert(!/[a-f0-9]{64}/i.test(html))
  }
  await masked()
  await get('#batch-paths').click()
  assert((await planner.innerText()).includes(basename(root)))
  await get('#batch-paths').click()
  await masked()
  for (const width of [360, 1380]) {
    await page.setViewportSize({ width, height: 960 })
    await planner.evaluate(
      () => new Promise((ok) => requestAnimationFrame(() => requestAnimationFrame(() => ok()))),
    )
    assert(
      await planner.evaluate(
        (el) =>
          el.scrollWidth <= el.clientWidth + 1 && document.documentElement.scrollWidth <= innerWidth + 1,
      ),
    )
  }
  if (shots) writeFileSync(join(shots, 'batch-plan.png'), await capture(planner), { flag: 'wx' })
  console.log(
    'PASS three reviewed groups, folder-aware output collisions, disabled duplicates and no automatic jobs',
  )

  // The two folders are on one local test volume. Exercise a *real* shortfall
  // without allocating data, then restore the disposable service's preferences.
  const storageSettings = await api('/settings/storage')
  const estimates = groups.map(({ inputs }) => {
    const size = inputs.reduce((n, f) => n + f.manifest.bytes, 0)
    return size + Math.ceil(size / 50) + 16 * 1024 ** 2
  })
  const measure = async (from, reserve) => {
    const pending = groups.slice(from)
    assert.equal(probes.length, from)
    assert.equal(await report.count(), 0)
    const [reply] = await Promise.all([waitPost(space), checkSpace.click()])
    assert.equal(reply.status(), 200)
    assert.equal(probes.length, from + 1)
    const body = reply.request().postDataJSON()
    assert.deepEqual(body, {
      items: pending.map((group, i) => ({
        kind: 'reads_zip',
        file_id: group.inputs[0].id,
        second_file_id: group.inputs[1]?.id ?? null,
        reference_id: group.ref.id,
        output_dir: body.items[i].output_dir,
      })),
    })
    for (const [i, item] of body.items.entries()) sameFile(item.output_dir, dirname(pending[i].output))
    const snapshot = await reply.json()
    const free = snapshot.groups[0].available_bytes
    assert(Number.isSafeInteger(free) && free >= 0)
    const needed = estimates.slice(from).reduce((n, value) => n + value, 0)
    const short = Math.max(0, needed + reserve - free)
    assert.deepEqual(snapshot, {
      low_water_bytes: reserve,
      groups: [
        {
          rows: pending.map((_, i) => i),
          available_bytes: free,
          needed_bytes: needed,
          shortfall_bytes: short,
          grouped: true,
        },
      ],
    })
    await report.locator('.volume').waitFor()
    assert.equal(await report.locator('.volume').count(), 1)
    assert.equal(
      await report.locator('.head strong').first().innerText(),
      from ? '第 2、3 组' : '第 1、2、3 组',
    )
    assert(hidden(await report.innerHTML()))
    assert.equal(await report.locator('.short').count(), short > 0 ? 1 : 0)
    assert.equal(sent.length, from)
    assert(!(await confirm.isChecked()))
    assert(await submit.isDisabled())
    return short
  }
  step('explicit same-volume space check with a single reserve and a positive shortfall')
  const high = 2 ** 52
  try {
    await api('/settings/storage', { ...storageSettings, low_water_bytes: high }, 'PUT')
    assert((await measure(0, high)) > 0)
  } finally {
    await api('/settings/storage', storageSettings, 'PUT')
  }
  assert.equal((await listing()).total, 0)
  console.log('PASS one volume, two folders, three estimates, one reserve and a visible shortfall')

  step('interrupt only the browser response after a successful real POST')
  let accepted
  await page.route(
    jobs,
    async (route) => {
      const req = route.request()
      if (req.method() !== 'POST' || req.postDataJSON().kind !== 'reads_zip') return route.fallback()
      try {
        const reply = await route.fetch({ maxRedirects: 0, timeout: 12000 })
        assert.equal(reply.status(), 200)
        accepted = await reply.json()
      } catch {
        errors++
      } finally {
        await route.abort('failed')
      }
    },
    { times: 1 },
  )
  await confirm.check()
  await submit.click()
  const recheck = planner.locator('[data-test=batch-recheck]')
  await recheck.waitFor()
  assert.equal(await report.count(), 0)
  assert(accepted?.id)
  assert.deepEqual(await state(), ['unknown', 'draft', 'draft'])
  assert.equal(sent.length, 1)
  assert.equal(lookups.length, 0)
  assert.equal((await listing()).total, 1)
  assert.equal(await submit.count(), 0)
  await masked()
  step('lookup original request without re-creating or continuing')
  const [lookup] = await Promise.all([waitPost(jobs + '/lookup'), recheck.click()])
  assert.equal(lookup.status(), 200)
  const reconciled = await lookup.json()
  assert.equal(reconciled.id, accepted.id)
  assert(hidden(reconciled))
  assert.deepEqual(lookups, [{ client_request_id: sent[0].client_request_id }])
  await confirm.waitFor()
  assert.deepEqual(await state(), ['submitted', 'draft', 'draft'])
  assert(!(await confirm.isChecked()))
  assert(await submit.isDisabled())
  assert.equal(sent.length, 1)
  assert.equal((await listing()).total, 1)
  console.log(
    'PASS lost POST response recovered by a read-only lookup without replay or automatic continuation',
  )

  step('recheck just the two unsent groups with original row numbers')
  await measure(1, storageSettings.low_water_bytes)
  step('explicit second consent then independent submissions')
  await confirm.focus()
  await page.keyboard.press('Space')
  await submit.focus()
  await page.keyboard.press('Enter')
  await rows.nth(2).locator('[data-test=batch-job]').waitFor()
  assert.deepEqual(await state(), ['submitted', 'submitted', 'submitted'])
  assert.equal(await report.count(), 0)
  assert.equal(await checkSpace.count(), 0)
  assert.equal(lookups.length, 1)
  assert.equal(sent.length, 3)
  assert.equal(responses.length, 2)
  const created = [accepted, ...(await Promise.all(responses.map((response) => response.json())))]
  assert.equal(new Set(created.map((job) => job.id)).size, 3)
  assert.equal(new Set(sent.map((body) => body.client_request_id)).size, 3)
  const hashes = new Set()
  for (const [i, group] of groups.entries()) {
    step('protected ZIP snapshot ' + (i + 1))
    const req = sent[i]
    assert(req.client_request_id)
    sameFile(req.output_dir, dirname(group.output))
    assert.deepEqual(req, {
      kind: 'reads_zip',
      file_id: group.inputs[0].id,
      second_file_id: group.inputs[1]?.id ?? null,
      reference_id: group.ref.id,
      threads: null,
      output_dir: req.output_dir,
      output_name: basename(group.output),
      client_request_id: req.client_request_id,
    })
    const job = await completed(created[i].id)
    assert.equal(job.params.estimated_output_bytes, estimates[i])
    const link = new URL(await rows.nth(i).locator('[data-test=batch-job]').getAttribute('href'), base)
    assert.equal(link.origin, base)
    assert.equal(link.pathname, '/jobs')
    assert.equal(link.searchParams.get('id'), job.id)
    assert.equal(link.searchParams.get('group'), 'archive')
    const history = await listing()
    assert.equal(history.total, 3)
    const listed = history.items.find((item) => item.id === job.id)
    for (const value of [created[i], job, listed, ...(i ? [] : [reconciled])]) {
      assert.equal(value.kind, 'reads_zip')
      assert.equal(value.input_file_id, req.file_id)
      assert.equal(value.params.file_id, req.file_id)
      assert.equal(value.params.second_file_id, req.second_file_id)
      assert.equal(value.params.reference_id, req.reference_id)
      assert.equal(value.output_path, null)
      assert(!value.params.request)
      assert(!JSON.stringify(value).includes(req.client_request_id))
      assert(hidden(value))
    }
    assert(hidden(await api('/jobs/' + job.id + '/events')))
    step('independent output, reference and byte checks ' + (i + 1))
    const { path } = await api('/jobs/' + job.id + '/archive-path', {})
    sameFile(path, group.output)
    verifyArchive(group, job)
    hashes.add(job.result.sha256)
  }
  assert.equal(hashes.size, 3)
  assert.deepEqual(sources.map(digest), originals)
  for (const dir of [pub, alternate]) {
    const files = readdirSync(dir)
    assert(!files.some((name) => name.startsWith('.reads-part-')))
    assert.deepEqual(
      new Set(files.filter((name) => name.endsWith('.zip'))),
      new Set(groups.filter((group) => dirname(group.output) === dir).map((group) => basename(group.output))),
    )
  }
  step('offline privacy and local cleanup')
  await masked()
  const storage = await page.evaluate(() => JSON.stringify([localStorage, sessionStorage]))
  assert(hidden(storage))
  for (const request of sent) assert(!storage.includes(request.client_request_id))
  await get('#batch-clear').click()
  assert.equal(await rows.count(), 0)
  step('discard one new draft by leaving without sending a fourth task')
  await get('[value=single]').check()
  await first.selectOption(single.inputs[0].id)
  await get('#pack-name').fill('Demo-Unsent.zip')
  await add.click()
  assert.deepEqual(await state(), ['draft'])
  await planner.locator('a[href*="/jobs"]').first().click()
  await get('#batch-leave-confirm').click()
  await page.waitForURL(base + '/jobs?group=archive')
  await page.goBack({ waitUntil: 'domcontentloaded' })
  await get('.packing').waitFor()
  assert.equal(await rows.count(), 0)
  assert.equal((await listing()).total, 3)
  assert.equal(sent.length, 3)
  assert.equal(probes.length, 2)
  assert.equal(errors, 0)
  assert.equal(externalRequests(), 0)
  console.log(
    'PASS three independent ZIPs, exact reference and SHA-256 checks, private paths, unchanged originals and no external browser requests',
  )
}
await run('batch-pack', main, () => stage)
