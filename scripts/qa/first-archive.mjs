// SPDX-License-Identifier: AGPL-3.0-only
// Two fresh installations. Never capture the directory step or an online identity.
import assert from 'node:assert/strict'
import { mkdirSync, writeFileSync } from 'node:fs'
import { basename, join, resolve } from 'node:path'
import { capture } from './archive-checks.mjs'
import { connect, freshWorkspace, required, run, workspace } from './local-session.mjs'

let stage = 'environment'
const step = (label) => { stage = label }

async function check(session, english) {
  const language = english ? 'en' : 'zh-CN'
  const kind = english ? 'instrument_zip' : 'reads_pack'
  const { ctx, base, api, externalRequests } = await connect(
    session, { GENOMEDOCK_MINIMAP2: required('MINIMAP2') }, step, language, undefined, { firstRun: true },
  )
  step('initial offline installation')
  const setup = await api('/onboarding')
  assert.equal(setup.completed, false)
  assert.equal(setup.engines.minimap2.version, '2.31-r1302')
  assert.equal(setup.engines.samtools.ok, true)
  const usage = await api('/usage-stats')
  const shots = process.env.GD_QA_SHOTS && resolve(process.env.GD_QA_SHOTS)
  if (shots) mkdirSync(shots, { recursive: true })
  const page = await ctx.newPage()
  page.setDefaultTimeout(15000)
  let errors = 0, writes = 0, submissions = 0
  page.on('pageerror', () => errors++)
  const endpoint = base + '/api/v1/onboarding'
  page.on('request', (req) => {
    if (req.method() === 'GET') return
    // The opened FASTQ form reads both local file lists by private POST.
    if (req.method() === 'POST' && req.url() === base + '/api/v1/files/search' && submissions === 1) return
    writes++
    if (req.method() === 'POST' && req.url() === endpoint && req.postDataJSON().usage_stats_enabled === false)
      submissions++
  })
  // Leave the initial route guard intact. Fail the view's first GET only.
  if (english) {
    let reads = 0
    await page.route(endpoint, (route) => {
      if (route.request().method() === 'GET' && ++reads === 2)
        return route.fulfill({ status: 503, contentType: 'application/json', body: '{}' })
      return route.continue()
    })
  }
  const card = page.locator('.box')
  const next = card.locator('.actions .primary')
  const heading = card.locator('h2')
  const fit = async (width) => {
    await page.setViewportSize({ width, height: width < 540 ? 680 : 940 })
    assert(await card.evaluate(async (el) => {
      await document.fonts.ready
      await new Promise((ok) => requestAnimationFrame(() => requestAnimationFrame(ok)))
      return document.documentElement.scrollWidth <= innerWidth + 1 &&
        [el, ...el.querySelectorAll('h1, h2, h3, dd, .eng, .archive, .actions, .target, .card')].every(
          (row) => row.scrollWidth <= row.clientWidth + 1,
        )
    }))
  }
  const picture = async (label) => {
    if (!shots) return
    // Keyboard navigation and focus were asserted in go(). Show the
    // ordinary pointer view in the preview without altering any styles.
    await card.locator('.cover').click()
    assert.equal(await page.locator('.toasts .notice, .box dl, .box .ct, .box [role=alert], .shell').count(), 0)
    const text = await card.innerText()
    for (const value of [
      basename(session.root), setup.data_dir, setup.public_dir, usage.address, usage.public_key,
      setup.volume_total && String(setup.volume_total), setup.volume_available && String(setup.volume_available),
    ]) if (value) assert(!text.includes(value))
    assert(!/[a-f\d]{32}|[KMGT]iB\b|[a-z]:[\\/]|https?:\/\//i.test(text))
    assert.equal(await card.locator('.archive, .target').count(), 1)
    for (const version of await card.locator('.eng .muted').allTextContents())
      assert(/^(?:—|[0-9][0-9a-z.+_-]{0,24})$/i.test(version))
    writeFileSync(join(shots, 'first-' + label + '.png'), await capture(card), { flag: 'wx' })
  }
  const go = async (button, expected) => {
    await button.press('Enter')
    await page.waitForFunction((value) =>
      document.activeElement === document.querySelector('.box h2') &&
      document.activeElement.textContent.includes(value + ' / 4'), expected)
  }
  step('first-run guard and keyboard navigation')
  await page.setViewportSize({ width: 320, height: 680 })
  await page.goto(base + '/', { waitUntil: 'domcontentloaded' })
  await page.waitForURL(base + '/welcome', { waitUntil: 'commit' })
  if (english) {
    step('retry after local check failed')
    const retry = card.locator('[role=alert] button')
    await retry.waitFor()
    assert(await next.isDisabled())
    await fit(320)
    await retry.press('Enter')
  }
  await card.locator('.actions .primary:enabled').waitFor()
  await fit(320)
  step('folder and engine checks')
  await go(next, 2)
  await fit(320)
  await go(next, 3)
  assert.equal(await card.locator('.eng').count(), 6)
  assert((await card.locator('.engines').innerText()).includes('2.31-r1302'))
  const guide = await card.locator('.archive').innerText()
  assert(guide.includes('ZIP') && guide.includes('FASTA'))
  assert(guide.includes(english ? 'CRAM tools are ready' : 'CRAM 工具已就绪'))
  await fit(320)
  await fit(english ? 390 : 1280)
  await picture(english ? 'tools-en-mobile' : 'tools-zh')
  step('offline privacy and destination selection')
  await go(next, 4)
  assert((await heading.innerText()).includes(english ? 'Anonymous' : '匿名'))
  assert.equal(await card.locator('input[type=checkbox]').count(), 1)
  assert(await card.locator('input[type=checkbox]').isChecked())
  assert((await card.innerText()).includes(english ? 'NKN statistics are off' : 'NKN 统计已关闭'))
  const select = card.locator('.target select')
  assert.equal(await select.inputValue(), 'home')
  await fit(320)
  await select.press(english ? 'End' : 'ArrowDown')
  assert.equal(await select.inputValue(), kind)
  await go(card.locator('.actions .btn:not(.primary)'), 3)
  await go(next, 4)
  assert.equal(await select.inputValue(), kind)
  await fit(320)
  await fit(english ? 1280 : 390)
  await picture(english ? 'offline-en' : 'offline-zh-mobile')
  assert.equal(writes, 0)
  assert.equal((await api('/onboarding')).completed, false)
  step('single offline setup submission and selected destination')
  await next.press('Enter')
  await page.waitForURL(base + '/convert?kind=' + kind, { waitUntil: 'commit' })
  await page.locator(english ? 'section.instrument #instrument-source' : 'fieldset.packing .read-files').waitFor()
  assert.equal(submissions, 1)
  assert.equal(writes, 1)
  assert.equal((await api('/onboarding')).completed, true)
  const after = await api('/usage-stats')
  assert.equal(after.offline, true)
  assert.equal(after.enabled, false)
  assert.equal(after.last_signed_at, null)
  assert.equal(errors, 0)
  assert.equal(externalRequests(), 0)
  await page.close()
  console.log('PASS ' + language + ' first run, 320 px, keyboard back, offline and ' + kind)
}

await run('first-archive', async () => {
  await check(workspace(), false)
  await check(await freshWorkspace(), true)
}, () => stage)
