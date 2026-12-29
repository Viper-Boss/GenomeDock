// SPDX-License-Identifier: AGPL-3.0-only
import assert from 'node:assert/strict'
import { readFileSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { gzipSync } from 'node:zlib'
import { connect, digest, run, workspace } from './local-session.mjs'

let stage = 'setup'
const step = (name) => (stage = name)
await run('offline chip review', async () => {
  const session = workspace()
  const { ctx, base, api, externalRequests } = await connect(session, {}, step, 'zh-CN')
  const a = join(session.pub, 'synthetic-a.txt')
  const b = join(session.pub, 'synthetic-b.txt.gz')
  const rows = process.env.GD_QA_LARGE_CHIP === '1' ? 660000 : 2200
  const text = '# human assembly build 37, GRCh37\n# plus strand\n# rsid\tchromosome\tposition\tgenotype\n'
  const make = (calls) => text + Array.from({ length: rows }, (_, i) =>
    ['rs' + (i + 1), i % 22 + 1, i + 100, calls[i % calls.length]].join('\t')).join('\n') + '\n'
  writeFileSync(a, make(['AA', 'AC']) + 'rs12913832\t15\t28365618\tAG\n')
  writeFileSync(b, gzipSync(make(['CC', 'AC', 'AC', '--'])))
  const before = [a, b].map(digest)
  step('authorization and roots')
  const outside = join(session.root, 'outside.txt')
  writeFileSync(outside, text)
  for (const [path, consent] of [[a, false], [outside, true]]) {
    await api('/kinship/chip/preview', {
      chip: { path, format: 'wegene', assembly: 'GRCh37', forward: true, measured: true },
      minor: 'none', consent, research_only: true,
    }, 'POST', true)
  }
  const page = await ctx.newPage()
  page.setDefaultTimeout(rows > 2200 ? 120000 : 12000)
  step('open chip workspace')
  await page.goto(base + '/kinship', { waitUntil: 'domcontentloaded' })
  await page.click('#kin-mode-chip')
  await page.selectOption('#chip-pair', 'chip')
  for (const [prefix, path, format] of [['#chip-a-', a, 'wegene'], ['#chip-b-', b, '23andme']]) {
    step('select ' + format)
    await page.selectOption(prefix + 'format', format)
    await page.click(prefix + 'pick')
    await page.fill('#picker-path', path)
    await page.press('#picker-path', 'Enter')
    await page.locator('#picker-path').waitFor({ state: 'hidden' })
    await page.selectOption(prefix + 'assembly', 'GRCh37')
    await page.check(prefix + 'forward')
    await page.check(prefix + 'measured')
  }
  step('guardian and preview')
  for (const name of ['consent-a', 'consent-b', 'distinct', 'purpose', 'child'])
    await page.check('#chip-' + name)
  assert(await page.isDisabled('#chip-preview'))
  await page.check('#chip-guardian')
  await page.click('#chip-preview')
  await page.locator('#chip-checked').waitFor()
  step('optional markers')
  await page.click('#chip-markers')
  await page.locator('.chip-markers summary').filter({ hasText: 'A/G' }).first().waitFor()
  await page.click('#chip-markers')
  assert.equal(await page.locator('.chip-markers details').count(), 0)
  step('shared sites')
  const pending = page.waitForResponse(r => r.url().endsWith('/kinship/chip/compare'))
  await page.click('#chip-run')
  const response = await pending
  assert.equal(response.status(), 200)
  assert.match(response.headers()['cache-control'], /no-store/)
  const data = await response.json()
  assert.deepEqual([data.comparable, data.ibs0, data.ibs1, data.ibs2], [3, 1, 1, 1].map(n => n * rows / 4))
  assert(!/synthetic|rs12913832|token|genotype/.test(JSON.stringify(data)))
  await page.locator('#chip-report').waitFor()
  step('local report')
  const pendingPdf = page.waitForEvent('download')
  await page.click('#chip-pdf')
  const download = await pendingPdf
  assert.equal(download.suggestedFilename(), 'GenomeDock-Chip-IBS.pdf')
  const bytes = readFileSync(await download.path())
  assert.equal(bytes.subarray(0, 4).toString(), '%PDF')
  assert(!/synthetic|rs12913832|28365618/.test(bytes.toString('latin1')))
  step('clear and originals')
  await page.click('#kin-clear')
  await page.locator('#chip-report').waitFor({ state: 'hidden' })
  assert.equal(await page.locator('#chip-checked').count(), 0)
  assert.deepEqual([a, b].map(digest), before)
  assert.equal(externalRequests(), 0)
  console.log('PASS offline chip review (' + rows + ' synthetic rows per table plus one marker)')
}, () => stage)
