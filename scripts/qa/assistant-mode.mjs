// SPDX-License-Identifier: AGPL-3.0-only
// Synthetic scenarios only. Keep the real service offline throughout. Provider
// simulations are fulfilled inside the temporary browser, without a model.
import assert from 'node:assert/strict'
import { mkdirSync } from 'node:fs'
import { resolve, join } from 'node:path'
import { connect, run, workspace } from './local-session.mjs'

let stage = 'environment'
const step = (s) => {
  stage = s
}
async function main() {
  const { ctx, api, base, externalRequests } = await connect(workspace(), {}, step, 'zh-CN')
  const page = await ctx.newPage()
  const by = (s) => page.locator('[data-test=assistant-' + s + ']')
  const errors = []
  const calls = []
  const writes = []
  let simulate = false
  let catalog
  let failure = false
  page.setDefaultTimeout(12000)
  const shots = process.env.GD_QA_SHOTS
  if (shots) mkdirSync(resolve(shots), { recursive: true })
  const shot = async (name, freeze = true) => {
    if (!shots) return
    await page.evaluate(() => document.fonts.ready)
    await page.screenshot({
      path: join(resolve(shots), 'assistant-' + name + '.png'),
      animations: freeze ? 'disabled' : 'allow',
    })
  }
  page.on('pageerror', (e) => errors.push(e.name))
  page.on('request', (req) => {
    if (req.method() !== 'GET' && /\/(jobs|workflows|assistant\/plan)$/.test(req.url()))
      writes.push(new URL(req.url()).pathname)
  })
  const origin = base + '/api/v1/'
  // Keep actual host capacity and free space out of screenshots.
  await page.route(origin + 'dashboard', async (route) => {
    const original = await route.fetch()
    await route.fulfill({
      response: original,
      json: { ...(await original.json()), volume_total: null, volume_available: null },
    })
  })
  await page.route(origin + 'usage-stats', async (route) => {
    if (!simulate) return route.fallback()
    const original = await route.fetch()
    await route.fulfill({ response: original, json: { ...(await original.json()), offline: false } })
  })
  await page.route(origin + 'assistant/providers', (route) => {
    if (!simulate) return route.fallback()
    return route.fulfill({ json: { ...catalog, offline: false } })
  })
  await page.route(origin + 'assistant/plan', (route) => {
    const data = route.request().postDataJSON()
    calls.push(data)
    return route.fulfill({ json: { actions: failure ? ['reads_cram'] : data.signals } })
  })
  const surface = page.locator('.assistant-surface:not(.enter):not(.leave)')
  const manual = page.locator('.manual-surface:not([inert])')
  const open = async () => {
    await by('open').click()
    await surface.waitFor()
    await page.waitForFunction(() => document.activeElement?.id === 'assistant-heading')
    assert.equal(await page.locator('.manual-surface[inert]').count(), 1)
  }
  const send = async (text) => {
    await by('input').fill(text)
    await by('input').press('Enter')
  }
  async function noX(target) {
    assert(await target.evaluate((el) => el.scrollWidth <= el.clientWidth + 1))
    assert(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth + 1))
  }
  const noChat = async () => {
    assert.equal(await by('workspace').count(), 0)
    assert.equal(await page.locator('.manual-surface[inert]').count(), 0)
  }
  step('manual default')
  await page.setViewportSize({ width: 1440, height: 900 })
  await page.goto(base + '/', { waitUntil: 'domcontentloaded' })
  await by('open').waitFor()
  await noChat()
  await noX(page.locator('.topbar'))
  if (shots) await by('open').screenshot({ path: join(resolve(shots), 'assistant-open.png') })
  step('animated flip and keyboard focus')
  await page.emulateMedia({ reducedMotion: 'no-preference' })
  await by('open').focus()
  await by('open').press('Enter')
  await page.locator('.manual-surface.enter').waitFor()
  stage = 'record manual-turn'
  await page.waitForFunction(() =>
    document
      .getAnimations()
      .some((a) => a.animationName?.startsWith('manual-turn') && Number(a.currentTime) > 300),
  )
  stage = 'capture manual-turn'
  await shot('flip', false)
  await surface.waitFor()
  await page.waitForFunction(() => document.activeElement?.id === 'assistant-heading')
  await shot('home-zh-CN-1440')
  assert.equal(await page.locator('.flip-stage').count(), 0)
  await by('input').focus()
  await page.keyboard.press('Control+k')
  assert.equal(await page.locator('dialog[open]').count(), 0)
  await by('exit').click()
  await manual.waitFor()
  await page.waitForFunction(() => document.activeElement?.dataset.test === 'assistant-open')
  await noChat()
  step('reduced motion and narrow screens')
  await page.emulateMedia({ reducedMotion: 'reduce' })
  for (const [width, height] of [
    [320, 710],
    [390, 844],
    [768, 880],
    [1024, 768],
    [1280, 800],
  ]) {
    stage = 'layout ' + width
    await page.setViewportSize({ width, height })
    await noX(page.locator('.topbar'))
    await open()
    await noX(surface)
    await noX(by('stream'))
    assert.equal(await page.locator('.flip-stage').count(), 0)
    if (width === 320 || width === 390) await shot('home-zh-CN-' + width)
    await by('exit').click()
    await manual.waitFor()
  }
  await page.setViewportSize({ width: 1360, height: 850 })
  step('parked scroll')
  await page.setViewportSize({ width: 1280, height: 534 })
  await page.goto(base + '/convert?kind=reads_pack', { waitUntil: 'domcontentloaded' })
  await by('open').waitFor()
  await page.waitForFunction(() => document.documentElement.scrollHeight > innerHeight + 40)
  await page.locator('#pack-name').waitFor()
  stage = 'position before flip'
  await page.evaluate(() => document.fonts.ready)
  const y = await page.evaluate(() => {
    window.scrollTo(0, 110)
    return window.scrollY
  })
  assert(y > 0)
  const spot = await by('open').boundingBox()
  assert(spot && spot.y >= 0 && spot.y + spot.height < 534)
  // Playwright locator.click() first calls scrollIntoView on sticky buttons.
  // Use the actual visible point to leave the parked scroll position intact.
  await page.mouse.click(spot.x + spot.width / 2, spot.y + spot.height / 2)
  await surface.waitFor()
  assert(await page.locator('.manual-surface').evaluate((el, top) => Math.abs(el.scrollTop - top) < 3, y))
  await by('exit').click()
  await manual.waitFor()
  stage = 'restore scroll'
  await page.waitForFunction((y) => Math.abs(window.scrollY - y) < 3, y)
  await open()
  await page.setViewportSize({ width: 1360, height: 850 })
  await page.evaluate(() => document.documentElement.setAttribute('data-theme', 'dark'))
  await shot('home-dark')
  await page.evaluate(() => document.documentElement.setAttribute('data-theme', 'light'))
  step('local topics, unsupported scope and preflight')
  await send('ZIP 和 CRAM 有什么区别？')
  await page.locator('.note').waitFor()
  assert.equal(await by('action').count(), 0)
  await send('不要运行质控')
  await send('请删除所有文件')
  await send('请把这个结果上传到外部')
  const secret = 'api_key=synthetic-test-only'
  await send(secret)
  assert.equal((await surface.innerText()).includes(secret), false)
  assert.equal(await by('action').count(), 0)
  assert.equal(await by('qc-file').count(), 0)
  assert.equal(calls.length + writes.length, 0)
  await by('new').click()
  await by('confirm-leave').click()
  await surface.locator('.intro').waitFor()
  step('local overview')
  await send('查看工作区概览')
  await by('results').locator('.scope').waitFor()
  await shot('overview')
  await send('API 怎么设置？')
  await by('inline-setup').click()
  await by('offline').waitFor()
  await page.keyboard.press('Escape')
  await by('models').waitFor({ state: 'detached' })
  await by('settings').click()
  await by('offline').waitFor()
  assert.equal(await by('key').count(), 0)
  for (const p of ['openai', 'deepseek', 'ollama', 'custom'])
    assert(await page.locator('input[name=gd-plan-engine][value=' + p + ']').isDisabled())
  await shot('offline')
  await page.keyboard.press('Escape')
  await by('models').waitFor({ state: 'detached' })
  step('open chat API settings from the manual settings page')
  await page.setViewportSize({ width: 1280, height: 840 })
  await page.goto(base + '/settings?tab=general', { waitUntil: 'domcontentloaded' })
  await page.getByRole('button', { name: 'AI 与 API', exact: true }).click()
  await by('entry-offline').waitFor()
  await noX(by('entry'))
  await noChat()
  await page.waitForURL('**/settings?tab=assistant')
  await shot('entry')
  await by('configure').click()
  await by('models').waitFor()
  await by('offline').waitFor()
  assert.equal(await by('key').count(), 0)
  assert.equal(calls.length, 0)
  await page.keyboard.press('Escape')
  await by('models').waitFor({ state: 'detached' })
  await by('exit').click()
  await manual.waitFor()
  await page.waitForFunction(() => document.activeElement?.dataset.test === 'assistant-configure')
  await page.setViewportSize({ width: 320, height: 720 })
  await noX(by('entry'))
  await by('privacy').click()
  await page.waitForURL('**/settings?tab=privacy')
  assert(await page.getByRole('checkbox', { name: /完全离线/ }).isChecked())
  await page.setViewportSize({ width: 1360, height: 850 })

  step('simulate model setup with backend offline')
  catalog = await api('/assistant/providers')
  assert(catalog.offline && catalog.custom_available)
  assert.equal((await api('/usage-stats')).offline, true)
  simulate = true
  await page.goto(base + '/', { waitUntil: 'domcontentloaded' })
  await open()
  await by('settings').click()
  await page.locator('input[name=gd-plan-engine][value=custom]').check()
  assert(await by('key').isDisabled())
  const url = 'https://api.example.org/v1'
  const model = 'example/chat'
  const fakeKey = 'qa-only-credential'
  await by('base').fill('http://localhost:8080/v1')
  await by('model-name').fill(model)
  assert(await by('model-apply').isDisabled())
  await by('base').fill(url)
  await shot('custom')
  await by('key').fill(fakeKey)
  stage = 'address invalidates typed key'
  await by('base').fill('https://example.org/v1')
  assert.equal(await by('key').inputValue(), '')
  await by('base').fill(url)
  await by('key').fill(fakeKey)
  stage = 'model invalidates typed key'
  await by('model-name').fill(model + '1')
  assert.equal(await by('key').inputValue(), '')
  await by('model-name').fill(model)
  await by('key').fill(fakeKey)
  stage = 'apply mock'
  await by('model-apply').click()
  await by('models').waitFor({ state: 'detached' })
  assert.equal(calls.length, 0)
  const privateText = 'synthetic-private-canary'
  stage = 'mock review'
  await send(privateText + ' 查看工作区概览')
  await by('review').waitFor()
  assert.equal(calls.length, 0)
  assert.equal((await by('review').innerText()).includes(privateText), false)
  assert.equal((await by('review').innerText()).includes(fakeKey), false)
  assert((await by('review').innerText()).includes(url + '/chat/completions'))
  stage = 'send mock'
  await by('send-model').click()
  await by('results').waitFor()
  assert.deepEqual(calls, [
    { provider: 'custom', base_url: url, api_key: fakeKey, model, signals: ['overview'] },
  ])
  stage = 'mock rejection'
  await send('画图')
  await by('review').waitFor()
  failure = true
  await by('send-model').click()
  await by('review').getByRole('alert').waitFor()
  assert.equal(await by('action').count(), 0)
  assert.equal(calls.length, 2)
  await by('use-local').click()
  await by('results').nth(1).waitFor()
  await send('检查文件结构')
  await by('review').waitFor()
  await by('abort').click()
  await by('review').waitFor({ state: 'detached' })
  assert.equal(calls.length, 2)
  stage = 'check private storage'
  const stored = await page.evaluate(() =>
    JSON.stringify([sessionStorage, localStorage, history.state, location.href]),
  )
  for (const secret of [privateText, url, fakeKey, model]) assert(!stored.includes(secret))
  assert(!writes.some((path) => !path.endsWith('/assistant/plan')))
  stage = 'clean up mock'
  await by('exit').click()
  await by('confirm-leave').click()
  await manual.waitFor()
  await noChat()
  await open()
  await surface.locator('.intro').waitFor()
  assert((await by('engine').innerText()).includes('本地指令'))
  await by('settings').click()
  await page.locator('input[value=custom]').check()
  assert.equal(await by('base').inputValue(), '')
  assert.equal(await by('model-name').inputValue(), '')
  assert.equal(await by('key').inputValue(), '')
  assert.equal((await api('/usage-stats')).offline, true)
  assert.equal(externalRequests(), 0)
  stage = 'complete without browser errors'
  assert.deepEqual(errors, [])
  console.log('PASS manual workspace, animated flip, reduced motion, 320–1440 px, focus and scroll')
  console.log('PASS offline privacy, mock custom API, secret clearing, label preview and invalid plan guard')
}
await run('assistant-mode', main, () => stage)
