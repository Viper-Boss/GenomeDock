// SPDX-License-Identifier: AGPL-3.0-only
import { describe, it, expect } from 'vitest'
import { interpret } from './intent'
import { checkedSuggestions, nextSteps, titles, type Goal } from './guidance'
import { requestBody, type Catalog } from './providers'

describe('suggestions', () => {
  for (const key of Object.keys(titles) as Goal[]) {
    it('binds both languages and the exact menu for ' + key, () => {
      const services: Catalog = {
        offline: false,
        custom_available: true,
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
          {
            id: 'ollama',
            models: ['qwen3:4b'],
            requires_key: false,
            endpoint: 'http://127.0.0.1:11434/api/chat',
          },
        ],
      }
      const menu = nextSteps(key)
      const config = { provider: 'ollama', model: 'qwen3:4b', apiKey: '' } as const
      for (const q of titles[key]) expect(interpret(q), q).toEqual({ goal: key })
      const body = requestBody(config, menu, services, true, key)
      expect(body).toEqual({ provider: 'ollama', model: 'qwen3:4b', goal: key, signals: menu })
      expect(requestBody(config, menu.slice(1), services, true, key)).toBeNull()
      expect(requestBody(config, menu, services, true, 'private' as Goal)).toBeNull()
      expect(checkedSuggestions({ actions: [menu[1], menu[0]] }, key)).toEqual([menu[1], menu[0]])
      for (const reply of [
        null,
        {},
        { actions: menu },
        { actions: [menu[0], menu[0]] },
        { actions: [] },
        { actions: 'files' },
        { actions: ['unknown'] },
        { actions: [menu[1]], prompt: 'text' },
        { actions: [{ file: menu[1] }] },
      ])
        expect(checkedSuggestions(reply, key)).toBeNull()
    })
  }
  it.each(['帮我选下一步', '刚拿到测序数据，先做什么', 'where do I start?', 'what should I do next?'])(
    'answers %s as advice',
    (q) => expect(interpret(q)).toEqual({ goal: 'first_steps' }),
  )
  it.each([
    '建议我删除文件',
    '推荐我上传报告',
    '不要给建议',
    '下一步怎么诊断',
    '建议我怎么处理 https://example.org/data',
    '建议我处理 rs123456',
    'what should I delete?',
  ])('keeps prohibited or identifying content out of the menu for %s', (q) =>
    expect(interpret(q).goal).toBeUndefined(),
  )
})
