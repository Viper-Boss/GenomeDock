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
let desktopGeneration = 0
const unauthorizedHandlers = new Set<() => void>()
let sessionEpoch = 0
let session = new AbortController()
let channel: BroadcastChannel | undefined
let signedOut = false
let serverSession = false

// A different tab can obtain a fresh cookie before our next SSE reconnect.
// Keep this tab locked until its own successful login. Never send cookies,
// account details, filenames or session identifiers between tabs.
export function requiresSignIn() {
  return signedOut
}

function watchSignOut() {
  serverSession = true
  if (channel || typeof window.BroadcastChannel !== 'function') return
  try {
    const current = new window.BroadcastChannel('genomedock.logout.v1')
    channel = current
    current.onmessage = ({ data }) => {
      if (channel !== current || data !== 'signed-out') return
      signedOut = true
      invalidateSession()
      unauthorized()
    }
  } catch {
    // A browser may disable same-origin channels. HTTP and SSE still enforce 401.
  }
}

function authResult(method: string, path: string, data: unknown) {
  if (isTauri() || !path.startsWith('/api/v1/auth/') || !data || typeof data !== 'object') return
  const reply = data as { ok?: boolean; authenticated?: boolean; mode?: string }
  if (method === 'GET' && path === '/api/v1/auth/status' && reply.mode === 'server' && reply.authenticated === true) {
    watchSignOut()
  } else if (method === 'POST' && reply.ok === true) {
    if (path === '/api/v1/auth/logout') {
      signedOut = true
      try {
        channel?.postMessage('signed-out')
      } catch {
        // Even if the notification fails, the server has ended this session.
      }
      invalidateSession()
    } else if (path === '/api/v1/auth/login' || path === '/api/v1/auth/setup') {
      // Close the previous channel, discarding any delayed signal for an old login.
      invalidateSession()
      signedOut = false
      watchSignOut()
    }
  }
}

// Ignore both successes and errors from an older browser session.
export function invalidateSession() {
  sessionEpoch++
  serverSession = false
  if (channel) {
    channel.onmessage = null
    channel.close()
    channel = undefined
  }
  const previous = session
  session = new AbortController()
  previous.abort()
}

function checkSession(epoch: number, login = false) {
  if (sessionEpoch !== epoch || (signedOut && !login)) {
    throw new ApiError(401, {
      code: 'SESSION_ENDED',
      message_zh: '会话已结束',
      message_en: 'This session has ended',
      retryable: false,
    })
  }
}

function unauthorized() {
  // A 401 can arrive just before the tab's logout notification. The stale
  // page must not immediately authenticate itself using a replacement cookie.
  if (serverSession) signedOut = true
  unauthorizedHandlers.forEach((handler) => handler())
}

export function onUnauthorized(fn: () => void) {
  unauthorizedHandlers.add(fn)
  return () => unauthorizedHandlers.delete(fn)
}

// The desktop reconnect page ends the old session first. Never reset the
// browser's signed-out state, or replay a request made on the old connection.
export function resetDesktopConnection(): void {
  if (!isTauri()) return
  desktopGeneration++
  ready = null
  base = ''
  token = null
}

// The WebView may start before Tauri has registered the local backend.
// Retry only this read-only IPC call, never a fetch or a submitted job.
async function initDesktop(generation: number) {
  const deadline = performance.now() + 4000
  for (const delay of [0, 100, 200, 400, 800, 1600]) {
    if (generation !== desktopGeneration || performance.now() + delay >= deadline) break
    if (delay) await new Promise<void>((resolve) => setTimeout(resolve, delay))
    const remaining = deadline - performance.now()
    if (generation !== desktopGeneration || remaining <= 0) break
    let timer: ReturnType<typeof setTimeout> | undefined
    let info: Awaited<ReturnType<typeof backendInfo>> | null
    try {
      info = await Promise.race([
        backendInfo(),
        new Promise<null>((resolve) => {
          timer = setTimeout(() => resolve(null), remaining)
        }),
      ])
    } catch {
      continue
    } finally {
      clearTimeout(timer)
    }
    // Match the shell's exact origin and token. A late IPC reply cannot
    // replace the credentials of a subsequent, successful initialization.
    if (generation !== desktopGeneration || performance.now() >= deadline) break
    if (typeof info?.base_url !== 'string' || typeof info.token !== 'string') break
    const port = /^http:\/\/127\.0\.0\.1:([1-9]\d{0,4})$/.exec(info.base_url)?.[1]
    if (!port || Number(port) > 65535 || !/^[a-f0-9]{64}$/.test(info.token)) break
    base = info.base_url
    token = info.token
    return
  }
  throw new ApiError(0, {
    code: 'DESKTOP_INIT',
    message_zh: '桌面本地服务尚未就绪，请稍后重试。',
    message_en: 'The local desktop service is not ready. Please try again shortly.',
    retryable: true,
  })
}

export function init(): Promise<void> {
  if (ready) return ready
  if (!isTauri()) {
    ready = Promise.resolve()
    return ready
  }
  const generation = desktopGeneration
  ready = initDesktop(generation).catch((error) => {
    if (generation === desktopGeneration) ready = null
    throw error
  })
  return ready
}

function headers(json: boolean): Record<string, string> {
  const h: Record<string, string> = { 'X-GenomeDock': '1' }
  if (json) h['Content-Type'] = 'application/json'
  if (token) h['Authorization'] = `Bearer ${token}`
  return h
}

export async function request<T>(method: string, path: string, body?: unknown, signal?: AbortSignal): Promise<T> {
  const epoch = sessionEpoch
  const login = method === 'POST' && (path === '/api/v1/auth/login' || path === '/api/v1/auth/setup')
  const privatePlan = method === 'POST' && path === '/api/v1/assistant/plan'
  const privateBody = login || privatePlan || (method === 'POST' && (
    path === '/api/v1/kinship' || path.startsWith('/api/v1/kinship/chip/') ||
    path === '/api/v1/fs/browse' || path === '/api/v1/fs/discover'
  ))
  await init()
  checkSession(epoch, login)
  let res: Response
  let text = ''

  // Respect a component's own cancel button and cancel even unowned requests
  // on logout. Older WebViews do not implement AbortSignal.any.
  const owner = session.signal
  const controller = new AbortController()
  const cancel = () => controller.abort()
  owner.addEventListener('abort', cancel)
  signal?.addEventListener('abort', cancel)
  if (signal?.aborted) cancel()
  try {
    res = await fetch(base + path, {
      method,
      signal: controller.signal,
      headers: headers(body !== undefined),
      body: body === undefined ? undefined : JSON.stringify(body),
      credentials: 'same-origin',
      // A proxy redirect must not replay API keys, family comparisons or
      // local paths, including while browsing for a file on a NAS.
      ...(privateBody ? { redirect: 'error', cache: 'no-store', referrer: '', referrerPolicy: 'no-referrer' } : {}),
    })
    checkSession(epoch, login)
    if (res.status === 401 && !path.startsWith('/api/v1/auth/')) unauthorized()
    text = await res.text()
  } catch {
    checkSession(epoch, login)
    throw new ApiError(0, {
      code: 'OFFLINE',
      message_zh: '无法连接到 GenomeDock 服务',
      message_en: 'Cannot reach the GenomeDock service',
      retryable: true,
    })
  } finally {
    signal?.removeEventListener('abort', cancel)
    owner.removeEventListener('abort', cancel)
  }
  checkSession(epoch, login)
  // A proxy can echo request data even in a structured error. Keep only
  // the status for the chat UI, never the remote message or detail.
  if (privatePlan && !res.ok) {
    throw new ApiError(res.status, {
      code: 'HTTP_' + res.status,
      message_zh: '生成计划失败，请检查服务状态和 API 设置。',
      message_en: 'Planning failed. Check service status and API settings.',
      retryable: false,
    })
  }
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
        // Legacy API versions used a few fixed English errors. Arbitrary
        // proxy bodies and exception strings can include paths or cookies.
        detail: !res.ok && /^Failed to (?:remove|start|cancel|pause|resume|retry) download[.]?$/u.test(text.trim())
          ? text.trim() : undefined,
      })
    }
  }
  if (!res.ok) {
    throw new ApiError(res.status, data && typeof data === 'object' && 'message_en' in data
      ? data as ApiErrorBody
      : { code: 'HTTP_' + res.status, message_zh: '请求失败', message_en: 'Request failed', retryable: true })
  }
  authResult(method, path, data)
  return data as T
}

export async function requestText(path: string): Promise<string> {
  const epoch = sessionEpoch
  await init()
  checkSession(epoch)
  let res: Response
  try {
    res = await fetch(base + path, {
      method: 'GET',
      signal: session.signal,
      headers: headers(false),
      credentials: 'same-origin',
    })
  } catch {
    checkSession(epoch)
    throw new ApiError(0, {code: 'OFFLINE', message_zh: '无法加载报告内容', message_en: 'Failed to load report content', retryable: true})
  }
  checkSession(epoch)
  if (res.status === 401 && !path.startsWith('/api/v1/auth/')) unauthorized()
  if (!res.ok) {
    throw new ApiError(res.status, {
      code: 'HTTP_' + res.status,
      message_zh: '无法加载报告内容',
      message_en: 'Failed to load report content',
      retryable: false,
    })
  }
  const text = await res.text().catch((error) => {
    checkSession(epoch)
    throw error
  })
  checkSession(epoch)
  return text
}

export const api = {
  get: <T>(p: string, signal?: AbortSignal) => request<T>('GET', p, undefined, signal),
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
  if (signedOut) return () => {}
  let stopped = false
  let wake: (() => void) | undefined
  let ctrl: AbortController | null = null
  const owner = session.signal
  const stop = () => {
    stopped = true
    owner.removeEventListener('abort', stop)
    ctrl?.abort()
    wake?.()
  }
  owner.addEventListener('abort', stop)
  let delay = 1000
  const loop = async () => {
    try {
      await init()
    } catch {
      if (!stopped) {
        stop()
        onState?.(false)
      }
      return
    }
    while (!stopped) {
      ctrl = new AbortController()
      try {
        const res = await fetch(base + '/api/v1/events', { headers: headers(false), credentials: 'same-origin', signal: ctrl.signal })
        if (stopped) return
        if (res.status === 401) {
          stop()
          onState?.(false)
          unauthorized()
          return
        }
        if (!res.ok || !res.body) throw new Error('HTTP ' + res.status)
        onState?.(true)
        delay = 1000
        const reader = res.body.getReader()
        const dec = new TextDecoder()
        let buf = ''
        while (!stopped) {
          const { value, done } = await reader.read()
          if (stopped) return
          if (done) break
          buf += dec.decode(value, { stream: true })
          let idx
          while (!stopped && (idx = buf.indexOf('\n\n')) >= 0) {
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
      if (stopped) return
      onState?.(false)
      if (stopped) return
      await new Promise<void>((resolve) => {
        const timer = setTimeout(resolve, delay)
        wake = () => {
          clearTimeout(timer)
          resolve()
        }
      })
      wake = undefined
      delay = Math.min(delay * 2, 15000)
    }
  }
  loop()
  return stop
}

let seq = 0
export function requestId(): string {
  seq += 1
  return `${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 10)}-${seq}`
}
