// SPDX-License-Identifier: AGPL-3.0-only
// No credentials, models or outbound network required. Only the simulated
// browser sees an online catalogue. The isolated service stays offline.
import assert from 'node:assert/strict'
import { mkdirSync } from 'node:fs'
import { join, resolve } from 'node:path'
import { connect, run, workspace } from './local-session.mjs'

let stage = 'environment'
const step = (name) => {
  stage = name
}

async function main() {
  const { ctx, base, api, externalRequests } = await connect(workspace(), {}, step, 'zh-CN')
  const status = await api('/usage-stats')
  const catalog = await api('/assistant/providers')
  assert(status.offline && catalog.offline && catalog.custom_available)
  const page = await ctx.newPage()
  page.setDefaultTimeout(12000)
  await page.emulateMedia({ reducedMotion: 'reduce' })
  const by = (key) => page.locator('[data-test=assistant-' + key + ']')
  const option = (id) => by('models').locator('input[name=gd-plan-engine][value=' + id + ']')
  const surface = page.locator('.assistant-surface:not(.enter):not(.leave)')
  const services = ['openai', 'deepseek', 'ollama', 'custom']
  const customBase = 'https://api.example.org/v1'
  const customModel = 'example/chat'
  const keyPrefix = 'qa-credential-only-'
  const privateText = 'synthetic-chat-canary'
  const echo = 'synthetic-error-canary'
  const markers = [keyPrefix, privateText, echo, customBase, customModel]
  const contains = (text) => markers.some((marker) => text.includes(marker))
  const shots = process.env.GD_QA_SHOTS
  if (shots) mkdirSync(resolve(shots), { recursive: true })
  let simulated = false
  let catalogueOffline = false
  let fault = false
  let holdProbe = false
  let heldRoute
  let alteredReply = false
  let unexpected = 0
  const calls = []
  const apiBase = base + '/api/v1/'
  page.on('pageerror', () => unexpected++)
  page.on('console', (message) => {
    if (contains(message.text())) unexpected++
  })
  if (page.routeWebSocket)
    await page.routeWebSocket('**/*', (ws) => {
      unexpected++
      return ws.close()
    })
  await page.route('**/*', (route) => {
    const req = route.request()
    const url = req.url()
    const data = req.postData() || ''
    if (contains(url + JSON.stringify(req.headers()))) {
      unexpected++
      return route.abort()
    }
    // Always intercept the planner, even during the offline and reset checks.
    if (url === apiBase + 'assistant/plan' && req.method() === 'POST') {
      const body = JSON.parse(data)
      calls.push(body)
      if (holdProbe) {
        holdProbe = false
        heldRoute = route
        return
      }
      if (fault) {
        const message = echo + ' ' + body.api_key
        return route.fulfill({
          status: 502,
          json: { code: 'ENGINE_FAILED', message_zh: message, message_en: message, detail: message },
        })
      }
      if (body.goal === 'first_steps') return route.fulfill({ json: { actions: ['files', 'sha256'] } })
      return route.fulfill({ json: { actions: alteredReply ? ['files'] : body.signals } })
    }
    if (contains(data) || !['GET', 'HEAD'].includes(req.method())) {
      unexpected++
      return route.abort()
    }
    if (simulated && url === apiBase + 'usage-stats')
      return route.fulfill({ json: { ...status, offline: catalogueOffline } })
    if (simulated && url === apiBase + 'assistant/providers')
      return route.fulfill({ json: { ...catalog, offline: catalogueOffline } })
    return route.fallback()
  })
  // Catch transient writes as well as state surviving a reload.
  await page.addInitScript((values) => {
    const write = Storage.prototype.setItem
    Storage.prototype.setItem = function (key, value) {
      if (values.some((s) => (String(key) + String(value)).includes(s))) window.qaStorageLeak = true
      return write.call(this, key, value)
    }
  }, markers)

  async function clean() {
    assert.equal(unexpected, 0)
    assert.equal(externalRequests(), 0)
    const storage = await page.evaluate(() => ({
      leaked: !!window.qaStorageLeak,
      state: JSON.stringify([localStorage, sessionStorage, history.state, location.href, document.cookie]),
    }))
    assert(!storage.leaked && !contains(storage.state))
    const visible = await page.locator('body').innerText()
    assert(!visible.includes(keyPrefix) && !visible.includes(echo))
  }
  async function layout(container, name) {
    assert(
      await container.evaluate(
        (el) =>
          el.scrollWidth <= el.clientWidth + 1 && document.documentElement.scrollWidth <= innerWidth + 1,
      ),
    )
    await clean()
    if (!name || !shots) return
    assert(await page.locator('input[type=password]').evaluateAll((fields) => fields.every((f) => !f.value)))
    await page.evaluate(() => document.fonts.ready)
    await page.screenshot({
      path: join(resolve(shots), 'assistant-settings-' + name + '.png'),
      animations: 'disabled',
    })
  }
  async function open() {
    await by('open').click()
    await surface.waitFor()
    await surface.locator('.intro').waitFor()
    assert((await by('engine').innerText()).includes('本地指令'))
  }
  async function settings() {
    await by('engine').click()
    await option('custom').waitFor()
  }
  async function apply() {
    await by('model-apply').click()
    await by('models').waitFor({ state: 'detached' })
    await clean()
  }
  async function ask() {
    await by('input').fill(privateText + ' 查看工作区概览')
    await by('input').press('Enter')
  }
  async function reviewed(model, endpoint) {
    const before = calls.length
    await ask()
    await by('review').waitFor()
    const text = await by('review').innerText()
    assert(!text.includes(privateText) && text.includes(model))
    assert.equal(await by('review').locator('.dest').innerText(), endpoint)
    assert.deepEqual(await by('review').locator('.codes code').allTextContents(), ['overview'])
    assert.equal(calls.length, before)
    await layout(by('review'))
  }
  async function connectionTests() {
    step('connection test is opt-in and sends only the overview label')
    await settings()
    await option('deepseek').check()
    const model = catalog.providers.find((p) => p.id === 'deepseek').models[0]
    const expected = { provider: 'deepseek', model, api_key: keyPrefix + 'probe', signals: ['overview'] }
    const probe = by('probe')
    const status = by('probe-status')
    assert(await probe.isDisabled())
    await by('key').fill(expected.api_key)
    assert(await probe.isEnabled())
    assert.equal(calls.length, 0)
    await probe.click()
    await status.filter({ hasText: '连接成功' }).waitFor()
    assert.deepEqual(calls, [expected])
    await layout(by('models'))
    step('connection test sanitizes a provider failure and rejects a changed label')
    fault = true
    await probe.click()
    await status.filter({ hasText: '测试未通过' }).waitFor()
    fault = false
    assert.deepEqual(calls, [expected, expected])
    await clean()
    // Clear the previous result before retrying so it cannot satisfy this assertion.
    await by('key').clear()
    await status.waitFor({ state: 'detached' })
    await by('key').fill(expected.api_key)
    alteredReply = true
    await probe.click()
    await status.filter({ hasText: '测试未通过' }).waitFor()
    alteredReply = false
    assert.equal(calls.length, 3)
    step('stop waiting for a connection test and discard a late response')
    holdProbe = true
    // Wait for the intercepted POST, not just the catalogue preflight.
    await Promise.all([page.waitForRequest(apiBase + 'assistant/plan'), probe.click()])
    await by('probe-cancel').waitFor()
    assert(await by('model-apply').isDisabled())
    assert(heldRoute)
    await by('probe-cancel').click()
    await status.waitFor({ state: 'detached' })
    await heldRoute.fulfill({ json: { actions: ['overview'] } })
    heldRoute = undefined
    await page.evaluate(
      () => new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve))),
    )
    assert((await probe.isEnabled()) && (await by('model-apply').isEnabled()))
    assert.equal(await status.count(), 0)
    assert.equal(await by('results').count(), 0)
    assert.equal(await by('action').count(), 0)
    await clean()
    await page.keyboard.press('Escape')
    await by('models').waitFor({ state: 'detached' })
    assert((await by('engine').innerText()).includes('本地指令'))
    assert.deepEqual(calls, Array(4).fill(expected))
  }
  async function select(id, screenshot = false) {
    await settings()
    await option(id).check()
    const custom = id === 'custom'
    const service = catalog.providers.find((p) => p.id === id)
    const model = custom ? customModel : service.models.at(-1)
    const endpoint = custom ? customBase + '/chat/completions' : service.endpoint
    const expected = { provider: id, model, signals: ['overview'] }
    if (custom) {
      assert.equal(await by('base').inputValue(), '')
      assert.equal(await by('model-name').inputValue(), '')
      assert(await by('key').isDisabled())
      await by('model-name').fill(model)
      await by('base').fill('http://localhost:10000/v1')
      assert((await by('key').isDisabled()) && (await by('model-apply').isDisabled()))
      await by('base').fill(customBase)
      expected.base_url = customBase
    } else {
      assert.deepEqual(await by('engine-model').locator('option').allTextContents(), service.models)
      await by('engine-model').selectOption(model)
    }
    await layout(by('models'), screenshot ? id : undefined)
    if (id === 'ollama') {
      assert.equal(await by('key').count(), 0)
    } else {
      assert.equal(await by('key').getAttribute('type'), 'password')
      assert.equal(await by('key').getAttribute('autocomplete'), 'off')
      assert.equal(await by('key').inputValue(), '')
      assert(await by('model-apply').isDisabled())
      expected.api_key = keyPrefix + id
      await by('key').fill(expected.api_key)
      if (custom) {
        for (const [field, value] of [
          ['base', customBase],
          ['model-name', model],
        ]) {
          await by(field).fill(value + '2')
          assert.equal(await by('key').inputValue(), '')
          assert(await by('model-apply').isDisabled())
          await by(field).fill(value)
          await by('key').fill(expected.api_key)
        }
      } else if (service.models.length > 1) {
        await by('engine-model').selectOption(service.models[0])
        assert.equal(await by('key').inputValue(), '')
        await by('engine-model').selectOption(model)
        await by('key').fill(expected.api_key)
      }
    }
    await apply()
    return { expected, model, endpoint }
  }

  step('offline controls at 320 px')
  await page.setViewportSize({ width: 320, height: 720 })
  await page.goto(base + '/', { waitUntil: 'domcontentloaded' })
  await open()
  await settings()
  await by('offline').waitFor()
  assert(await option('local').isChecked())
  for (const id of services) assert(await option(id).isDisabled())
  assert.equal(await by('key').count(), 0)
  assert.equal(await by('probe').count(), 0)
  await layout(by('models'), 'offline')
  await page.keyboard.press('Escape')
  await by('models').waitFor({ state: 'detached' })
  simulated = true
  await page.reload({ waitUntil: 'domcontentloaded' })
  await open()

  step('discard an unconfirmed key on provider switch')
  await settings()
  await option('openai').check()
  await by('key').fill(keyPrefix + 'discard')
  await option('deepseek').check()
  assert.equal(await by('key').inputValue(), '')
  assert(await by('model-apply').isDisabled())
  await page.keyboard.press('Escape')
  await by('models').waitFor({ state: 'detached' })
  assert.equal(calls.length, 0)
  await connectionTests()

  for (const id of services) {
    if (id === 'ollama') await page.setViewportSize({ width: 1280, height: 880 })
    step(id + ' model selection')
    const before = calls.length
    const { expected, model, endpoint } = await select(id, true)
    assert.equal(calls.length, before)
    step(id + ' preview and cancel')
    await reviewed(model, endpoint)
    await by('abort').click()
    await by('review').waitFor({ state: 'detached' })
    assert.equal(calls.length, before)
    step(id + ' explicit send')
    await reviewed(model, endpoint)
    const count = await by('results').count()
    await by('send-model').click()
    await by('results').nth(count).waitFor()
    assert.deepEqual(calls.slice(before), [expected])
    await clean()
    if (id !== 'custom') continue
    step('provider error hidden and local fallback')
    fault = true
    await reviewed(model, endpoint)
    await by('send-model').click()
    await by('review').getByRole('alert').waitFor()
    await clean()
    assert.equal(await by('results').count(), count + 1)
    await by('use-local').click()
    await by('results')
      .nth(count + 1)
      .waitFor()
    assert.deepEqual(calls.slice(before), [expected, expected])
    fault = false
  }
  step('fixed suggestion menu with no automatic actions')
  const choiceCount = calls.length
  const shown = await by('results').count()
  const samePrivateText = privateText + ' 刚拿到数据，先做什么？'
  await by('input').fill(samePrivateText)
  await by('input').press('Enter')
  await by('review').waitFor()
  assert(!(await by('review').innerText()).includes(privateText))
  assert.deepEqual(await by('review').locator('.codes code').allTextContents(), [
    'first_steps',
    'files',
    'sha256',
    'quickcheck',
    'overview',
    'run_qc',
  ])
  assert.equal(calls.length, choiceCount)
  await by('send-model').click()
  await by('guide').waitFor()
  assert.equal(await by('guide').locator('button').count(), 2)
  assert.equal(calls.length, choiceCount + 1)
  const suggestion = calls.at(-1)
  assert.equal(suggestion.goal, 'first_steps')
  assert.deepEqual(suggestion.signals, ['files', 'sha256', 'quickcheck', 'overview', 'run_qc'])
  assert(!JSON.stringify(suggestion).includes(privateText))
  assert.equal(await by('results').count(), shown)
  await by('suggest-files').click()
  await by('results').nth(shown).waitFor()
  assert.equal(calls.length, choiceCount + 1)
  await clean()
  console.log('PASS advice menu offers only confirmed local display actions, no file or prompt context')
  step('switch back to local and forget remote configuration')
  const total = calls.length
  await settings()
  await option('local').check()
  await apply()
  const count = await by('results').count()
  await ask()
  await by('results').nth(count).waitFor()
  assert.equal(calls.length, total)
  step('exit with a configured key and re-enter')
  await select('custom')
  await by('exit').click()
  await by('confirm-leave').click()
  await page.locator('.manual-surface:not([inert])').waitFor()
  await open()
  await settings()
  assert(await option('local').isChecked())
  await option('custom').check()
  for (const input of ['key', 'base', 'model-name']) assert.equal(await by(input).inputValue(), '')
  await page.keyboard.press('Escape')
  await by('models').waitFor({ state: 'detached' })
  await clean()
  step('offline transition between preview and approval')
  const { model, endpoint } = await select('openai')
  await reviewed(model, endpoint)
  catalogueOffline = true
  await by('send-model').click()
  await by('review').waitFor({ state: 'detached' })
  assert((await by('engine').innerText()).includes('本地指令'))
  await settings()
  await by('offline').waitFor()
  assert(await option('local').isChecked())
  assert.equal(await by('key').count(), 0)
  assert.equal(calls.length, total)
  assert((await api('/usage-stats')).offline)
  await clean()
  console.log('PASS opt-in overview probe, response validation, failure redaction and cancellation')
  console.log('PASS OpenAI, DeepSeek, Ollama and custom mock settings, 320/1280 px, explicit label review')
  console.log(
    'PASS masked error, local fallback, offline recheck, exit, no credential persistence or external requests',
  )
}

await run('assistant-settings', main, () => stage)
