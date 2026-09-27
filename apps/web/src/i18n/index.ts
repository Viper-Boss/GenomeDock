// SPDX-License-Identifier: AGPL-3.0-only
import { createI18n } from 'vue-i18n'
import zh from './zh-CN'
import en from './en'

function initialLocale(): 'zh-CN' | 'en' {
  try {
    const saved = localStorage.getItem('gd.lang')
    if (saved === 'en' || saved === 'zh-CN') return saved
  } catch {
    /* storage unavailable */
  }
  return navigator.language?.toLowerCase().startsWith('zh') ? 'zh-CN' : 'en'
}

export const i18n = createI18n({
  legacy: false,
  locale: initialLocale(),
  fallbackLocale: 'zh-CN',
  messages: { 'zh-CN': zh, en },
})

export function setLocale(l: 'zh-CN' | 'en') {
  i18n.global.locale.value = l
  document.documentElement.lang = l
  try {
    localStorage.setItem('gd.lang', l)
  } catch {
    /* ignore */
  }
}
