// SPDX-License-Identifier: AGPL-3.0-only
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { isTauri } from '../utils/desktop'

const desktopBase = 'http://127.0.0.1:49321'
vi.mock('../utils/desktop', () => ({
  isTauri: vi.fn(),
  backendInfo: async () => ({ base_url: desktopBase, token: 'a'.repeat(64) }),
}))

const server = vi.fn()
beforeEach(() => {
  vi.resetModules()
  vi.stubGlobal('fetch', server.mockReset())
})
afterEach(() => vi.unstubAllGlobals())

it.each([false, true])('protects local paths and kinship requests, desktop=%s', async (desktop) => {
  vi.mocked(isTauri).mockReturnValue(desktop)
  const { api } = await import('./client')
  const endpoints = ['fs/browse', 'fs/discover', 'kinship', 'kinship/chip/preview', 'kinship/chip/markers', 'kinship/chip/compare', 'kinship/chip/control']
  const path = '/synthetic/demo.txt'
  server.mockRejectedValue(new TypeError('Redirect blocked ' + path))
  for (const endpoint of endpoints) {
    const url = '/api/v1/' + endpoint
    const error = await api.post(url, { path }).catch(e => e)
    expect(error).toMatchObject({ status: 0, body: { code: 'OFFLINE' } })
    expect(JSON.stringify(error)).not.toContain(path)
    expect(server).toHaveBeenLastCalledWith((desktop ? desktopBase : '') + url, expect.objectContaining({
      method: 'POST', credentials: 'same-origin', redirect: 'error', cache: 'no-store',
      referrer: '', referrerPolicy: 'no-referrer', body: JSON.stringify({ path }),
    }))
  }
  expect(server).toHaveBeenCalledTimes(endpoints.length)
})
