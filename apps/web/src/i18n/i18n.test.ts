import { describe, expect, it } from 'vitest'
import zh from './zh-CN'
import en from './en'

function keys(o: any, prefix = ''): string[] {
  return Object.entries(o).flatMap(([k, v]) => (typeof v === 'object' ? keys(v, prefix + k + '.') : [prefix + k]))
}

describe('i18n', () => {
  it('zh-CN and en have identical keys', () => {
    expect(keys(en).sort()).toEqual(keys(zh).sort())
  })
})

describe('i18n messages compile', () => {
  it('every message renders without syntax errors in both locales', async () => {
    const { i18n } = await import('./index')
    for (const loc of ['zh-CN', 'en'] as const) {
      i18n.global.locale.value = loc
      for (const k of keys(zh)) {
        const out = i18n.global.t(k, { n: 1, bytes: '1 B', time: '00:01', build: 'GRCh38' })
        expect(typeof out).toBe('string')
        expect(out).not.toBe(k)
      }
    }
  })
})
