// SPDX-License-Identifier: AGPL-3.0-only
// Frontend simulation only. Requires apps/web/dist, GD_QA_PLAYWRIGHT and
// GD_QA_CHROMIUM. No server, account, native shell or real credentials.
import assert from 'node:assert/strict'
import { createRequire } from 'node:module'
import { mkdirSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { required } from './local-session.mjs'

const origin = 'http://tauri.localhost'
const dist = new URL('../../apps/web/dist/', import.meta.url)
const marker = 'synthetic-private-diagnostic'
const leaked = (text) => [marker, 'a'.repeat(64), 'b'.repeat(64)].some((s) => text.includes(s))
let stage = 'open isolated browser'
let browser

// Runs inside the page before the real production bundle. Every fetch ends
// here, even a malformed request. Playwright independently blocks all network
// requests except the static shell files fulfilled from the local build.
function install({ scenario, marker, language }) {
  const qa = (window.desktopQA = {
    ipc: 0,
    auth: 0,
    onboarding: 0,
    submissions: 0,
    bad: false,
    retry: false,
  })
  const bad = () => {
    qa.bad = true
    throw new Error('unexpected desktop request')
  }
  const base = () => 'http://127.0.0.1:' + (qa.retry ? '42319' : '41751')
  const token = () => (qa.retry ? 'b' : 'a').repeat(64)
  window.__TAURI_INTERNALS__ = {
    async invoke(cmd) {
      if (cmd !== 'backend_info') bad()
      qa.ipc++
      if (!qa.retry && (scenario === 'offline' || (scenario === 'slow-start' && qa.ipc === 1))) {
        throw new Error(marker)
      }
      return { base_url: base(), token: token() }
    },
  }
  const failure = (status) =>
    Response.json({ code: 'QA', message_zh: marker, message_en: marker, detail: marker }, { status })
  const engines = { samtools: { ok: true, version: '1.21' } }
  window.fetch = async (url, options) => {
    const target = new URL(url, location.href)
    const headers = new Headers(options?.headers)
    if (
      target.origin !== base() ||
      !target.pathname.startsWith('/api/v1/') ||
      target.search ||
      target.hash ||
      headers.get('Authorization') !== 'Bearer ' + token() ||
      headers.get('X-GenomeDock') !== '1'
    )
      bad()
    const name = target.pathname.slice('/api/v1/'.length)
    if (options?.method === 'POST' && name === 'onboarding') {
      qa.submissions++
      if (
        scenario !== 'expired' ||
        qa.retry ||
        qa.submissions !== 1 ||
        JSON.parse(options.body).usage_stats_enabled !== false
      )
        bad()
      return failure(401)
    }
    if ((options?.method ?? 'GET') !== 'GET') bad()
    switch (name) {
      case 'auth/status':
        qa.auth++
        if (scenario === 'status' && !qa.retry) throw new TypeError(marker)
        return Response.json({ mode: 'desktop', authenticated: true, setup_required: false })
      case 'onboarding':
        qa.onboarding++
        if (scenario === 'onboarding' && !qa.retry) return failure(503)
        return Response.json({
          completed: scenario === 'onboarding',
          mode: 'desktop',
          engines,
          data_dir: 'D:\\Synthetic',
          public_dir: 'D:\\Synthetic\\Public',
          allowed_roots: [],
          volume_total: null,
          volume_available: null,
        })
      case 'about':
        return Response.json({
          name: 'GenomeDock',
          version: '0.0.0',
          mode: 'desktop',
          platform: 'test',
          engines,
        })
      case 'settings/general':
        return Response.json({ language, theme: 'system' })
      case 'usage-stats':
        return Response.json({
          offline: true,
          enabled: false,
          decided: true,
          topics: [],
          custom_nodes: [],
          counts: null,
        })
      case 'dashboard':
        return Response.json({
          recent_files: [],
          recent_jobs: [],
          references: [],
          file_count: 0,
          active_jobs: 0,
          completed_jobs: 0,
          managed_bytes: 0,
          registered_bytes: 0,
          verified_references: 0,
          volume_available: null,
          volume_total: null,
          download_bps: 0,
          upload_today: 0,
          active_downloads: 0,
        })
      case 'events':
        return new Response(
          new ReadableStream({
            start(controller) {
              options.signal.addEventListener('abort', () => controller.close(), { once: true })
            },
          }),
          { headers: { 'Content-Type': 'text/event-stream' } },
        )
      default:
        bad()
    }
  }
  // Check transient states as well as the eventual page.
  new MutationObserver((changes) => {
    for (const change of changes)
      for (const node of change.addedNodes) {
        if (node.nodeType !== 1) continue
        if (node.matches('input[type=password]') || node.querySelector('input[type=password]')) qa.bad = true
      }
  }).observe(document, { subtree: true, childList: true })
}

async function check(scenario, width, language) {
  stage = scenario + ' setup'
  const ctx = await browser.newContext({
    viewport: { width, height: 800 },
    locale: language,
    colorScheme: width < 400 ? 'dark' : 'light',
    acceptDownloads: false,
    serviceWorkers: 'block',
  })
  let problem = false
  let documents = 0
  try {
    await ctx.route('**/*', async (route) => {
      const req = route.request()
      const url = new URL(req.url())
      if (url.origin === origin && req.method() === 'GET' && !url.search && !req.headers().authorization) {
        const file = url.pathname === '/' ? 'index.html' : url.pathname.slice(1)
        if (
          file === 'index.html' ||
          file === 'favicon.svg' ||
          /^assets\/[\w.-]+\.(js|css|svg|png|woff2?)$/.test(file)
        ) {
          if (file === 'index.html') documents++
          try {
            return await route.fulfill({ path: fileURLToPath(new URL(file, dist)) })
          } catch {
            // A missing asset must not print a local path or fall through.
          }
        }
      }
      problem = true
      return route.abort()
    })
    await ctx.addInitScript(install, { scenario, marker, language })
    const page = await ctx.newPage()
    page.setDefaultTimeout(10000)
    page.on('console', (msg) => {
      if (leaked(msg.text())) problem = true
    })
    page.on('pageerror', () => {
      problem = true
    })
    page.on('framenavigated', (frame) => {
      if (
        frame === page.mainFrame() &&
        (!['/', '/welcome', '/local-service'].includes(new URL(frame.url()).pathname) || leaked(frame.url()))
      )
        problem = true
    })
    const state = () => page.evaluate(() => window.desktopQA)
    async function verify() {
      assert.equal(problem, false)
      assert.equal(documents, 1)
      assert.equal((await state()).bad, false)
      assert.equal(await page.locator('input[type=password]').count(), 0)
      assert.equal(leaked(await page.locator('body').innerText()), false)
      assert.equal(leaked(await page.evaluate(() => JSON.stringify([localStorage, sessionStorage]))), false)
    }
    async function welcome() {
      await page.waitForURL(origin + '/welcome')
      await page.locator('.welcome h1').waitFor()
      await page.locator('.actions .primary:enabled').waitFor()
    }
    stage = scenario + ' startup'
    await page.goto(origin + '/')
    if (scenario === 'expired') {
      stage = 'expired: submit once'
      await welcome()
      for (let step = 0; step < 4; step++) await page.locator('.actions .primary').click()
    }
    if (scenario !== 'slow-start') {
      stage = scenario + ' disconnected'
      await page.waitForURL(origin + '/local-service')
      const retry = page.locator('#local-service-retry')
      await retry.waitFor()
      await verify()
      assert(await retry.isEnabled())
      assert(await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth + 1))
      if (process.env.GD_QA_SHOTS && (scenario === 'offline' || scenario === 'onboarding')) {
        const shots = process.env.GD_QA_SHOTS
        mkdirSync(shots, { recursive: true })
        const view = await page.locator('.connection .sheet').screenshot({ animations: 'disabled' })
        writeFileSync(join(shots, 'desktop-' + scenario + '.png'), view, { flag: 'wx' })
      }
      let before = await state()
      if (scenario === 'offline') {
        assert(before.ipc > 1 && before.ipc <= 6)
        assert.equal(before.auth, 0)
      } else assert.equal(before.auth, 1)
      if (scenario === 'onboarding') {
        assert.equal(before.onboarding, 1)
        stage = 'onboarding: still unavailable'
        await retry.click()
        await page.locator('.connection [role=status]').filter({ hasText: '仍未连接' }).waitFor()
        await verify()
        before = await state()
        assert.equal(before.onboarding, 2)
        assert.equal(before.auth, 2)
        assert(await retry.isEnabled())
      }
      if (scenario === 'expired') assert.equal(before.submissions, 1)
      stage = scenario + ' retry'
      await page.evaluate(() => {
        window.desktopQA.retry = true
      })
      await retry.focus()
      await page.keyboard.press('Enter')
      if (scenario === 'onboarding') {
        await page.waitForURL(origin + '/')
        await page.locator('.main .hero').waitFor()
      } else await welcome()
      const after = await state()
      assert.equal(after.ipc, before.ipc + 1)
      assert.equal(after.auth, before.auth + 1)
      assert(after.onboarding > before.onboarding)
    } else {
      await welcome()
      assert.equal((await state()).ipc, 2)
      assert.equal((await state()).auth, 1)
    }
    stage = scenario + ' privacy and replay'
    await verify()
    assert.equal((await state()).submissions, scenario === 'expired' ? 1 : 0)
    console.log('PASS desktop simulation ' + scenario + ' ' + width + 'px')
  } finally {
    await ctx.close()
  }
}

try {
  const { chromium } = createRequire(import.meta.url)(required('PLAYWRIGHT'))
  const env = Object.fromEntries(
    Object.entries(process.env).filter(([name]) =>
      /^(path|systemroot|windir|comspec|pathext|temp|tmp|tmpdir|lang|ld_library_path|dyld_library_path)$/i.test(
        name,
      ),
    ),
  )
  browser = await chromium.launch({
    executablePath: required('CHROMIUM'),
    headless: true,
    env,
    args: [
      '--disable-background-networking',
      '--disable-component-update',
      '--disable-sync',
      '--no-first-run',
      '--no-proxy-server',
      '--host-resolver-rules=MAP * ~NOTFOUND',
    ],
  })
  await check('slow-start', 1280, 'zh-CN')
  await check('offline', 320, 'zh-CN')
  await check('status', 390, 'en')
  await check('onboarding', 1280, 'zh-CN')
  await check('expired', 960, 'en')
} catch (error) {
  // Never print exceptions, intercepted payloads, console text or URLs.
  console.error('FAIL desktop simulation: ' + stage + (error?.name === 'TimeoutError' ? ' (timeout)' : ''))
  process.exitCode = 1
} finally {
  await browser?.close().catch(() => {
    console.error('FAIL desktop simulation: close isolated browser')
    process.exitCode = 1
  })
}
