// SPDX-License-Identifier: AGPL-3.0-only
// HTTP + SSE client. Desktop (Tauri): loopback base URL + bearer token
// obtained from the Rust shell. Browser/NAS: same origin + session cookie.

import type { ApiErrorBody } from './types'
import { backendInfo, isTauri } from '../utils/desktop'

export class ApiError extends Error {
  body: ApiErrorBody
  status: number
  constructor(status: number, body: ApiErrorBody) {
    super(body.message_en)
    this.status = status
    this.body = body
  }
}

let base = ''
let token: string | null = null
let ready: Promise<void> | null = null
const unauthorizedHandlers: (() => void)[] = []

export function onUnauthorized(fn: () => void) {
  unauthorizedHandlers.push(fn)
}

export function init(): Promise<void> {
  if (!ready) {
    ready = (async () => {
      if (isTauri()) {
        const info = await backendInfo()
        base = info.base_url
        token = info.token
      }
    })()
  }
  return ready
}

function headers(json: boolean): Record<string, string> {
  const h: Record<string, string> = { 'X-GenomeDock': '1' }
  if (json) h['Content-Type'] = 'application/json'
  if (token) h['Authorization'] = `Bearer ${token}`
  return h
}

export async function request<T>(method: string, path: string, body?: unknown, signal?: AbortSignal): Promise<T> {
  await init()
  let res: Response
  try {
    res = await fetch(base + path, {
      method,
      signal,
      headers: headers(body !== undefined),
      body: body === undefined ? undefined : JSON.stringify(body),
      credentials: 'same-origin',
    })
  } catch (e) {
    throw new ApiError(0, {
      code: 'OFFLINE',
      message_zh: '无法连接到 GenomeDock 服务',
      message_en: 'Cannot reach the GenomeDock service',
      retryable: true,
      detail: String(e),
    })
  }
  const text = await res.text()
  if (res.status === 401 && !path.startsWith('/api/v1/auth/')) unauthorizedHandlers.forEach((f) => f())
  let data: unknown = null
  if (text) {
    try {
      data = JSON.parse(text)
    } catch {
      throw new ApiError(res.status, {
        code: 'HTTP_' + res.status,
        message_zh: '服务返回了无法解析的响应',
        message_en: 'The service returned an unreadable response',
        retryable: !res.ok,
        detail: text.slice(0, 300),
      })
    }
  }
  if (!res.ok) {
    throw new ApiError(res.status, data && typeof data === 'object' && 'message_en' in data
      ? data as ApiErrorBody
      : { code: 'HTTP_' + res.status, message_zh: '请求失败', message_en: 'Request failed', retryable: true })
  }
  return data as T
}

export async function requestText(path: string): Promise<string> {
  await init()
  const res = await fetch(base + path, {
    method: 'GET',
    headers: headers(false),
    credentials: 'same-origin',
  })
  if (res.status === 401 && !path.startsWith('/api/v1/auth/')) unauthorizedHandlers.forEach((f) => f())
  if (!res.ok) {
    throw new ApiError(res.status, {
      code: 'HTTP_' + res.status,
      message_zh: '无法加载报告内容',
      message_en: 'Failed to load report content',
      retryable: false,
    })
  }
  return await res.text()
}

export const api = {
  get: <T>(p: string) => request<T>('GET', p),
  getText: (p: string) => requestText(p),
  post: <T>(p: string, b: unknown = {}, signal?: AbortSignal) => request<T>('POST', p, b, signal),
  put: <T>(p: string, b: unknown) => request<T>('PUT', p, b),
  del: <T>(p: string) => request<T>('DELETE', p),
}

export function errorText(e: unknown, lang: string): string {
  if (e instanceof ApiError) {
    const m = lang === 'en' ? e.body.message_en : e.body.message_zh
    return e.body.detail ? `${m}（${e.body.detail}）` : m
  }
  return String(e)
}

export type ServerEvent = { type: string; data: any }

/** Server-sent events over fetch (so the bearer token can be sent). */
export function subscribeEvents(onEvent: (e: ServerEvent) => void, onState?: (connected: boolean) => void): () => void {
  let stopped = false
  let ctrl: AbortController | null = null
  let delay = 1000
  const loop = async () => {
    await init()
    while (!stopped) {
      ctrl = new AbortController()
      try {
        const res = await fetch(base + '/api/v1/events', { headers: headers(false), credentials: 'same-origin', signal: ctrl.signal })
        if (!res.ok || !res.body) throw new Error('HTTP ' + res.status)
        onState?.(true)
        delay = 1000
        const reader = res.body.getReader()
        const dec = new TextDecoder()
        let buf = ''
        for (;;) {
          const { value, done } = await reader.read()
          if (done) break
          buf += dec.decode(value, { stream: true })
          let idx
          while ((idx = buf.indexOf('\n\n')) >= 0) {
            const chunk = buf.slice(0, idx)
            buf = buf.slice(idx + 2)
            const data = chunk
              .split('\n')
              .filter((l) => l.startsWith('data:'))
              .map((l) => l.slice(5).trimStart())
              .join('\n')
            if (data) {
              try {
                onEvent(JSON.parse(data))
              } catch {
                /* ignore malformed */
              }
            }
          }
        }
      } catch {
        /* reconnect below */
      }
      onState?.(false)
      if (stopped) break
      await new Promise((r) => setTimeout(r, delay))
      delay = Math.min(delay * 2, 15000)
    }
  }
  loop()
  return () => {
    stopped = true
    ctrl?.abort()
  }
}

let seq = 0
export function requestId(): string {
  seq += 1
  return `${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 10)}-${seq}`
}
