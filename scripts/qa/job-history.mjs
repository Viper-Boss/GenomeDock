// SPDX-License-Identifier: AGPL-3.0-only
// Optional end-to-end pagination case. All jobs are created through the local API.
import assert from 'node:assert/strict'
import { mkdirSync, writeFileSync } from 'node:fs'
import { basename, join, resolve } from 'node:path'
import { connect, digest, run, workspace } from './local-session.mjs'

let stage = 'environment'
const step = (label) => {
  stage = label
}
async function main() {
  const session = workspace()
  const { pub, root } = session
  const { api, ctx, completed, base, externalRequests } = await connect(session, {}, step, 'zh-CN')
  const shots = process.env.GD_QA_SHOTS ? resolve(process.env.GD_QA_SHOTS) : null
  if (shots) mkdirSync(shots, { recursive: true })
  const source = join(pub, 'History-Input')
  const dest = join(pub, 'History-Output')
  mkdirSync(source)
  mkdirSync(dest)
  const input = join(source, 'Synthetic.bcl')
  writeFileSync(input, Buffer.alloc(128, 42))
  const original = digest(input)
  step('archive baseline')
  const { fingerprint } = await api('/instrument/preview', { directory: source })
  const pack = await api('/jobs', {
    kind: 'instrument_zip',
    instrument: { directory: source, fingerprint, confirmed: true },
    output_dir: dest,
  })
  const task = await completed(pack.id)
  const archive = join(dest, 'instrument.zip')
  const hash = digest(archive)
  assert.equal(task.result.sha256, hash)
  const ids = [task.id]
  step('102 independent archive checks')
  for (let batch = 0; batch < 17; batch++) {
    const group = await Promise.all(
      Array.from({ length: 6 }, (_, i) =>
        api('/jobs', {
          kind: 'pack_verify',
          verification: { source_job_id: task.id, copy_path: null },
          client_request_id: 'history-' + batch + '-' + i,
        }),
      ),
    )
    for (const { id } of group) {
      ids.push(id)
      const verified = await completed(id)
      assert(verified.result.verified)
    }
  }
  step('non-archive task')
  const file = join(pub, 'Synthetic.fastq')
  writeFileSync(file, '@demo\nACGT\n+\nIIII\n')
  const [entry] = (await api('/files/register', { paths: [file] })).registered
  await completed((await api('/jobs', { kind: 'sha256', file_id: entry.id })).id)
  step('six pages in creation order')
  const expected = []
  for (let i = 1; i <= 6; i++) {
    const { items, total } = await api('/jobs?group=archive&page=' + i + '&page_size=20')
    assert.equal(total, 103)
    assert.equal(items.length, i === 6 ? 3 : 20)
    for (const item of items) {
      assert(['instrument_zip', 'pack_verify'].includes(item.kind))
      expected.push(item.id)
    }
  }
  assert.equal(expected[102], task.id)
  assert.deepEqual(new Set(expected), new Set(ids))
  assert.equal(
    (await api('/jobs?group=all&page_size=100')).items.some((j) => j.id === task.id),
    false,
  )
  console.log('PASS 103 real archive jobs over 6 pages without duplicate or missing IDs')
  const page = await ctx.newPage()
  page.setDefaultTimeout(15000)
  const get = (selector) => page.locator(selector)
  const hidden = [
    basename(root),
    basename(source),
    basename(dest),
    basename(input),
    basename(archive),
    hash,
    fingerprint,
  ]
  const sensitive = (text) => hidden.some((name) => text.includes(name))
  let errors = 0
  page.on('pageerror', () => errors++)
  page.on('request', (r) => {
    if (sensitive(decodeURI(r.url())) || r.url().endsWith('/archive-path')) errors++
  })
  const screenshot = async (label) => {
    await get('aside.monitor').waitFor({ state: 'hidden' })
    assert(!sensitive(await get('.split').innerText()))
    assert(
      await get('.history').evaluate(
        (el) =>
          el.scrollWidth <= el.clientWidth + 1 && document.documentElement.scrollWidth <= innerWidth + 1,
      ),
    )
    if (shots) {
      // Limit screenshots to the task workspace, excluding disk and account details.
      const area = await get('.filters').boundingBox()
      assert(area)
      const { width, height } = page.viewportSize()
      const x = Math.max(0, area.x - 4),
        y = Math.max(60, area.y - 4)
      const clip = { x, y, width: Math.min(width - x, area.width + 8), height: height - y }
      writeFileSync(join(shots, label + '.png'), await page.screenshot({ animations: 'disabled', clip }), {
        flag: 'wx',
      })
    }
  }
  step('linked job older than the most recent hundred')
  await page.setViewportSize({ width: 1380, height: 960 })
  await page.goto(base + '/jobs?id=' + task.id, { waitUntil: 'domcontentloaded' })
  await get('#read-pack-result').waitFor()
  await get('.task-title').first().waitFor()
  assert.equal(await get('.task-title[aria-current=true]').count(), 0)
  await get('#jobs-refresh').click()
  await get('#read-pack-result').waitFor()
  await page.waitForURL(base + '/jobs?id=' + task.id)
  step('filtered history and keyboard paging')
  await get('[data-group=archive]').click()
  const verifyPage = async (n) => {
    const begin = (n - 1) * 20
    const pageIds = expected.slice(begin, begin + 20)
    await page.waitForURL(base + '/jobs?id=' + pageIds[0])
    assert.deepEqual(
      await get('.history .short-id').allTextContents(),
      pageIds.map((id) => '#' + id.slice(0, 8)),
    )
    assert((await get('.pager').innerText()).includes(n + ' / 6'))
  }
  await verifyPage(1)
  for (let n = 2; n <= 6; n++) {
    await get('#jobs-next').press('Enter')
    await verifyPage(n)
  }
  assert(await get('#jobs-next').isDisabled())
  await get('#pack-verified').waitFor()
  await screenshot('history-check')
  step('open original without losing the archive page')
  await get('#pack-verified button').click()
  await get('#read-pack-result').waitFor()
  await page.waitForURL(base + '/jobs?id=' + task.id)
  assert((await get('.pager').innerText()).includes('6 / 6'))
  assert.equal(await get('[data-group=archive]').getAttribute('aria-pressed'), 'true')
  await screenshot('history-original')
  step('mobile view and return to history')
  await page.setViewportSize({ width: 390, height: 844 })
  await get('.task-title').first().press('Enter')
  await get('#pack-verified').waitFor()
  await get('.detail .mobile').click()
  await screenshot('history-mobile')
  await get('#jobs-prev').click()
  await verifyPage(5)
  assert.equal(errors, 0)
  assert.equal(externalRequests(), 0)
  assert.equal(digest(archive), hash)
  assert.equal(digest(input), original)
  console.log('PASS direct link, refresh, keyboard paging, original job, mobile layout and unchanged files')
}
await run('job-history', main, () => stage)
