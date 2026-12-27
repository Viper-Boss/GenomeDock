// SPDX-License-Identifier: AGPL-3.0-only
// Node 22+. See README.md for GD_QA_* executable paths. Synthetic files only.
import assert from 'node:assert/strict'
import { execFileSync } from 'node:child_process'
import { mkdirSync, readFileSync, readdirSync, statSync, writeFileSync } from 'node:fs'
import { basename, dirname, join, resolve } from 'node:path'
import { fixtures, length } from './read-fixtures.mjs'
import { zipEntries } from './zip-entries.mjs'
import { archiveChecks, capture } from './archive-checks.mjs'
import { connect, digest, required, run, workspace } from './local-session.mjs'

let stage = 'environment'
const step = (label) => {
  stage = label
}
function sameFile(actual, expected) {
  const a = statSync(actual, { bigint: true }),
    b = statSync(expected, { bigint: true })
  assert.equal(a.dev, b.dev)
  assert.equal(a.ino, b.ino)
}
function verifyZip(path, group, reference) {
  const files = group.inputs.map((item) => item.manifest)
  const expected = { schema: 1, layout: group.paired ? 'paired' : 'single', files, reference }
  for (const [name, { method, data }] of zipEntries(path, files.length)) {
    if (name === 'manifest.json') assert.deepEqual(JSON.parse(data.toString('utf8')), expected)
    else {
      const input = group.inputs.find((f) => f.manifest.entry === name)
      assert(input)
      assert.equal(method, group.paired ? 0 : 8)
      assert.deepEqual(data, readFileSync(input.path))
    }
  }
}

function verifyCram(path, group, session) {
  const { samtools, pub, env } = session
  const cmd = (...args) =>
    execFileSync(samtools, args, {
      cwd: pub,
      env,
      windowsHide: true,
      timeout: 15000,
      encoding: 'utf8',
      stdio: ['ignore', 'pipe', 'ignore'],
    })
  cmd('quickcheck', path)
  const view = (...args) => cmd('view', '--no-PG', '-T', group.ref.path, '-F', '0x900', ...args).trim()
  const lines = view('-h', path).split(/\r?\n/)
  const header = lines.filter((l) => l.startsWith('@'))
  assert(
    header.some(
      (line) => line.startsWith('@SQ\tSN:chrDemo\t') && line.split('\t').includes('M5:' + group.ref.m5),
    ),
  )
  assert(header.every((line) => !/\t(UR|CL|SM):/.test(line) && !line.includes(basename(session.root))))
  const rows = lines.filter((l) => !l.startsWith('@'))
  assert.equal(rows.length, group.inputs.length)
  for (const [i, input] of group.inputs.entries()) {
    const fields = rows[i].split('\t')
    assert.equal(fields[0], 'demo-read')
    assert.equal(Number(fields[1]) & 0xc5, group.paired ? (i ? 129 : 65) : 0)
    assert.equal((Number(fields[1]) & 16) !== 0, i === 1)
    assert.equal(fields[2], 'chrDemo')
    assert.equal(Number(fields[3]), input.offset + 1)
    assert.equal(fields[9], input.seq)
    assert.equal(fields[10], input.qual)
  }
  assert(statSync(path + '.crai').size > 0)
  assert.equal(view('-c', path, 'chrDemo:101-550'), String(group.inputs.length))
  assert.equal(view('-c', path, 'chrDemo:701-900'), '0')
}

async function main() {
  const session = workspace()
  const { pub, root } = session
  const aligner = required('MINIMAP2')
  const shots = process.env.GD_QA_SHOTS ? resolve(process.env.GD_QA_SHOTS) : null
  if (shots) mkdirSync(shots, { recursive: true })
  step('synthetic FASTA and FASTQ')
  const { refs, groups } = fixtures(pub)
  const paths = [...refs, ...groups.flatMap((g) => g.inputs)].map((f) => f.path)
  const originals = paths.map(digest)
  const { ctx, api, completed, base, externalRequests } = await connect(
    session,
    { GENOMEDOCK_MINIMAP2: aligner },
    step,
    'zh-CN',
  )
  step('local engine versions')
  const engines = await api('/engines')
  assert(engines.samtools.ok && engines.minimap2.ok)
  assert.equal(engines.minimap2.version, '2.31-r1302')
  const storage = await api('/settings/storage')
  const { low_water_bytes } = storage
  assert.equal(storage.output_dir, '')
  const alternative = join(pub, 'Other-folder')
  mkdirSync(alternative)
  const setGlobal = (output_dir) => api('/settings/storage', { ...storage, output_dir }, 'PUT')
  let probes = 0,
    clicks = 0
  const page = await ctx.newPage()
  const checks = archiveChecks({ page, base, api, pub, root, step })
  page.setDefaultTimeout(15000)
  let errors = 0
  page.on('pageerror', () => errors++)
  page.on('download', () => errors++)
  page.on('request', (r) => {
    const url = r.url()
    if (url === base + '/api/v1/archive/space') probes++
    if (url.includes(basename(root)) || paths.some((path) => url.includes(basename(path)))) errors++
  })
  const get = (s) => page.locator(s)
  const form = get('.packing')
  const start = get('[data-test=pack-start]')
  const check = get('[data-test=confirm-cram]')
  const result = get('#read-pack-result')
  const waitResponse = (path) =>
    page.waitForResponse((r) => r.request().method() === 'POST' && r.url() === base + '/api/v1/' + path)
  const screenshot = async (locator, name) => {
    if (!shots) return
    const visible = await locator.innerText()
    assert(!visible.includes(basename(root)) && !/[a-f0-9]{64}/i.test(visible))
    const image = await capture(locator)
    writeFileSync(join(shots, name + '.png'), image, { flag: 'wx' })
  }
  const fit = async (locator, width) => {
    await page.setViewportSize({ width, height: 960 })
    await locator.evaluate(
      () => new Promise((ok) => requestAnimationFrame(() => requestAnimationFrame(() => ok()))),
    )
    assert(
      await locator.evaluate(
        (el) =>
          el.scrollWidth <= el.clientWidth + 1 && document.documentElement.scrollWidth <= innerWidth + 1,
      ),
    )
  }
  const packPage = async () => {
    await page.goto(base + '/convert?kind=reads_pack', { waitUntil: 'domcontentloaded' })
    await form.waitFor()
    assert(await start.isDisabled())
    assert(await get('[value=reads_zip]').isChecked())
  }
  const keyboardPicker = async (opener) => {
    const r1 = get('[data-test=read-first]')
    const selected = await r1.inputValue()
    await opener.focus()
    await page.keyboard.press('Enter')
    const picker = get('dialog[open]')
    await picker.waitFor()
    const focused = () => picker.evaluate((el) => el.contains(document.activeElement))
    assert(await focused())
    for (const key of ['Shift+Tab', ...Array(12).fill('Tab')]) {
      await page.keyboard.press(key)
      assert(await focused())
    }
    await get('#picker-path').focus()
    await page.keyboard.press('Escape')
    await picker.waitFor({ state: 'detached' })
    await page.waitForFunction((node) => document.activeElement === node, await opener.elementHandle())
    assert.equal(await r1.inputValue(), selected)
  }
  step('register FASTQ from the empty library')
  await packPage()
  for (const group of groups)
    for (const file of group.inputs) {
      await get('[data-test=import-reads]').click()
      await get('#picker-path').fill(file.path)
      const [r] = await Promise.all([waitResponse('files/register'), get('.modal .mf .primary').click()])
      assert.equal(r.status(), 200)
      const { registered, errors } = await r.json()
      assert.equal(errors.length, 0)
      assert.equal(registered.length, 1)
      file.id = registered[0].id
      await get('[data-test=read-first] option[value="' + file.id + '"]').waitFor({ state: 'attached' })
    }
  assert(await start.isDisabled())
  console.log('PASS in-place registration without auto-submit')
  // Import one reference with no existing choice, and a second while the
  // first is selected. Only explicitly applying a verified result may change it.
  step('local reference import in place')
  await get('[value=paired]').check()
  await get('[data-test=read-first]').selectOption(groups[1].inputs[0].id)
  await get('[data-test=read-second]').selectOption(groups[1].inputs[1].id)
  step('FASTQ dialog keyboard focus and preserved selection')
  await keyboardPicker(get('[data-test=import-reads]'))
  await get('[value=reads_cram]').check()
  await get('#pack-name').fill('Demo-Selection.cram')
  for (const [i, ref] of refs.entries()) {
    step('in-place reference ' + ref.name)
    await get('[data-test=fasta-import]').click()
    assert(await get('[data-test=pack-reference]').isDisabled())
    assert(await start.isDisabled())
    if (!i) {
      step('reference dialog keyboard focus and restored trigger')
      await keyboardPicker(get('[data-test=fasta-pick]'))
      console.log('PASS keyboard focus inside the picker and return to the FASTQ and reference triggers')
    }
    await get('[data-test=fasta-pick]').click()
    await get('#picker-path').fill(ref.path)
    await get('.modal .mf .primary').click()
    const [r] = await Promise.all([
      waitResponse('references/import'),
      get('[data-test=fasta-submit]').click(),
    ])
    assert(r.ok())
    const response = await r.json()
    assert.deepEqual(r.request().postDataJSON(), { path: ref.path })
    await completed(response.job.id)
    ref.id = response.reference.id
    const records = await api('/references/' + ref.id + '/contigs')
    assert.equal(records.length, 1)
    assert.equal(records[0].md5, ref.m5)
    const choose = get('[data-test=fasta-choose]')
    await choose.waitFor()
    assert.equal(await get('[data-test=pack-reference]').inputValue(), i === 0 ? '' : refs[0].id)
    assert(await start.isDisabled())
    await fit(form, 360)
    await fit(form, 1440)
    if (i === 1) await screenshot(form, 'reference-choice')
    await choose.click()
    assert.equal(await get('[data-test=pack-reference]').inputValue(), ref.id)
    assert.equal(await get('#pack-name').inputValue(), 'Demo-Selection.cram')
    assert.equal(await get('[data-test=read-first]').inputValue(), groups[1].inputs[0].id)
    assert.equal(await get('[data-test=read-second]').inputValue(), groups[1].inputs[1].id)
    assert(!(await check.isChecked()))
    assert(await start.isDisabled())
    await check.check()
    assert(await start.isEnabled())
  }
  assert.notEqual(refs[0].id, refs[1].id)
  assert.notEqual(refs[0].m5, refs[1].m5)
  console.log(
    'PASS two in-place FASTA imports with distinct M5, manual selection, preserved input pair and output',
  )
  const prepare = async (group, cram, ref, custom) => {
    const prefix = stage
    await packPage()
    await get(group.paired ? '[value=paired]' : '[value=single]').check()
    await get('[data-test=read-first]').selectOption(group.inputs[0].id)
    if (group.paired) {
      const choices = get('[data-test=read-second]')
      step(prefix + ' duplicate guard')
      assert(
        await choices
          .locator('option[value="' + group.inputs[0].id + '"]')
          .evaluate((option) => option.disabled),
      )
      step(prefix + ' incomplete pair')
      assert(await start.isDisabled())
      step(prefix + ' second end')
      await choices.selectOption(group.inputs[1].id)
    }
    step(prefix + ' resolve reviewed destination')
    await get('[data-test=pack-target][data-origin]').waitFor()
    if (cram) {
      await get('[value=reads_cram]').check()
      assert(await start.isDisabled())
      assert(await check.isDisabled())
    }
    if (ref) await get('[data-test=pack-reference]').selectOption(ref.id)
    if (custom) await get('#pack-name').fill(custom)
    if (cram) {
      assert(await start.isDisabled())
      await check.check()
      await get('#pack-threads').selectOption('2')
      assert(!(await check.isChecked()))
      assert(await start.isDisabled())
      await check.check()
      await get('[data-test=pack-reference]').selectOption(refs.find((r) => r.id !== ref.id).id)
      assert(!(await check.isChecked()))
      assert(await start.isDisabled())
      await get('[data-test=pack-reference]').selectOption(ref.id)
      await check.check()
    }
    step(prefix + ' ready')
    assert(await start.isEnabled())
    step(prefix + ' default name')
  }
  step('visible destination type with hidden global and manual paths')
  const destination = get('[data-test=pack-target]')
  const inspectDestination = async (origin, expected) => {
    await get('[data-test=pack-target][data-origin=' + origin + ']').waitFor()
    const show = get('[data-test=pack-target-toggle]')
    const path = get('[data-test=pack-target-path]')
    assert.equal(await path.count(), 0)
    assert(!(await destination.innerHTML()).includes(basename(root)))
    await show.click()
    sameFile((await path.innerText()).trim(), expected)
    await show.click()
    assert.equal(await path.count(), 0)
    assert(!(await destination.innerHTML()).includes(basename(root)))
  }
  await setGlobal(alternative)
  await prepare(groups[0], false, null, '')
  await inspectDestination('settings', alternative)
  const field = get('#pack-dir')
  await field.fill(pub)
  await field.blur()
  assert.equal(await field.inputValue(), '')
  await inspectDestination('manual', pub)
  await setGlobal('')
  await field.focus()
  assert.equal(await field.inputValue(), pub)
  await field.fill('')
  await field.blur()
  await inspectDestination('first', pub)
  assert.equal(probes, 0)
  console.log('PASS global, manual and input folder labels with explicit path checks only')
  let conflictPath
  const expectedOutputs = new Set()
  for (const group of groups)
    for (const cram of [false, true]) {
      const kind = cram ? 'reads_cram' : 'reads_zip'
      const label = (group.paired ? 'paired ' : 'single ') + kind
      // ZIP uses the other reference, by deliberate user choice. This is metadata only.
      const ref = cram ? group.ref : group.paired ? refs[0] : null
      const custom = group.paired && cram ? 'Demo-Selected.cram' : ''
      step(label + ' UI')
      await prepare(group, cram, ref, custom)
      const outputName =
        custom ||
        basename(group.inputs[0].path).replace(/\.(?:fq|fastq)(?:\.gz)?$/i, '') +
          '.reads.' +
          (cram ? 'cram' : 'zip')
      if (!custom) assert.equal(await get('#pack-name').getAttribute('placeholder'), outputName)
      const size = group.inputs.reduce((sum, f) => sum + f.manifest.bytes, 0)
      assert.equal(await get('#pack-dir').inputValue(), '')
      const folder = dirname(group.inputs[0].path)
      await inspectDestination('first', folder)
      if (group.paired) {
        step(label + ' form mobile')
        await fit(form, 390)
        step(label + ' form desktop')
        await fit(form, 1380)
        step(label + ' form screenshot')
        await screenshot(form, kind + '-form')
      }
      step(label + ' on-demand output space without filenames or submission options')
      assert.equal(probes, clicks)
      const space = get('#archive-space-result')
      assert.equal(await space.count(), 0)
      const [probe] = await Promise.all([waitResponse('archive/space'), get('#archive-space-check').click()])
      assert.equal(probe.status(), 200)
      assert.equal(probes, ++clicks)
      assert.deepEqual(probe.request().postDataJSON(), {
        items: [
          {
            kind,
            file_id: group.inputs[0].id,
            second_file_id: group.inputs[1]?.id ?? null,
            reference_id: ref?.id ?? null,
            output_dir: folder,
          },
        ],
      })
      const snapshot = await probe.json()
      const free = snapshot.groups[0].available_bytes
      assert(Number.isSafeInteger(free) && free >= 0)
      const expected = cram
        ? size * (group.paired ? 16 : 4) + statSync(ref.path).size + 128 * 1024 ** 2
        : size + Math.ceil(size / 50) + 16 * 1024 ** 2
      assert.deepEqual(snapshot, {
        low_water_bytes,
        groups: [
          {
            rows: [0],
            grouped: true,
            available_bytes: free,
            needed_bytes: expected,
            shortfall_bytes: Math.max(0, expected + low_water_bytes - free),
          },
        ],
      })
      await space.locator('.volume').waitFor()
      const html = await space.innerHTML()
      assert(![root, ...paths, outputName].some((path) => html.includes(basename(path))))
      assert(await start.isEnabled())
      // A settings change in a second tab must not move a reviewed output.
      await setGlobal(alternative)
      step(label + ' submit')
      const [response] = await Promise.all([waitResponse('jobs'), start.click()])
      assert.equal(response.status(), 200)
      const req = response.request().postDataJSON()
      assert.equal(req.output_dir, folder)
      assert.equal(req.output_dir, probe.request().postDataJSON().items[0].output_dir)
      await setGlobal('')
      assert.equal(req.kind, kind)
      assert.equal(req.file_id, group.inputs[0].id)
      assert.equal(req.second_file_id, group.inputs[1]?.id ?? null)
      assert.equal(req.reference_id, ref?.id ?? null)
      assert.equal(req.output_name, custom || null)
      assert.equal(req.threads, cram ? 2 : null)
      const { id } = await response.json()
      await page.waitForURL(base + '/jobs?id=' + id)
      step(label + ' task')
      const job = await completed(id)
      step(label + ' output path')
      const output = join(pub, outputName)
      expectedOutputs.add(outputName)
      await checks.pathCheck(response, job, output, paths)
      step(label + ' parameters')
      assert.equal(job.kind, kind)
      assert.equal(job.params.reference_id, ref?.id ?? null)
      assert.equal(job.params.second_file_id, group.inputs[1]?.id ?? null)
      step(label + ' space estimate')
      assert.equal(job.params.estimated_output_bytes, snapshot.groups[0].needed_bytes)
      const data = job.result
      step(label + ' file digest')
      assert.equal(data.input_bytes, size)
      assert.equal(data.bytes, statSync(output).size)
      assert.equal(data.sha256, digest(output))
      step(label + ' input metadata')
      assert.equal(data.paired, group.paired)
      assert.equal(data.reads, group.inputs.length)
      assert.equal(data.bases, data.reads * length)
      assert.deepEqual(
        data.files,
        group.inputs.map((f) => f.manifest),
      )
      step(label + ' reference metadata')
      assert.deepEqual(data.reference, ref?.summary ?? null)
      assert(!JSON.stringify(data).includes(basename(root)))
      if (cram) {
        step(label + ' CRAM verification')
        assert.equal(data.index_bytes, statSync(output + '.crai').size)
        step(label + ' CRAI digest')
        assert.equal(data.index_sha256, digest(output + '.crai'))
        step(label + ' decoded reads and index')
        expectedOutputs.add(outputName + '.crai')
        assert.equal(data.mapped_reads, data.reads)
        assert.equal(data.minimap2, '2.31-r1302')
        assert(data.output_file_id)
        const { file } = await api('/files/' + data.output_file_id)
        sameFile(file.path, output)
        assert.equal(file.format, 'cram')
        verifyCram(output, group, session)
      } else {
        step(label + ' ZIP verification')
        verifyZip(output, group, data.reference)
        if (!group.paired) conflictPath = output
      }
      step(label + ' result panel')
      await result.waitFor()
      const summary = result.locator('details summary')
      assert.equal(await result.locator('details[open]').count(), 0)
      assert(!(await result.innerText()).includes(data.sha256))
      if (group.paired) await screenshot(result, kind + '-result')
      await summary.click()
      for (const [key, hash] of Object.entries({
        output: data.sha256,
        index: cram ? data.index_sha256 : undefined,
        reference: ref?.summary.sha256,
        R1: data.files[0].sha256,
        R2: data.files[1]?.sha256,
      })) {
        const node = result.locator('[data-hash="' + key + '"]')
        if (hash) assert((await node.innerText()).includes(hash))
        else assert.equal(await node.count(), 0)
      }
      await fit(result, 390)
      await fit(result, 1380)
      if (cram) assert.equal(await get('#extract-toggle').count(), 0)
      else {
        await summary.click()
        await checks.extracted(
          job,
          output,
          group.inputs.map((item) => item.manifest.entry),
        )
      }
      await checks.verify(job, output, group.paired)
      assert.deepEqual(paths.map(digest), originals)
      console.log('PASS ' + label + ' UI, output, reference, digest and layout')
    }
  // Verify the complete ID-only path in addition to manual preparation.
  // Use the second reference after switching away from the first. The
  // preview must never imply consent to align or start an expensive job.
  step('delivery list to reference compression')
  const checkedPair = groups.find((g) => g.paired)
  const [left, right] = checkedPair.inputs
  const reviewed = checkedPair.ref
  const other = refs.find((ref) => ref.id !== reviewed.id)
  const submissions = []
  const captureJob = (request) => {
    if (request.url() === base + '/api/v1/jobs' && request.method() === 'POST')
      submissions.push(request.postDataJSON())
  }
  page.on('request', captureJob)
  await page.goto(base + '/personal', { waitUntil: 'domcontentloaded' })
  const panel = get('.delivery')
  const by = (name) => panel.locator('[data-test=delivery-' + name + ']')
  for (const item of [right, left]) await panel.locator('.choice input[value="' + item.id + '"]').check()
  await panel.locator('.scope .primary').click()
  await by('ledger').locator('details.manifest summary').click()
  await by('ledger')
    .locator('textarea')
    .fill([right, left].map((f) => f.manifest.sha256 + ' *' + basename(f.path)).join('\n'))
  await by('review').click()
  assert.equal(submissions.length, 0)
  await by('confirm').check()
  await by('start').click()
  const jump = by('pack-pair')
  await jump.waitFor()
  const link = '/convert?kind=reads_pack&file=' + left.id + '&mate=' + right.id
  assert.equal(await jump.getAttribute('href'), link)
  assert.equal(submissions.length, 2)
  assert.deepEqual(new Set(submissions.map((r) => r.file_id)), new Set([left.id, right.id]))
  for (const req of submissions) {
    assert.equal(req.kind, 'sha256')
    assert.deepEqual(Object.keys(req).sort(), ['client_request_id', 'file_id', 'kind'])
  }
  await jump.click()
  await page.waitForURL(base + link)
  await get('[data-test=read-pair-prefilled]').waitFor()
  step('verified pair still needs an explicit reference and fresh consent')
  const selectRef = get('[data-test=pack-reference]')
  await get('[value=reads_cram]').check()
  assert.equal(await selectRef.inputValue(), '')
  assert(await start.isDisabled())
  const extra = 'Demo-Handoff.cram'
  await get('#pack-name').fill(extra)
  await get('#pack-threads').selectOption('2')
  await selectRef.selectOption(other.id)
  await check.check()
  assert(await start.isEnabled())
  await selectRef.selectOption(reviewed.id)
  assert(!(await check.isChecked()))
  assert(await start.isDisabled())
  assert.equal(await get('[data-test=read-first]').inputValue(), left.id)
  assert.equal(await get('[data-test=read-second]').inputValue(), right.id)
  assert.equal(submissions.length, 2)
  await check.check()
  await fit(form, 320)
  await fit(form, 1380)
  await page.setViewportSize({ width: 1380, height: 1360 })
  await screenshot(form, 'delivery-cram')
  await page.setViewportSize({ width: 1380, height: 960 })
  step('explicit paired CRAM and CRAI readback')
  const [reply] = await Promise.all([waitResponse('jobs'), start.click()])
  assert.equal(reply.status(), 200)
  assert.equal(submissions.length, 3)
  const req = submissions[2]
  assert.equal(req.kind, 'reads_cram')
  assert.equal(req.file_id, left.id)
  assert.equal(req.second_file_id, right.id)
  assert.equal(req.reference_id, reviewed.id)
  assert.equal(req.output_name, extra)
  const { id } = await reply.json()
  await page.waitForURL(base + '/jobs?id=' + id)
  const aligned = await completed(id)
  const output = join(pub, extra)
  assert.equal(aligned.params.reference_id, reviewed.id)
  assert.deepEqual(aligned.result.reference, reviewed.summary)
  assert.deepEqual(
    aligned.result.files,
    checkedPair.inputs.map((f) => f.manifest),
  )
  assert.equal(aligned.result.sha256, digest(output))
  assert.equal(aligned.result.index_sha256, digest(output + '.crai'))
  verifyCram(output, checkedPair, session)
  assert.equal(submissions.length, 3)
  page.off('request', captureJob)
  expectedOutputs.add(extra)
  expectedOutputs.add(extra + '.crai')
  assert.deepEqual(paths.map(digest), originals)
  console.log('PASS confirmed delivery pair, changed reference, renewed consent, decoded CRAM and CRAI')
  step('output name conflict')
  const before = digest(conflictPath)
  await prepare(groups[0], false, null, '')
  const [duplicate] = await Promise.all([waitResponse('jobs'), start.click()])
  assert.equal(duplicate.status(), 409)
  assert.equal((await duplicate.json()).code, 'OUTPUT_EXISTS')
  const alert = form.locator('[role=alert]').filter({ hasText: '输出文件已存在' })
  await alert.waitFor()
  const message = await alert.innerText()
  assert(!message.includes(basename(root)) && !message.includes(basename(conflictPath)))
  assert.equal(digest(conflictPath), before)
  step('swapped mates fail closed')
  const pair = groups[1]
  await prepare({ ...pair, inputs: [...pair.inputs].reverse() }, false, null, 'Rejected.zip')
  const [swapped] = await Promise.all([waitResponse('jobs'), start.click()])
  assert.equal(swapped.status(), 200)
  const failedId = (await swapped.json()).id
  await page.waitForURL(base + '/jobs?id=' + failedId)
  const error = get('.detail .notice.err').filter({ hasText: 'INVALID_INPUT' })
  await error.waitFor()
  const failed = await api('/jobs/' + failedId)
  assert.equal(failed.state, 'failed')
  assert.equal(failed.error_code, 'INVALID_INPUT')
  assert.equal(await result.count(), 0)
  const warning = await error.innerText()
  for (const name of [basename(root), 'demo-read', ...paths.map((p) => basename(p))])
    assert(!warning.includes(name))
  console.log('PASS swapped R1/R2 rejected without a success panel')
  step('failed archive manual read-only inspection')
  const inspection = get('#archive-inspection')
  const look = get('#archive-inspect')
  const show = get('#archive-show-location')
  const planned = join(pub, 'Rejected.zip')
  const inspectResponse = () => waitResponse('jobs/' + failedId + '/archive-inspection')
  await inspection.waitFor()
  assert.equal(await get('#archive-observation').count(), 0)
  const [report] = await Promise.all([inspectResponse(), look.click()])
  assert.equal(report.status(), 200)
  assert.deepEqual(report.request().postDataJSON(), {})
  const details = await report.json()
  assert.equal(details.output_name, 'Rejected.zip')
  sameFile(details.directory, pub)
  assert.equal(details.output_status, 'absent')
  assert.equal(details.index_status, null)
  await get('#archive-observation [data-file=output][data-status=absent]').waitFor()
  assert(!(await inspection.innerText()).includes('Rejected.zip'))
  await show.click()
  assert((await inspection.innerText()).includes('Rejected.zip'))
  await get('#archive-inspect-close').click()
  assert(!(await inspection.innerText()).includes(basename(root)))
  assert(!readdirSync(pub).includes(basename(planned)))
  console.log(
    'PASS failed archive location hidden until requested and absence checked without touching the output',
  )
  step('read-only inputs, outputs, local browser')
  assert.deepEqual(paths.map(digest), originals)
  assert(!readdirSync(pub).some((name) => name.startsWith('.reads-part-')))
  assert.deepEqual(
    new Set(readdirSync(pub).filter((n) => /\.(cram|crai|zip|part)$/.test(n))),
    expectedOutputs,
  )
  assert.deepEqual(readdirSync(alternative), [])
  assert.equal(probes, groups.length * 2)
  assert.equal(errors, 0)
  assert.equal(externalRequests(), 0)
  console.log('PASS protected output, unchanged originals and no external browser requests')
}
await run('read-pack', main, () => stage)
