// SPDX-License-Identifier: AGPL-3.0-only
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { backendInfo, isTauri } from '../utils/desktop'

vi.mock('../utils/desktop', () => ({ backendInfo: vi.fn(), isTauri: vi.fn() }))
const server = vi.fn()
const plan = '/api/v1/assistant/plan'
const local = { base_url: 'http://127.0.0.1:49321', token: 'a'.repeat(64) }
const input = {
  provider: 'custom',
  model: 'demo/chat',
  base_url: 'https://api.example.org/v1',
  api_key: 'synthetic-only',
  signals: ['overview'],
}

beforeEach(() => {
  vi.resetModules()
  vi.stubGlobal('fetch', server.mockReset())
  vi.mocked(isTauri).mockReturnValue(false)
  vi.mocked(backendInfo).mockReset().mockResolvedValue(local)
})
afterEach(() => {
  vi.restoreAllMocks()
  vi.unstubAllGlobals()
})

it.each([false, true])('does not follow redirects, cache or send a referrer, desktop=%s', async (desktop) => {
  vi.mocked(isTauri).mockReturnValue(desktop)
  const { api } = await import('./client')
  server.mockResolvedValueOnce(Response.json({ actions: ['overview'] }))
  await expect(api.post(plan, input)).resolves.toEqual({ actions: ['overview'] })
  expect(server).toHaveBeenCalledTimes(1)
  const [url, init] = server.mock.calls[0]
  expect(url).toBe((desktop ? local.base_url : '') + plan)
  expect(init).toMatchObject({
    method: 'POST',
    credentials: 'same-origin',
    redirect: 'error',
    cache: 'no-store',
    referrer: '',
    referrerPolicy: 'no-referrer',
    body: JSON.stringify(input),
    headers: { 'X-GenomeDock': '1', 'Content-Type': 'application/json' },
  })
  expect(init.headers.Authorization).toBe(desktop ? 'Bearer ' + local.token : undefined)
  expect(JSON.stringify(init.headers)).not.toContain(input.api_key)
  expect(backendInfo).toHaveBeenCalledTimes(desktop ? 1 : 0)
})

it.each(['network', 'redirect', 'proxy'])(
  'keeps errors private without replaying a %s failure',
  async (reason) => {
    const { api, errorText } = await import('./client')
    const logs = (['log', 'warn', 'error', 'debug', 'info'] as const).map((level) =>
      vi.spyOn(console, level).mockImplementation(() => {}),
    )
    if (reason === 'proxy') {
      server.mockResolvedValueOnce(
        Response.json(
          {
            code: 'ENGINE_FAILED',
            message_en: input.api_key,
            message_zh: input.api_key,
            detail: input.base_url,
          },
          { status: 500 },
        ),
      )
    } else {
      // Browsers reject redirect:error with a TypeError, just like a failed connection.
      server.mockRejectedValueOnce(new TypeError(reason + input.api_key + input.base_url))
    }
    const error = await api.post(plan, input).catch((e) => e)
    if (!(error instanceof Error) || !('status' in error))
      throw new Error('Expected a structured API failure')
    expect(error.status).toBe(reason === 'proxy' ? 500 : 0)
    for (const value of [JSON.stringify(error), errorText(error, 'en'), errorText(error, 'zh-CN')]) {
      expect(value).not.toContain(input.api_key)
      expect(value).not.toContain(input.base_url)
    }
    for (const log of logs) expect(log).not.toHaveBeenCalled()
    expect(server).toHaveBeenCalledTimes(1)
  },
)

it('keeps unauthorized handling and does not replay on a fresh session', async () => {
  const { api, invalidateSession, onUnauthorized } = await import('./client')
  const expired = vi.fn(invalidateSession)
  const dispose = onUnauthorized(expired)
  server.mockResolvedValueOnce(Response.json({ message_en: input.api_key }, { status: 401 }))
  try {
    await expect(api.post(plan, input)).rejects.toMatchObject({
      status: 401,
      body: { code: 'SESSION_ENDED' },
    })
    expect(expired).toHaveBeenCalledTimes(1)
    expect(server).toHaveBeenCalledTimes(1)
  } finally {
    dispose()
  }
})

it('does not change request options for the catalog or ordinary jobs', async () => {
  const { api } = await import('./client')
  server.mockImplementation(async () => Response.json({ ok: true }))
  await api.get('/api/v1/assistant/providers')
  await api.post('/api/v1/jobs', { kind: 'sha256' })
  for (const [, init] of server.mock.calls) {
    for (const field of ['redirect', 'cache', 'referrer', 'referrerPolicy'])
      expect(init).not.toHaveProperty(field)
  }
})
