// SPDX-License-Identifier: AGPL-3.0-only
import { afterEach, expect, it } from 'vitest'
import { enableAutoUnmount, mount } from '@vue/test-utils'
import { i18n } from '../i18n'
import ArchiveNameHint from './ArchiveNameHint.vue'
import { sumsBasename } from './packChecksums'
import { selectedOutput } from './portableCheck'

const lang = i18n.global.locale.value
const hint = '[data-archive-hint]'
const action = '[data-archive-rename]'
enableAutoUnmount(afterEach)
afterEach(() => {
  i18n.global.locale.value = lang
})

function show(name: string, directory = '', cram = false) {
  return mount(ArchiveNameHint, { props: { name, directory, cram }, global: { plugins: [i18n] } })
}

it.each(['', '   ', '/', '/local/# [1]/', 'C:\\', 'C:/local/演示', 'D:\\local\\'])(
  'stays quiet for portable names in a supported or default location %s',
  (directory) => {
    expect(show('样例 1+(2).zip', directory).find(hint).exists()).toBe(false)
    expect(show('test_1.reads.cram', directory, true).find(hint).exists()).toBe(false)
  },
)

it.each(['private #1', 'private[1]', 'private\u200d', 'private\u0003', 'private\ufe0f', 'private/dir'])(
  'offers a safe alternative only on demand, without repeating the private value',
  async (stem) => {
    i18n.global.locale.value = 'zh-CN'
    for (const cram of [false, true]) {
      const name = stem + (cram ? '.cram' : '.zip')
      const w = show(name, 'D:\\sensitive', cram)
      expect(w.html()).not.toContain('private')
      expect(w.html()).not.toContain('sensitive')
      expect(w.get('[role=status]').text()).toContain('换机')
      expect(w.get(action).text()).toBe('使用兼容名称')
      expect(w.get(action).attributes('type')).toBe('button')
      expect(w.emitted('choose')).toBeUndefined()
      await w.get(action).trigger('click')
      const suggestion = w.emitted('choose')![0][0] as string
      const path = 'D:\\sensitive\\' + suggestion
      expect(sumsBasename(path, cram)).toBe(suggestion)
      expect(
        selectedOutput(path, {
          name: suggestion,
          sha256: 'a'.repeat(64),
          index_sha256: cram ? 'b'.repeat(64) : null,
        }),
      ).toBeNull()
      expect(w.props('name')).toBe(name)
      await w.setProps({ name: suggestion })
      expect(w.find(hint).exists()).toBe(false)
    }
  },
)

it('separates directory issues and updates after an explicit rename', async () => {
  i18n.global.locale.value = 'en'
  const w = show('example[#].zip', '/sensitive:run')
  expect(w.text()).toContain('SHA256SUMS.txt')
  expect(w.text()).toContain('different output folder')
  await w.get(action).trigger('click')
  await w.setProps({ name: w.emitted('choose')![0][0] as string })
  for (const directory of ['/sensitive:run', '\\\\host\\sensitive', '/sensitive\u200b', '/sensitive\nrun']) {
    await w.setProps({ directory })
    expect(w.find(action).exists()).toBe(false)
    expect(w.text()).toContain('different output folder')
    expect(w.text()).not.toContain('file name')
    expect(w.html()).not.toContain('sensitive')
  }
  await w.setProps({ directory: '/sensitive' })
  expect(w.find(hint).exists()).toBe(false)
})
