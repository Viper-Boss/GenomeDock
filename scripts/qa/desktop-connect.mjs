// SPDX-License-Identifier: AGPL-3.0-only
// Frontend simulation only. Requires apps/web/dist, GD_QA_PLAYWRIGHT and
// GD_QA_CHROMIUM. GD_QA_DIST may point to an isolated local build instead.
// No server, account, native shell, system clipboard or real credentials.
import assert from 'node:assert/strict'
import { createRequire } from 'node:module'
import { mkdirSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { fileURLToPath, pathToFileURL } from 'node:url'
import { required } from './local-session.mjs'

const origin = 'http://tauri.localhost'
const dist = process.env.GD_QA_DIST
  ? pathToFileURL(required('DIST') + '/')
  : new URL('../../apps/web/dist/', import.meta.url)
const marker = 'synthetic-private-diagnostic'
const reads = ['R1.fastq.gz', 'R2.fq.gz'].map((file) => 'D:\\' + marker + '\\双端 文件\\' + file)
const fasta = 'E:\\' + marker + '\\参考\\local reference.fasta.gz'
const leaked = (text) => [marker, 'a'.repeat(64), 'b'.repeat(64)].some((s) => text.includes(s))
let stage = 'open isolated browser'
let browser

// Runs inside the page before the real production bundle. Every fetch ends
// here, even a malformed request. Playwright independently blocks all network
// requests except the static shell files fulfilled from the local build.
function install({ scenario, marker, language, reads }) {
  const qa = (window.desktopQA = {
    ipc: 0,
    auth: 0,
    onboarding: 0,
    submissions: 0,
    registrations: 0,
    confirmReads: false,
    dialogs: 0,
    bad: false,
    retry: false,
  })
  const bad = () => {
    qa.bad = true
    throw new Error('unexpected desktop request')
  }
  const base = () => 'http://127.0.0.1:' + (qa.retry ? '42319' : '41751')
  const token = () => (qa.retry ? 'b' : 'a').repeat(64)
  const paths = scenario === 'local-paths'
  if (paths) {
    Object.defineProperty(navigator, 'platform', { value: 'Win32' })
    Object.defineProperty(navigator, 'clipboard', {
      value: { read: bad, readText: bad, write: bad, writeText: bad },
    })
    const exec = document.execCommand.bind(document)
    document.execCommand = (cmd, ...args) => (/^(paste|copy|cut)$/i.test(cmd) ? bad() : exec(cmd, ...args))
  }
  window.__TAURI_INTERNALS__ = {
    async invoke(cmd, args) {
      if (paths && cmd === 'plugin:dialog|open') {
        if (++qa.dialogs !== 1 || !args?.options?.multiple || args.options.directory) bad()
        return null // Simulate cancelling the native dialog.
      }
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
  const files = reads.map((path, i) => ({
    id: 'mate-' + (i + 1),
    display_name: path.split('\\').pop(),
    format: 'fastq_gz',
    byte_size: 123,
    exists: true,
    path,
  }))
  const previous = {
    ...files[0],
    id: 'previous',
    display_name: 'previous.fq.gz',
    path: 'D:\\' + marker + '\\previous.fq.gz',
  }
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
    if (paths && options?.method === 'POST') {
      // A job or reference submission is a failure, even with an empty body.
      if (name !== 'files/search' && name !== 'files/register') bad()
      let body
      try {
        body = JSON.parse(options.body)
      } catch {
        bad()
      }
      if (name === 'files/search') {
        if (
          !['fastq', 'fastq_gz'].includes(body?.format) ||
          body.page_size !== 200 ||
          Object.keys(body).length !== 2
        )
          bad()
        const library = qa.registrations ? [previous, ...files] : [previous]
        const items = library.filter((f) => f.format === body.format)
        return Response.json({ items, total: items.length })
      }
      if (!qa.confirmReads || qa.registrations || JSON.stringify(body) !== JSON.stringify({ paths: reads }))
        bad()
      qa.registrations++
      return Response.json({ registered: files, errors: [] })
    }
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
          completed: scenario === 'onboarding' || paths,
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
      case 'settings/storage':
        if (!paths) bad()
        return Response.json({ output_dir: '' })
      case 'references':
        if (!paths) bad()
        return Response.json([])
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

// The textarea receives synthetic pasted text, never the machine clipboard.
async function archivePaths(page, state, verify) {
  const get = (name) => page.locator('[data-test="' + name + '"]')
  const panel = get('local-path-picker')
  const input = get('local-path-input')
  const confirm = get('local-path-confirm')
  const open = get('local-path-open')
  const single = page.locator('input[name=read-layout][value=single]')
  const paired = page.locator('input[name=read-layout][value=paired]')
  const first = get('read-first')
  const second = get('read-second')
  const start = get('pack-start')
  const unc = '\\\\nas.invalid\\share\\'
  const pair = reads.map((path) => '"' + path + '"').join('\r\n') + '\r\n'
  async function fits() {
    assert(
      await page.evaluate(() => {
        const modal = document.querySelector('dialog[open]')
        if (document.documentElement.scrollWidth > innerWidth + 1) return false
        if (!modal) return true
        return (
          modal.scrollWidth <= modal.clientWidth + 1 &&
          [...modal.querySelectorAll('[data-test]')].every((e) => {
            const box = e.getBoundingClientRect()
            return box.left >= -1 && box.right <= innerWidth + 1
          })
        )
      }),
    )
  }
  async function begin(trigger) {
    await get(trigger).click()
    await panel.waitFor()
    assert.equal(await input.inputValue(), '')
    assert(await confirm.isDisabled())
    assert(await open.evaluate((el) => document.activeElement === el))
    await fits()
  }
  async function reject(value) {
    await input.fill(value)
    const error = get('local-path-error')
    await error.waitFor()
    assert((await error.innerText()).trim())
    assert(await confirm.isDisabled())
    assert.equal(await input.getAttribute('aria-invalid'), 'true')
    await fits()
    await verify()
  }
  stage = 'reads: start with a valid single-end selection'
  await single.check()
  await first.selectOption('previous')
  await page.locator('[data-test=pack-start]:enabled').waitFor()
  await verify()
  stage = 'reads: reject network and mixed lists'
  await begin('import-reads')
  assert.equal((await state()).dialogs, 0)
  await reject(reads[0] + '\n' + unc + 'R2.fq.gz')
  await reject('https://example.invalid/R1.fastq.gz')
  await reject('/tmp/R1.fastq')
  await reject(pair + fasta)
  stage = 'reads: cancel mocked system dialog and typed selection'
  await input.fill(pair)
  assert(await confirm.isEnabled())
  await open.click()
  await page.waitForFunction(() => window.desktopQA.dialogs === 1)
  await page.locator('[data-test=local-path-open]:enabled').waitFor()
  assert.equal(await input.inputValue(), '')
  assert(await confirm.isDisabled())
  await input.fill(pair)
  await get('local-path-cancel').click()
  await panel.waitFor({ state: 'detached' })
  assert.equal((await state()).registrations, 0)
  assert(await single.isChecked())
  assert.equal(await first.inputValue(), 'previous')
  assert(await start.isEnabled())
  await verify()
  stage = 'reads: register explicitly, then assign mates'
  await begin('import-reads')
  await input.fill(pair)
  await confirm.focus()
  await verify()
  await page.evaluate(() => {
    window.desktopQA.confirmReads = true
  })
  await page.keyboard.press('Enter')
  await panel.waitFor({ state: 'detached' })
  assert.equal((await state()).registrations, 1)
  stage = 'reads: two new files invalidate the previous single-end layout'
  await first.locator('option[value=mate-2]').waitFor({ state: 'attached' })
  assert(!(await single.isChecked()))
  assert(!(await paired.isChecked()))
  assert.equal(await first.inputValue(), '')
  assert(await start.isDisabled())
  // Check after resolving the destination so slow settings cannot mask
  // accidental permission to archive only the first file.
  await first.selectOption('mate-1')
  await get('pack-target-toggle').waitFor()
  assert(await start.isDisabled())
  await get('clear-reads').click()
  await paired.check()
  assert.equal(await first.inputValue(), '')
  assert.equal(await second.inputValue(), '')
  await first.selectOption('mate-1')
  await get('pack-target-toggle').waitFor()
  assert(await start.isDisabled())
  await second.selectOption('mate-2')
  assert.equal(await first.inputValue(), 'mate-1')
  assert.equal(await second.inputValue(), 'mate-2')
  assert(await start.isEnabled())
  await verify()
  stage = 'reference: require a single local FASTA and allow cancellation'
  await get('fasta-import').click()
  await begin('fasta-pick')
  await reject(unc + 'ref.fa')
  await reject(reads[0])
  await reject(fasta + '\nE:\\another.fa')
  await input.fill(fasta)
  assert(await confirm.isEnabled())
  await page.keyboard.press('Escape')
  await panel.waitFor({ state: 'detached' })
  assert.equal(await get('fasta-submit').count(), 0)
  stage = 'reference: select only, never submit or clear the mates'
  await begin('fasta-pick')
  await input.fill('"' + fasta + '"')
  await confirm.click()
  await panel.waitFor({ state: 'detached' })
  await get('fasta-submit').waitFor()
  assert(await get('fasta-submit').isEnabled())
  assert.equal(await page.locator('.fasta-inline bdi').innerText(), 'local reference.fasta.gz')
  await fits()
  await verify()
  stage = 'reference: reveal only the pending FASTA on demand'
  const toggle = get('fasta-path-toggle')
  const source = get('fasta-source-path')
  assert.equal(await toggle.getAttribute('aria-expanded'), 'false')
  assert.equal(await source.count(), 0)
  assert(!(await page.locator('.fasta-inline').innerHTML()).includes(marker))
  async function reveal() {
    await toggle.click()
    assert.equal(await toggle.getAttribute('aria-expanded'), 'true')
    assert.equal(await source.innerText(), fasta)
    await fits()
    await verify(true)
  }
  await reveal()
  await toggle.press('Escape')
  assert.equal(await toggle.getAttribute('aria-expanded'), 'false')
  assert.equal(await source.count(), 0)
  await verify()
  await reveal()
  stage = 'reference: cancelled replacement invalidates the staged file'
  await begin('fasta-pick')
  assert.equal(await source.count(), 0)
  assert.equal(await get('fasta-submit').count(), 0)
  await input.fill(fasta.replace('E:', 'F:'))
  await get('local-path-cancel').click()
  await panel.waitFor({ state: 'detached' })
  await page
    .locator('.fasta-inline [role=status]')
    .filter({ hasText: /已清空待导入|Pending file cleared/ })
    .waitFor()
  assert.equal(await get('fasta-submit').count(), 0)
  assert.equal(await toggle.count(), 0)
  assert.equal(await page.locator('.fasta-inline bdi').count(), 0)
  assert(await get('fasta-pick').isEnabled())
  await fits()
  await verify()
  await get('fasta-close').click()
  assert.equal(await get('fasta-submit').count(), 0)
  assert.equal(await first.inputValue(), 'mate-1')
  assert.equal(await second.inputValue(), 'mate-2')
  assert.equal((await state()).registrations, 1)
  assert.equal((await state()).dialogs, 1)
  await verify()
}

async function check(scenario, width, language) {
  stage = scenario + ' setup'
  const paths = scenario === 'local-paths'
  const entry = paths ? '/convert?kind=reads_pack' : '/'
  const ctx = await browser.newContext({
    userAgent: paths
      ? 'Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 Chrome/133.0.0.0 Safari/537.36'
      : undefined,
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
      const shell = url.href === origin + entry
      if (
        url.origin === origin &&
        req.method() === 'GET' &&
        (shell || !url.search) &&
        !req.headers().authorization
      ) {
        const file = shell ? 'index.html' : url.pathname.slice(1)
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
    await ctx.addInitScript(install, { scenario, marker, language, reads })
    const page = await ctx.newPage()
    page.setDefaultTimeout(10000)
    page.on('console', (msg) => {
      if (leaked(msg.text())) problem = true
    })
    page.on('pageerror', () => {
      problem = true
    })
    page.on('framenavigated', (frame) => {
      if (frame !== page.mainFrame()) return
      const allowed = paths
        ? frame.url() === origin + entry
        : ['/', '/welcome', '/local-service'].includes(new URL(frame.url()).pathname)
      if (!allowed || leaked(frame.url())) problem = true
    })
    const state = () => page.evaluate(() => window.desktopQA)
    async function verify(revealed = false) {
      assert.equal(problem, false)
      assert.equal(documents, 1)
      assert.equal((await state()).bad, false)
      assert.equal(await page.locator('input[type=password]').count(), 0)
      const text = await page.locator('body').innerText()
      // Permit exactly one visible match only while explicitly expanded.
      assert.equal(leaked(revealed ? text.replace(fasta, '') : text), false)
      assert.equal(leaked(await page.evaluate(() => JSON.stringify([localStorage, sessionStorage]))), false)
    }
    async function welcome() {
      await page.waitForURL(origin + '/welcome')
      await page.locator('.welcome h1').waitFor()
      await page.locator('.actions .primary:enabled').waitFor()
    }
    stage = scenario + ' startup'
    await page.goto(origin + entry)
    if (paths) {
      await archivePaths(page, state, verify)
      console.log('PASS desktop simulation ' + scenario + ' ' + width + 'px')
      return
    }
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
  await check('local-paths', 1280, 'zh-CN')
  await check('local-paths', 320, 'en')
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
