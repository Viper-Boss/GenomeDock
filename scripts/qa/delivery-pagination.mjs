// SPDX-License-Identifier: AGPL-3.0-only
// A long list with just one measured file. Keep originals and downloads in
// disposable workspaces. Only anonymous, checked subpanels may be captured.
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
  step('register 18 temporary inputs')
  const { registered } = await api('/files/register', { paths })
  assert.equal(registered.length, 18)
  step('load narrow dark personal workspace')
  const page = await ctx.newPage()
  page.setDefaultTimeout(12000)
  await page.emulateMedia({ colorScheme: 'dark' })
  await page.setViewportSize({ width: 320, height: 850 })
  await page.goto(base + '/personal', { waitUntil: 'domcontentloaded' })
  const panel = page.locator('.delivery')
  const btn = (s) => panel.locator('[data-test=delivery-' + s + ']')
  const boxes = panel.locator('.choice input')
  step('wait for 18 selectable records')
  await boxes.nth(17).waitFor()
  for (let i = 17; i >= 0; i--) {
    step('select record ' + (i + 1))
    await boxes.nth(i).check()
  }
  step('inspect the 18 selected records')
  assert.equal(await panel.locator('.choice input:checked').count(), 18)
  await panel.locator('.scope .primary').click()
  await panel.locator('#delivery-file-18').waitFor()
  step('compare the first file only')
  const id = await boxes.first().inputValue()
  const f = registered.find((f) => f.id === id)
  const second = await boxes.nth(1).inputValue()
  const repeated = hash + '  ' + registered.find((file) => file.id === second).display_name
  await panel.locator('.manifest summary').click()
  await panel
    .locator('.manifest textarea')
    .fill(
      [
        hash + '  ' + f.display_name,
        repeated,
        hash + '  ../QA-canary',
        '',
        '',
        '',
        repeated,
        ...Array(8).fill('QA-canary'),
      ].join('\n'),
    )
  await panel.locator('[data-test=delivery-summary][data-ready="1"]').waitFor()
  await btn('review').click()
  await btn('confirm').check()
  await btn('start').click()
  await panel.locator('[data-test=delivery-summary][data-matched="1"]').waitFor()
  await btn('refreshing').waitFor({ state: 'hidden' })
  await btn('issue-reason').selectOption('duplicate')
  await btn('issue-line').fill('7')
  await btn('issue-line').press('Enter')
  const issues = btn('issues')
  const hit = issues.locator('[aria-current="true"]')
  await hit.and(page.locator(':focus')).waitFor()
  assert.equal(await hit.getAttribute('data-line'), '7')
  assert.equal(await btn('issue').count(), 2)
  assert.equal(await hit.locator('button').getAttribute('data-number'), '2')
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
  step('compare pending files on page three without closing the report')
  await panel.locator('.manifest summary').click()
  assert.equal(await btn('issue-reason').inputValue(), 'duplicate')
  assert.equal(await hit.getAttribute('data-line'), '7')
  await btn('compare-start').press('Enter')
  const comparison = btn('comparison')
  await comparison.and(page.locator(':focus')).waitFor()
  assert.equal(await btn('compare-open').locator('span').innerText(), '17')
  assert.equal(await btn('compare-stable').locator('span').innerText(), '1')
  assert.deepEqual((await btn('compare-issues').innerText()).match(/\d+/g), ['11', '11'])
  for (const n of ['10', '18']) {
    await btn('compare-next').press('Enter')
    const first = btn('compare-jump').first()
    await first.and(page.locator(':focus')).waitFor()
    assert.equal(await first.getAttribute('data-number'), n)
  }
  assert(await btn('compare-next').isDisabled())
  await btn('compare-jump').press('Enter')
  await target.and(page.locator(':focus')).waitFor()
  await page.keyboard.press('Tab')
  await btn('return').and(page.locator(':focus')).press('Enter')
  await btn('compare-jump').and(page.locator(':focus')).waitFor()
  assert.equal(await btn('compare-jump').getAttribute('data-number'), '18')
  assert.deepEqual(await numbers(), [18])
  assert.equal(await btn('issue-reason').inputValue(), 'duplicate')
  assert.equal(await hit.getAttribute('data-line'), '7')
  anonymous(await comparison.innerHTML())
  anonymous(await comparison.innerText())
  step('three independent views across five dark layouts')
  anonymous(await issues.innerHTML())
  anonymous(await issues.innerText())
  for (const width of [320, 375, 600, 768, 1280]) {
    await page.setViewportSize({ width, height: 850 })
    assert(
      await comparison.evaluate((node) =>
        [node, ...node.querySelectorAll('button,li,.filters,.pager,.pair,.side')].every(
          (el) => el.scrollWidth <= el.clientWidth + 1,
        ),
      ),
    )
    assert(
      await issues.evaluate((node) =>
        [
          document.documentElement,
          node,
          ...node.querySelectorAll('button,li,select,label,.count,.line,.selected'),
        ].every((el) => el.scrollWidth <= el.clientWidth + 1),
      ),
    )
    if (shots && width === 320) {
      mkdirSync(shots, { recursive: true })
      assert.equal(await issues.locator('textarea').count(), 0)
      assert.equal(await btn('issue-line').inputValue(), '7')
      writeFileSync(join(shots, 'delivery-reason-' + language + '-320-dark.png'), await capture(issues), {
        flag: 'wx',
      })
    }
  }
  await btn('compare-prev').press('Enter')
  assert.equal(await btn('compare-jump').first().getAttribute('data-number'), '10')
  await btn('compare-stable').press('Enter')
  assert.equal(await btn('compare-jump').getAttribute('data-number'), '1')
  await panel.locator('.manifest summary').click()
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
  assert(!/更正前后对照|新增一致|Compare results|New list matches/i.test(html))
  assert(!/<script|<iframe|https?:|@import|url\s*\(|\s(?:href|src|on\w+)\s*=/i.test(html))
  const { full, flagged } = await page.evaluate((h) => {
    const doc = new DOMParser().parseFromString(h, 'text/html')
    return {
      full: Array.from(doc.querySelectorAll('tbody th'), (e) => e.textContent),
      flagged: Array.from(doc.querySelectorAll('table ~ p'), (e) => e.textContent.match(/\d+/g).map(Number)),
    }
  }, html)
  // The open file preview showed just #18. The issue filter showed only
  // duplicate lines 2 and 7. Both other reasons and all pages must survive.
  assert.deepEqual(flagged, [[2, 7], [3], [8, 9, 10, 11, 12, 13, 14, 15]])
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
      ' 18 files and 11 issue lines, independent comparison and preview on page 3, 5 dark widths, no requests or changes, full HTML',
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
