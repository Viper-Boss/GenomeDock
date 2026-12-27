// SPDX-License-Identifier: AGPL-3.0-only
// A long list with just one measured file. Keep originals and downloads in
// disposable workspaces. Only the numbered, checked preview may be captured.
import assert from 'node:assert/strict'
import { basename, join, resolve } from 'node:path'
import { copyFileSync, writeFileSync, mkdirSync } from 'node:fs'
import { capture } from './archive-checks.mjs'
import { connect, freshWorkspace, run, workspace, digest } from './local-session.mjs'
import { fixtures } from './read-fixtures.mjs'

let stage = 'launch'
const shots = process.env.GD_QA_SHOTS ? resolve(process.env.GD_QA_SHOTS) : null
async function review(session, language) {
  const { pub, root } = session
  const step = (s) => (stage = language + ' ' + s)
  const { ctx, api, base, externalRequests } = await connect(session, {}, step, language)
  await api('/settings/general', { language, theme: 'system' }, 'PUT')
  step('private workspace with 18 synthetic files')
  const { groups } = fixtures(pub)
  const input = groups.find((g) => g.paired).inputs[0].path
  const hash = digest(input)
  const paths = Array.from({ length: 18 }, (_, i) => join(pub, 'QA-canary-' + i + '.fq.gz'))
  for (const p of paths) copyFileSync(input, p)
  const { registered } = await api('/files/register', { paths })
  assert.equal(registered.length, 18)
  const page = await ctx.newPage()
  page.setDefaultTimeout(12000)
  await page.emulateMedia({ colorScheme: 'dark' })
  await page.setViewportSize({ width: 320, height: 850 })
  await page.goto(base + '/personal', { waitUntil: 'domcontentloaded' })
  const panel = page.locator('.delivery')
  const btn = (s) => panel.locator('[data-test=delivery-' + s + ']')
  const boxes = panel.locator('.choice input')
  await boxes.nth(17).waitFor()
  for (let i = 17; i >= 0; i--) await boxes.nth(i).check()
  await panel.locator('.scope .primary').click()
  await panel.locator('#delivery-file-18').waitFor()
  step('compare the first file only')
  const id = await boxes.first().inputValue()
  const f = registered.find((f) => f.id === id)
  await panel.locator('.manifest summary').click()
  await panel.locator('.manifest textarea').fill(hash + '  ' + f.display_name)
  await panel.locator('[data-test=delivery-summary][data-ready="1"]').waitFor()
  await btn('review').click()
  await btn('confirm').check()
  await btn('start').click()
  await panel.locator('[data-test=delivery-summary][data-matched="1"]').waitFor()
  await btn('refreshing').waitFor({ state: 'hidden' })
  await panel.locator('.manifest summary').click()
  await btn('report').click()
  const preview = btn('report-preview')
  await preview.waitFor()
  const jobs = await api('/jobs?group=all')
  assert.equal(jobs.total, 1)
  const privateWords = [
    basename(root),
    ...registered.map((f) => f.id.slice(0, 8)),
    jobs.items[0].id.slice(0, 8),
  ]
  const anonymous = (value) => {
    assert(!/QA-canary|[a-f0-9]{64}|\.fq|\/api\/v1\//i.test(value))
    // Distinguish drive letters from the namespace in the inline SVG icons.
    assert(!/\b[a-z]:[\\/]|\\\\|\/(?:home|tmp|users|var)\//i.test(value))
    assert(privateWords.every((word) => !value.toLowerCase().includes(word.toLowerCase())))
  }
  const numbers = () => btn('report-jump').evaluateAll((nodes) => nodes.map((b) => Number(b.dataset.number)))
  step('focus, keyboard pagination, filtered state')
  let requests = 0
  const count = () => requests++
  page.on('request', count)
  assert.equal((await numbers()).length, 8)
  await btn('report-next').press('Enter')
  assert.deepEqual(await numbers(), [9, 10, 11, 12, 13, 14, 15, 16])
  assert(
    await btn('report-jump')
      .first()
      .evaluate((b) => b === document.activeElement),
  )
  await btn('report-filter-review').click()
  assert.deepEqual(await numbers(), [2, 3, 4, 5, 6, 7, 8, 9])
  await btn('report-next').click()
  await btn('report-next').click()
  assert.deepEqual(await numbers(), [18])
  assert(await btn('report-next').isDisabled())
  await btn('report-jump').press('Enter')
  const target = panel.locator('#delivery-file-18')
  await target.and(page.locator(':focus')).waitFor()
  await page.keyboard.press('Tab')
  assert(await btn('return').evaluate((b) => b === document.activeElement))
  await page.keyboard.press('Enter')
  await btn('report-jump').and(page.locator(':focus')).waitFor()
  assert.deepEqual(await numbers(), [18])
  assert(!(await panel.locator('details.manifest').evaluate((d) => d.open)))
  for (const width of [320, 375, 600, 768, 1280]) {
    step('narrow dark preview ' + width)
    await page.setViewportSize({ width, height: 850 })
    const fit = await preview.evaluate((node) =>
      [
        document.documentElement,
        node,
        ...node.querySelectorAll('button,li,.filters,.pager,.scope,.privacy,.row'),
      ].every((e) => e.scrollWidth <= e.clientWidth + 1),
    )
    assert(fit)
    const reviewCount = btn('report-filter-review').locator('span')
    assert.equal(await reviewCount.innerText(), '17')
    assert(
      await reviewCount.evaluate((el) => {
        const range = document.createRange()
        range.selectNodeContents(el)
        return range.getClientRects().length === 1 && el.scrollWidth <= el.clientWidth + 1
      }),
    )
    step('check preview markup and visible text ' + width)
    anonymous(await preview.innerHTML())
    anonymous(await preview.innerText())
    if (shots && width === 320) {
      step('capture numbered preview')
      mkdirSync(shots, { recursive: true })
      writeFileSync(join(shots, 'delivery-page-' + language + '-320-dark.png'), await capture(preview), {
        flag: 'wx',
      })
    }
  }
  page.off('request', count)
  step('navigation must be local')
  assert.equal(requests, 0)
  step('filtered page 3 saves one full list')
  const [file] = await Promise.all([page.waitForEvent('download'), btn('report-confirm').click()])
  const chunks = []
  for await (const b of await file.createReadStream()) chunks.push(b)
  const html = Buffer.concat(chunks).toString('utf8')
  await file.delete()
  assert.equal(file.suggestedFilename(), 'GenomeDock-Delivery.html')
  anonymous(html)
  assert(!/<script|<iframe|https?:|@import|url\s*\(|\s(?:href|src|on\w+)\s*=/i.test(html))
  const full = await page.evaluate(
    (h) =>
      Array.from(
        new DOMParser().parseFromString(h, 'text/html').querySelectorAll('tbody th'),
        (e) => e.textContent,
      ),
    html,
  )
  assert.deepEqual(
    full,
    paths.map((_, index) => '#' + (index + 1)),
  )
  step('local page, one task and unchanged inputs')
  assert.equal(page.url(), base + '/personal')
  assert.equal((await api('/jobs?group=all')).total, 1)
  assert(paths.every((p) => digest(p) === hash))
  assert.equal(externalRequests(), 0)
  console.log(
    'PASS ' +
      language +
      ' 18 files, keyboard return from page 3, 5 dark widths, no requests or changes, full HTML',
  )
}
await run(
  'delivery-pagination',
  async () => {
    await review(workspace(), 'zh-CN')
    await review(await freshWorkspace(), 'en')
  },
  () => stage,
)
