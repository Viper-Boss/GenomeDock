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
  const { ctx, api, base, externalRequests } = await connect(session, {}, step, 'en', secret, { setupInBrowser: true })
  const first = await ctx.newPage()
  const second = await ctx.newPage()
  // The first tab must still exercise actual SSE expiry without a channel.
  await first.addInitScript(() => Object.defineProperty(window, 'BroadcastChannel', { value: undefined }))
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
  function observe(page, i) {
    page.setDefaultTimeout(12000)
    page.on('pageerror', () => errors++)
    page.on('request', (req) => {
      if (req.url() === eventsURL) attempts[i]++
    })
    page.on('response', (res) => {
      if (res.status() === 401) unauthorized[i]++
    })
  }
  tabs.forEach(observe)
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
  async function loginAgain(page) {
    await page.locator('#username').fill('admin')
    await page.locator('#password').fill(secret)
    const [login] = await Promise.all([
      page.waitForResponse(base + '/api/v1/auth/login'),
      page.waitForResponse((r) => r.url() === eventsURL && r.status() === 200),
      page.locator('form button.primary').click(),
    ])
    assert.equal(login.status(), 200)
    await page.locator('#workspace-nav a[href="/files"]').click()
    await fileVisible(page)
  }
  await loginAgain(first)
  assert.equal((await api('/auth/status')).authenticated, true)
  assert.equal((await api('/account/sessions')).length, 1)
  assert.equal(attempts[0], stopped[0] + 1)
  console.log('PASS original password signs in again with a single event stream')
  await first.close()
  await second.close()

  step('fast re-login with an idle private draft')
  const idle = await ctx.newPage()
  const active = await ctx.newPage()
  attempts.fill(0)
  unauthorized.fill(0)
  observe(idle, 0)
  observe(active, 1)
  let idleProbes = 0
  idle.on('request', (req) => {
    if (req.url() === base + '/api/v1/auth/status') idleProbes++
  })
  // Hold the real same-origin message until the new cookie is installed,
  // as can happen when a background tab's event queue is delayed.
  await idle.addInitScript(() => {
    const held = []
    window.BroadcastChannel = class extends BroadcastChannel {
      constructor(name) {
        super(name)
        if (name === 'genomedock.logout.v1') {
          this.addEventListener('message', (event) => {
            event.stopImmediatePropagation()
            const handle = this.onmessage
            held.push(() => {
              handle.call(this, event)
              return event.data
            })
          })
        }
      }
    }
    window.heldLogout = () => held.length
    window.releaseLogout = () => held.splice(0).map((run) => run())
  })
  await ready(idle, '/jobs')
  await idle.locator('#workspace-nav a[href="/files"]').click()
  await fileVisible(idle)
  await idle.locator('.page-head button.primary').click()
  await idle.locator('#picker-path').fill(join(session.pub, 'private-draft.vcf'))
  const probes = idleProbes
  await ready(active, '/files')
  await active.bringToFront()
  // If the server closes the old stream mid-login, defer the idle tab's
  // reconnect until its new cookie is set. This case must not rely on a 401.
  let resume
  const renewed = new Promise((resolve) => {
    resume = resolve
  })
  await idle.route(eventsURL, async (route) => {
    await renewed
    await route.continue()
  })
  await active.locator('.topbar .user button').click()
  await signedOut(active, 4000)
  await loginAgain(active)
  resume()
  assert.equal((await api('/auth/status')).authenticated, true)
  step('deliver prior logout without allowing stale drafts or automatic login')
  await idle.waitForFunction(() => window.heldLogout() > 0)
  assert.equal(await idle.locator('#picker-path').count(), 1)
  assert.deepEqual(await idle.evaluate(() => window.releaseLogout()), ['signed-out'])
  await signedOut(idle, 4000)
  assert.equal(await idle.locator('#picker-path').count(), 0)
  assert.equal(unauthorized[0], 0)
  assert.equal(idleProbes, probes)
  const idleStreams = attempts[0]
  // A fresh shared cookie must not reopen the locked tab via history either.
  step('back navigation stays on login despite the new cookie')
  await idle.goBack({ waitUntil: 'domcontentloaded' })
  await idle.waitForURL(loginURL, { waitUntil: 'commit', timeout: 4000 })
  await signedOut(idle, 4000)
  assert.equal(idleProbes, probes)
  assert.equal(attempts[0], idleStreams)
  assert.equal(active.url(), base + '/files')
  await fileVisible(active)
  step('the old tab can sign in deliberately')
  await loginAgain(idle)
  assert.equal(attempts[0], idleStreams + 1)
  await fileVisible(active)
  assert.equal(errors, 0)
  assert.equal(externalRequests(), 0)
  console.log('PASS fast re-login locks the prior tab until explicit login and preserves the new workspace')
}
await run('session-close', main, () => stage)
