// SPDX-License-Identifier: AGPL-3.0-only
import { afterEach, describe, expect, it, vi } from 'vitest'
import { ApiError, errorText, request } from './client'

afterEach(() => vi.unstubAllGlobals())

describe('API error handling', () => {
  it('reports a plain-text server error instead of a JSON parsing exception', async () => {
    vi.stubGlobal('fetch', vi.fn().mockResolvedValue(new Response('Failed to remove download', { status: 500 })))
    let caught: unknown
    try {
      await request('DELETE', '/api/v1/downloads/example')
    } catch (error) {
      caught = error
    }
    expect(caught).toBeInstanceOf(ApiError)
    expect((caught as ApiError).status).toBe(500)
    expect(errorText(caught, 'zh-CN')).toContain('Failed to remove download')
    expect(errorText(caught, 'zh-CN')).not.toContain('SyntaxError')
  })

  it('preserves structured API error messages', async () => {
    const body = { code: 'IN_USE', message_zh: '文件正在使用', message_en: 'File is in use', retryable: false }
    vi.stubGlobal('fetch', vi.fn().mockResolvedValue(new Response(JSON.stringify(body), { status: 409 })))
    await expect(request('DELETE', '/api/v1/downloads/example')).rejects.toMatchObject({ status: 409, body })
  })
})
