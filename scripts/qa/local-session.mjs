// SPDX-License-Identifier: AGPL-3.0-only
// One active local QA session per Node process. No external services or persistent browser profile.
import assert from 'node:assert/strict'
import { spawn } from 'node:child_process'
import { createHash, randomBytes } from 'node:crypto'
import { once } from 'node:events'
import { mkdtempSync, mkdirSync, readFileSync, copyFileSync, statSync } from 'node:fs'
import { rm } from 'node:fs/promises'
import { createRequire } from 'node:module'
import { tmpdir } from 'node:os'
import { join, resolve } from 'node:path'
import { setTimeout as sleep } from 'node:timers/promises'

let root, server, browser
export function required(key) {
  const val = process.env['GD_QA_' + key]
  if (!val) throw new Error('missing setting')
  const file = resolve(val)
  statSync(file)
  return file
}
export const digest = (file) => createHash('sha256').update(readFileSync(file)).digest('hex')

// Keep the OS-assigned port bound from the beginning. Never send credentials
// to a URL from a setting or follow any redirects from the local test service.
async function start(binary, samtools, dir, env) {
  server = spawn(
    binary,
    ['serve', '--bind', '127.0.0.1', '--port', '0', '--data-dir', dir, '--usage-stats', 'off'],
    {
      cwd: dir,
      windowsHide: true,
      stdio: ['ignore', 'pipe', 'ignore'],
      env: { ...env, RUST_LOG: 'info', GENOMEDOCK_SAMTOOLS: samtools },
    },
  )
  return new Promise((ok, fail) => {
    let tail = ''
    const timer = setTimeout(() => fail(new Error('startup timeout')), 30000)
    const finish = () => {
      clearTimeout(timer)
      fail(new Error('server exited'))
    }
    server.once('error', finish)
    server.once('exit', finish)
    server.stdout.on('data', (chunk) => {
      tail = (tail + chunk).slice(-8192)
      const match = /listening on http:\/\/127\.0\.0\.1:(\d+)\r?\n/.exec(tail)
      if (match) {
        clearTimeout(timer)
        tail = ''
        ok('http://127.0.0.1:' + match[1])
      }
    })
  })
}

export function workspace() {
  assert(!root)
  const binary = required('SERVER'),
    samtools = required('SAMTOOLS'),
    executablePath = required('CHROMIUM')
  const { chromium } = createRequire(import.meta.url)(required('PLAYWRIGHT'))
  root = mkdtempSync(join(tmpdir(), 'gd-qa-'))
  const pub = join(root, 'public')
  mkdirSync(pub)
  // Exclude app overrides, logging flags, proxies, access tokens and remote HTS configuration.
  const env = Object.fromEntries(
    Object.entries(process.env).filter(([k]) =>
      /^(path|systemroot|windir|comspec|pathext|temp|tmp|tmpdir|lang|ld_library_path|dyld_library_path)$/i.test(
        k,
      ),
    ),
  )
  Object.assign(env, {
    HOME: root,
    USERPROFILE: root,
    NO_PROXY: '127.0.0.1,localhost',
    REF_PATH: pub,
    REF_CACHE: join(root, 'ref-cache'),
  })
  return { root, pub, binary, samtools, chromium, executablePath, env }
}
export async function connect(
  { root, binary, samtools, chromium, executablePath, env },
  overrides,
  step,
  language = 'en',
  password = randomBytes(24).toString('hex'),
  { firstRun = false, setupInBrowser = false } = {},
) {
  step('server start')
  // Avoid holding a Windows build artifact open. Unix temp volumes may be noexec.
  const localBinary = process.platform === 'win32' ? join(root, 'qa-server.exe') : binary
  if (localBinary !== binary) copyFileSync(binary, localBinary)
  const base = await start(localBinary, samtools, root, { ...env, ...overrides })
  step('browser start')
  // Playwright creates an isolated temporary browser profile. Do not use
  // the server data directory as the browser's Windows shell profile.
  const browserEnv = { ...env }
  if (process.platform === 'win32') {
    delete browserEnv.USERPROFILE
    delete browserEnv.HOME
  }
  browser = await chromium.launch({
    headless: true,
    executablePath,
    env: browserEnv,
    args: [
      '--disable-background-networking',
      '--disable-component-update',
      '--disable-sync',
      '--no-first-run',
      '--no-proxy-server',
      '--host-resolver-rules=MAP * ~NOTFOUND, EXCLUDE 127.0.0.1',
    ],
  })
  const ctx = await browser.newContext({
    viewport: { width: 1380, height: 960 },
    acceptDownloads: true,
    serviceWorkers: 'block',
  })
  let external = 0
  await ctx.route('**/*', (route) => {
    if (new URL(route.request().url()).origin === base) return route.continue()
    external++
    return route.abort()
  })
  const api = async (path, body, method = body ? 'POST' : 'GET', reject = false) => {
    const r = await ctx.request.fetch(base + '/api/v1' + path, {
      method,
      data: body,
      headers: { 'X-GenomeDock': '1', Origin: base },
      timeout: 15000,
      maxRedirects: 0,
    })
    if (reject) {
      assert(r.status() >= 400 && r.status() < 500)
      return
    }
    assert.equal(r.status(), 200)
    return r.json()
  }
  async function completed(id) {
    for (let n = 0; n < 200; n++) {
      const job = await api('/jobs/' + id)
      if (job.state === 'completed') return job
      assert(!['failed', 'interrupted', 'cancelled'].includes(job.state))
      await sleep(150)
    }
    throw new Error('task timeout')
  }
  step('offline setup')
  const setup_code = readFileSync(join(root, '.service', 'setup-code'), 'utf8').trim()
  if (setupInBrowser) {
    const page = await ctx.newPage()
    const response = await page.goto(base + '/', { waitUntil: 'domcontentloaded' })
    assert(response.headers()['content-security-policy']?.includes("script-src 'self'"))
    await page.locator('#password').fill(password)
    await page.locator('#password2').fill(password)
    const submit = async (code) => {
      await page.locator('#setup-code').fill(code)
      const result = page.waitForResponse((r) => r.url() === base + '/api/v1/auth/setup')
      await page.locator('form .btn.primary').click()
      return (await result).status()
    }
    assert.equal(await submit('incorrect'), 403)
    assert.equal(await submit(setup_code), 200)
    await page.locator('#setup-code').waitFor({ state: 'detached' })
    assert.equal((await api('/auth/status')).authenticated, true)
    await page.close()
  } else {
    await api('/auth/setup', { username: 'admin', password, setup_code })
  }
  if (firstRun) await api('/settings/general', { theme: 'light', language }, 'PUT')
  else await api('/onboarding', { usage_stats_enabled: false, theme: 'light', language })
  await api('/settings/offline', { enabled: true }, 'PUT')
  const status = await api('/usage-stats')
  assert.equal(status.enabled, false)
  assert.equal(status.offline, true)
  return { ctx, api, base, completed, externalRequests: () => external }
}
let closing
function cleanup() {
  return (closing ??= (async () => {
    try {
      await browser?.close()
    } finally {
      if (server?.pid && server.exitCode === null && server.signalCode === null) {
        const exit = once(server, 'exit')
        server.kill()
        const timer = setTimeout(() => server.kill('SIGKILL'), 5000)
        try {
          await exit
        } finally {
          clearTimeout(timer)
        }
      }
      if (root) await rm(root, { recursive: true, force: true, maxRetries: 1, retryDelay: 150 })
    }
  })())
}
// Simulate a new device. Close the first service and browser, remove that
// disposable workspace, then create a fresh account, database and profile.
// The caller can transfer synthetic fixtures in memory, never a live session.
export async function freshWorkspace() {
  assert(root && server && browser)
  await cleanup()
  root = server = browser = closing = undefined
  return workspace()
}

export async function run(label, main, stage) {
  for (const sig of ['SIGINT', 'SIGTERM'])
    process.once(sig, () => {
      cleanup().then(
        () => process.exit(1),
        () => process.exit(1),
      )
    })
  try {
    await main()
  } catch (error) {
    // Assertion payloads and browser diagnostics can include file paths, cookies or headers.
    console.error('FAIL ' + label + ': ' + stage() + (error?.name === 'TimeoutError' ? ' (timeout)' : ''))
    process.exitCode = 1
  } finally {
    try {
      await cleanup()
    } catch {
      console.error('FAIL temporary workspace cleanup')
      process.exitCode = 1
    }
  }
}
