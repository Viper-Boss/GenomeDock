// SPDX-License-Identifier: AGPL-3.0-only
import assert from 'node:assert/strict'
import { readFile } from 'node:fs/promises'
import { connect, run, workspace } from './local-session.mjs'

let stage = 'setup'
const step = (value) => (stage = value)
await run('local tools', async () => {
  const session = workspace()
  const { base, ctx, api, externalRequests } = await connect(session, {}, step)
  const page = await ctx.newPage()
  page.setDefaultTimeout(10000)
  const by = (key) => page.locator('[data-test="' + key + '"]')
  step('pinned public catalog')
  const catalog = await api('/references/catalog')
  const pinned = catalog.filter((row) => row.has_torrent)
  assert(pinned.length >= 4)
  for (const row of pinned) {
    assert.equal(row.checksum.algo, 'sha256')
    assert.match(row.checksum.value, /^[a-f0-9]{64}$/)
    assert.equal(row.bt.trackers.length, 0)
  }
  assert.equal((await api('/settings/downloads')).prefer_bt, false)
  assert.equal((await api('/downloads/upload-quota/today')).bt_blocked, false)
  for (const width of [1280, 320]) {
    step('offline diagnostics ' + width)
    await page.setViewportSize({ width, height: 900 })
    await page.goto(base + '/settings?tab=diagnostics', { waitUntil: 'domcontentloaded' })
    const preview = by('diagnostics-preview')
    await preview.waitFor()
    const minimal = JSON.parse(await preview.textContent())
    assert.equal(minimal.offline_mode, true)
    assert.equal(minimal.engines, undefined)
    assert.equal(minimal.mode, 'server')
    await by('diagnostics-check').check()
    await by('diagnostics-engines').check()
    assert(await by('diagnostics-save').isDisabled())
    const extended = await preview.textContent()
    assert.equal(JSON.parse(extended).engines.length, 6)
    assert(!extended.includes(session.root) && !extended.includes('127.0.0.1'))
    await by('diagnostics-check').check()
    const saving = page.waitForEvent('download')
    await by('diagnostics-save').click()
    const file = await saving
    assert.equal(file.suggestedFilename(), 'GenomeDock-Diagnostics.json')
    assert.equal(await readFile(await file.path(), 'utf8'), extended)
    await file.delete()
    step('offline catalog ' + width)
    await page.goto(base + '/references', { waitUntil: 'domcontentloaded' })
    await by('reference-download').first().waitFor()
    assert.equal(await by('reference-download').count(), catalog.length)
    assert.equal(await by('reference-download').first().isDisabled(), true)
    assert(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth))
  }
  step('local simulation of consent only')
  // Service stays offline. Intercept settings, online indicator and all
  // submissions inside this temporary page. No public download or seeding.
  const usage = await api('/usage-stats')
  const opts = await api('/settings/downloads')
  const submissions = []
  await page.route('**/api/v1/usage-stats', r => r.fulfill({ json: { ...usage, offline: false } }))
  await page.route('**/api/v1/settings/downloads', r => r.fulfill({ json: { ...opts, prefer_bt: true } }))
  await page.route('**/api/v1/references/download', r => {
    submissions.push(r.request().postDataJSON())
    return r.fulfill({ json: {} })
  })
  for (const allow of [false, true]) {
    step('single download choice ' + allow)
    await page.goto(base + '/references', { waitUntil: 'domcontentloaded' })
    const button = page.locator('article.res').filter({ hasText: pinned[0].name }).first().locator('[data-test=reference-download]')
    await button.waitFor()
    assert.equal(await page.locator('[data-test=reference-download]:disabled').count(), catalog.filter(row => !row.checksum).length)
    await button.click()
    await by('reference-bt').check()
    await by('reference-dismiss').click()
    assert.equal(submissions.length, Number(allow))
    await button.click()
    await by('reference-bt').waitFor()
    assert(!(await by('reference-bt').isChecked()))
    if (allow) await by('reference-bt').check()
    const posted = page.waitForRequest('**/api/v1/references/download')
    await by('reference-confirm').click()
    await posted
    await page.waitForURL('**/downloads')
    assert.equal(submissions.length, Number(allow) + 1)
    const last = submissions.at(-1)
    assert.equal(last.resource_id, pinned[0].id)
    assert.equal(last.allow_reference_bt, allow)
    assert.equal(last.force_http, !allow)
  }
  assert((await api('/usage-stats')).offline)
  assert.equal(externalRequests(), 0)
  console.log('PASS local diagnostics, pinned catalog, offline controls and isolated BT consent')
}, () => stage)
