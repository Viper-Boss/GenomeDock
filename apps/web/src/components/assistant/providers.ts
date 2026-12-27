// SPDX-License-Identifier: AGPL-3.0-only
import { phrases, type Step } from './intent'
import { menus, type Goal } from './guidance'

export type Vendor = 'openai' | 'deepseek' | 'ollama'
export type Service = Vendor | 'custom'
export type Provider = { id: Vendor; endpoint: string; requires_key: boolean; models: string[] }
export type Config = { provider: Service; model: string; apiKey: string; baseUrl?: string }
export type Catalog = { custom_available?: boolean; offline: boolean; providers: Provider[] }
export const names: Record<Service, string> = {
  custom: 'Custom API',
  openai: 'OpenAI',
  deepseek: 'DeepSeek',
  ollama: 'Ollama',
}
const endpoints: Record<Vendor, string> = {
  openai: 'https://api.openai.com/v1/responses',
  deepseek: 'https://api.deepseek.com/chat/completions',
  ollama: 'http://127.0.0.1:11434/api/chat',
}
export function providerEndpoint(id: Vendor) {
  return endpoints[id]
}
export function sensitiveField(s: string, key = '') {
  if (/\b(?:sk[-_]|gh[pousr]_|github_pat_)[\w.-]{8,}/i.test(s)) return true
  const candidate = s.toLowerCase(),
    secret = key.toLowerCase()
  return (
    !!secret && (candidate.split('/').includes(secret) || (secret.length >= 8 && candidate.includes(secret)))
  )
}
export function endpoint(url: string) {
  // The service also validates the host after a bounded DNS lookup. The chat
  // never resolves the host just to preview a target.
  if (!url || sensitiveField(url) || url.length > 512 || /[^\x21-\x7e]/.test(url)) return ''
  const parsed = /^https:\/\/([a-zA-Z0-9.-]+)(?::443)?(\/[a-zA-Z0-9._~/-]*)?$/.exec(url)
  if (!parsed) return ''
  const host = parsed[1].toLowerCase()
  const labels = host.split('.')
  if (
    host.length > 253 ||
    labels.length < 2 ||
    labels.some((s) => !s || s.length > 63 || s.startsWith('-') || s.endsWith('-')) ||
    !/^[a-z]{2,63}$/i.test(labels[labels.length - 1]) ||
    /\.(?:local|localhost|localdomain|intranet|invalid|test|lan|internal|home|onion|arpa)$/.test(host)
  )
    return ''
  const path = parsed[2] || ''
  if (path.includes('//') || path.split('/').some((x) => x === '.' || x === '..')) return ''
  const clean = path.replace(/\/$/, '')
  return 'https://' + host + clean + (clean.endsWith('/chat/completions') ? '' : '/chat/completions')
}
export function customModel(s: string) {
  return (
    !sensitiveField(s) &&
    /^[A-Za-z0-9][A-Za-z0-9._:/-]{0,127}$/.test(s) &&
    !s.split('/').some((p) => !p || p === '.' || p === '..')
  )
}
export function trustedConnection(
  desktop: boolean,
  address: Pick<Location, 'protocol' | 'hostname'> = window.location,
): boolean {
  return (
    desktop ||
    address.protocol === 'https:' ||
    (address.protocol === 'http:' && ['127.0.0.1', '[::1]', 'localhost'].includes(address.hostname))
  )
}
export function catalogOk(c: Catalog) {
  return (
    c &&
    typeof c.offline === 'boolean' &&
    Array.isArray(c.providers) &&
    c.providers.length === 3 &&
    new Set(c.providers.map((p) => p?.id)).size === 3 &&
    c.providers.every(
      (p) =>
        p &&
        Object.prototype.hasOwnProperty.call(endpoints, p.id) &&
        endpoints[p.id] === p.endpoint &&
        p.requires_key === (p.id !== 'ollama') &&
        Array.isArray(p.models) &&
        p.models.length > 0 &&
        p.models.every((m: string) => typeof m === 'string' && /^[a-z0-9.:-]{1,48}$/.test(m)),
    )
  )
}
export function validConfig(config: Config, list: Catalog, secure: boolean) {
  if (!catalogOk(list) || list.offline) return false
  if (config.provider === 'custom')
    return (
      list.custom_available === true &&
      secure &&
      !sensitiveField(config.model, config.apiKey) &&
      !sensitiveField(config.baseUrl || '', config.apiKey) &&
      !!endpoint(config.baseUrl || '') &&
      customModel(config.model) &&
      /^[a-zA-Z0-9_.-]{1,512}$/.test(config.apiKey)
    )
  if (config.baseUrl) return false
  const vendor = list.providers.find((p) => p.id === config.provider)
  if (!vendor?.models.includes(config.model)) return false
  if (vendor.requires_key) return secure && /^[a-zA-Z0-9_.-]{1,512}$/.test(config.apiKey)
  return config.apiKey === ''
}
// Construct this from the code list, never a conversation object. Avoid accidental
// serialization of labels or local selection state, including on the local hop.
export function requestBody(config: Config, steps: Step[], list: Catalog, secure: boolean, goal?: Goal) {
  if (
    !validConfig(config, list, secure) ||
    !Array.isArray(steps) ||
    !steps.length ||
    steps.length > 6 ||
    new Set(steps).size !== steps.length ||
    !steps.every((k) => typeof k === 'string' && Object.prototype.hasOwnProperty.call(phrases, k))
  )
    return null
  if (
    goal !== undefined &&
    (!Object.prototype.hasOwnProperty.call(menus, goal) ||
      steps.length !== menus[goal].length ||
      steps.some((id, i) => id !== menus[goal][i]))
  )
    return null
  return {
    ...(goal ? { goal } : {}),
    provider: config.provider,
    model: config.model,
    ...(config.provider === 'custom' ? { base_url: config.baseUrl } : {}),
    ...(config.provider === 'ollama' ? {} : { api_key: config.apiKey }),
    signals: steps.slice(),
  }
}
