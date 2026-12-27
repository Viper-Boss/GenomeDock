// SPDX-License-Identifier: AGPL-3.0-only
import { describe, it, expect } from 'vitest'
import {
  endpoint,
  customModel,
  requestBody,
  catalogOk,
  trustedConnection,
  type Catalog,
  type Config,
} from './providers'
const list: Catalog = {
  offline: false,
  providers: [
    {
      id: 'openai',
      models: ['gpt-5.4-mini'],
      requires_key: true,
      endpoint: 'https://api.openai.com/v1/responses',
    },
    {
      id: 'deepseek',
      models: ['deepseek-flash'],
      requires_key: true,
      endpoint: 'https://api.deepseek.com/chat/completions',
    },
    { id: 'ollama', models: ['qwen3:4b'], requires_key: false, endpoint: 'http://127.0.0.1:11434/api/chat' },
  ],
}
const config: Config = { provider: 'deepseek', model: 'deepseek-flash', apiKey: 'example-only' }
describe('assistant provider controls', () => {
  it('requires a trusted origin for keys and rejects a divergent registry', () => {
    expect(catalogOk(list)).toBe(true)
    expect(
      catalogOk({
        ...list,
        providers: list.providers.map((p) => ({ ...p, endpoint: 'https://example.invalid' })),
      }),
    ).toBe(false)
    for (const uri of ['http://localhost.evil.invalid', 'http://10.11.1.2', 'file:///'])
      expect(trustedConnection(false, new URL(uri))).toBe(false)
    for (const uri of ['http://localhost:3888', 'http://127.0.0.1', 'https://example.invalid'])
      expect(trustedConnection(false, new URL(uri))).toBe(true)
    expect(requestBody(config, ['jobs'], list, false)).toBe(null)
    expect(requestBody(config, ['jobs'], { ...list, offline: true }, true)).toBe(null)
  })
  it('uses no free text, file identifiers, transcript or context', () => {
    const extended = { ...config, prompt: 'private', files: ['private'], path: '/private/home' }
    expect(requestBody(extended, ['chart', 'pdf'], list, true)).toEqual({
      provider: 'deepseek',
      model: 'deepseek-flash',
      api_key: 'example-only',
      signals: ['chart', 'pdf'],
    })
    const ollama: Config = { provider: 'ollama', model: 'qwen3:4b', apiKey: '' }
    expect(requestBody(ollama, ['chart'], list, true)).toEqual({
      provider: 'ollama',
      model: 'qwen3:4b',
      signals: ['chart'],
    })
    expect(requestBody({ ...ollama, apiKey: 'example' }, ['chart'], list, true)).toBeNull()
    expect(requestBody(ollama, ['chart'], { ...list, offline: true }, true)).toBeNull()
    expect(requestBody(config, ['any string' as 'jobs'], list, true)).toBeNull()
    expect(requestBody(config, ['jobs', 'jobs'], list, true)).toBeNull()
  })
})

describe('custom credentials', () => {
  const personal = { ...list, custom_available: true }
  const custom: Config = {
    ...config,
    provider: 'custom',
    baseUrl: 'https://ai.example.org/v1',
    model: 'org/name:small',
  }
  it('canonicalizes only public HTTPS-shaped endpoints', () => {
    for (const invalid of [
      'http://localhost:3000',
      'https://127.0.0.1',
      'https://[::1]/v1',
      'https://user@example.org',
      'https://test.lan',
      'https://example.org?a=b',
      'https://example.org/../any',
      'https://example.org:3000',
      'https://example.org/v1#x',
      'https://example.org/%2fsecret',
      'https://example.org//x',
      'https://example.org/v1\n',
    ]) {
      expect(endpoint(invalid), invalid).toBe('')
      expect(requestBody({ ...custom, baseUrl: invalid }, ['files'], personal, true)).toBeNull()
    }
    expect(endpoint(custom.baseUrl!)).toEqual('https://ai.example.org/v1/chat/completions')
    expect(endpoint('https://AI.example.org:443/v1/chat/completions/')).toEqual(endpoint(custom.baseUrl!))
    expect(customModel('a//b')).toBe(false)
    expect(customModel('a/../b')).toBe(false)
  })
  it('keeps credentials out of the model identifier and the URL', () => {
    for (const value of [
      custom.apiKey,
      'org/' + custom.apiKey,
      'vendor-' + custom.apiKey.toUpperCase(),
      'sk-' + 'not-a-real-credential',
      'github_pat_' + 'not-a-real-credential',
    ]) {
      expect(requestBody({ ...custom, model: value }, ['chart'], personal, true)).toBeNull()
      expect(
        requestBody({ ...custom, baseUrl: custom.baseUrl + '/' + value }, ['chart'], personal, true),
      ).toBeNull()
    }
    expect(requestBody({ ...custom, apiKey: 'short', model: 'short' }, ['chart'], personal, true)).toBeNull()
    expect(
      requestBody(
        { ...custom, apiKey: 'short', baseUrl: custom.baseUrl + '/short/v1' },
        ['chart'],
        personal,
        true,
      ),
    ).toBeNull()
  })
  it('does not copy keys or targets between providers', () => {
    expect(requestBody({ ...config, baseUrl: custom.baseUrl }, ['files'], personal, true)).toBeNull()
    expect(requestBody(custom, ['pdf'], list, true)).toBeNull()
    expect(requestBody(custom, ['pdf'], personal, false)).toBeNull()
    expect(requestBody(custom, ['pdf'], personal, true)).toEqual({
      provider: 'custom',
      model: custom.model,
      api_key: custom.apiKey,
      base_url: custom.baseUrl,
      signals: ['pdf'],
    })
  })
})
