// SPDX-License-Identifier: AGPL-3.0-only
// Real shared-cookie session. No user account, stored credentials or screenshots.
import assert from 'node:assert/strict'
import { randomBytes } from 'node:crypto'
import { writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { setTimeout as sleep } from 'node:timers/promises'
import { connect, run, workspace } from './local-session.mjs'

let stage = 'environment'
const step = (label) => {
  stage = label
}
const password = () => randomBytes(24).toString('hex')

async function main() {
  const session = workspace()
  const secret = password()
  const { ctx, api, base, externalRequests } = await connect(session, {}, step, 'en', secret)
  const first = await ctx.newPage()
  const second = await ctx.newPage()
  const tabs = [first, second]
  const eventsURL = base + '/api/v1/events'
  const loginURL = base + '/login'
  const marker = 'Demo-private.vcf'
  const fixture = join(session.pub, marker)
  writeFileSync(
    fixture,
    '##fileformat=VCFv4.2\n#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\nchrDemo\t1\t.\tA\tG\t.\tPASS\t.\n',
  )
  let errors = 0
  const attempts = [0, 0],
    unauthorized = [0, 0]
  for (const [i, page] of tabs.entries()) {
    page.setDefaultTimeout(12000)
    page.on('pageerror', () => errors++)
    page.on('request', (req) => {
      if (req.url() === eventsURL) attempts[i]++
    })
    page.on('response', (res) => {
      if (res.status() === 401) unauthorized[i]++
    })
  }
  const ready = async (page, path) => {
    await Promise.all([
      page.waitForResponse((r) => r.url() === eventsURL && r.status() === 200),
      page.goto(base + path, { waitUntil: 'domcontentloaded' }),
    ])
    await page.locator('.topbar .user button').waitFor()
  }
  const fileVisible = (page) => page.locator('tbody').getByText(marker, { exact: true }).first().waitFor()
  step('first session and visible synthetic file')
  const files = await api('/files/register', { paths: [fixture] })
  assert.equal(files.registered.length, 1)
  await ready(first, '/files')
  await fileVisible(first)
  step('same session in another tab')
  await ready(second, '/settings?tab=account')
  const accountURL = second.url()
  assert.equal((await api('/account/sessions')).length, 1)
  step('wrong current password rejected without session loss')
  const inputs = second.locator('section input[type=password]')
  const replacement = password()
  await inputs.nth(0).fill(password())
  await inputs.nth(1).fill(replacement)
  await inputs.nth(2).fill(replacement)
  const [bad] = await Promise.all([
    second.waitForResponse(base + '/api/v1/account/password'),
    second.locator('section.narrow .btn.primary').click(),
  ])
  assert.equal(bad.status(), 403)
  await second.locator('section.narrow .notice.err').waitFor()
  assert.equal(second.url(), accountURL)
  assert.equal((await api('/auth/status')).authenticated, true)
  assert.equal((await api('/account/sessions')).length, 1)
  assert.equal(first.url(), base + '/files')
  assert.deepEqual(unauthorized, [0, 0])
  console.log('PASS wrong current password leaves both tabs signed in')
  // Show real error toasts before logout. The active tab's toast must be
  // cleared immediately rather than disappearing via its expiry timer.
  step('create live error notices')
  await second.locator('#workspace-nav a[href="/files"]').click()
  await fileVisible(second)
  for (const page of tabs) {
    await page.locator('.page-head button.primary').click()
    await page.locator('#picker-path').fill(join(session.pub, 'missing.vcf'))
    await page.locator('.modal .mf .primary').click()
    await page.locator('.toasts .notice.err').first().waitFor()
  }
  step('logout in active tab')
  await second.bringToFront()
  const baseline = attempts.slice()
  const started = Date.now()
  const [logout] = await Promise.all([
    second.waitForResponse(base + '/api/v1/auth/logout'),
    second.locator('.topbar .user button').click(),
  ])
  assert.equal(logout.status(), 200)
  const signedOut = async (page, timeout) => {
    await page.locator('form #password').waitFor({ timeout })
    assert.equal(page.url(), loginURL)
    assert.equal(
      await page.locator('.shell,#workspace-nav,.topbar,.page,.toasts .notice,.drawer,[role=dialog]').count(),
      0,
    )
    assert(!(await page.locator('body').innerText()).includes(marker))
    assert.equal(await page.locator('#password').inputValue(), '')
  }
  step('workspace and toasts cleared after active logout')
  await signedOut(second, 4000)
  step('idle first tab session expiry within 20 seconds')
  // No clicks, navigations, focus changes or synthetic events in the idle tab.
  await signedOut(first, Math.max(1, 20000 - (Date.now() - started)))
  const elapsed = Date.now() - started
  assert(elapsed <= 20000)
  assert.equal((await api('/auth/status')).authenticated, false)
  step('no repeated unauthorized reconnects')
  const stopped = attempts.slice()
  for (const [i, count] of stopped.entries()) {
    assert(count - baseline[i] <= 1)
    assert(unauthorized[i] <= 1)
  }
  await sleep(3300)
  assert.deepEqual(attempts, stopped)
  for (const page of tabs) await signedOut(page, 1000)
  assert(unauthorized.every((n) => n <= 1))
  console.log(
    'PASS logout cleared both workspaces and notifications in ' + elapsed + ' ms without a reconnect loop',
  )
  step('sign in again and reopen the event stream')
  await first.locator('#username').fill('admin')
  await first.locator('#password').fill(secret)
  const [login] = await Promise.all([
    first.waitForResponse(base + '/api/v1/auth/login'),
    first.waitForResponse((r) => r.url() === eventsURL && r.status() === 200),
    first.locator('form button.primary').click(),
  ])
  assert.equal(login.status(), 200)
  await first.locator('#workspace-nav a[href="/files"]').click()
  await fileVisible(first)
  assert.equal((await api('/auth/status')).authenticated, true)
  assert.equal((await api('/account/sessions')).length, 1)
  assert.equal(attempts[0], stopped[0] + 1)
  assert.equal(errors, 0)
  assert.equal(externalRequests(), 0)
  console.log('PASS original password signs in again with a single event stream')
}
await run('session-close', main, () => stage)
