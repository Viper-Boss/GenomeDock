// SPDX-License-Identifier: AGPL-3.0-only
import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { i18n } from '../i18n'
import PathPicker from './PathPicker.vue'

const mocks = vi.hoisted(() => ({
  post: vi.fn(),
  isTauri: vi.fn(),
  pickFiles: vi.fn(),
  pickDirectory: vi.fn(),
}))
vi.mock('../utils/desktop', () => mocks)
vi.mock('../api/client', () => ({ api: { post: mocks.post } }))
enableAutoUnmount(afterEach)
beforeEach(() => {
  vi.resetAllMocks()
  mocks.isTauri.mockReturnValue(false)
  i18n.global.locale.value = 'zh-CN'
})

const dir = '/nas/合成目录?private'
const entry = (name: string) => ({ path: dir + '/' + name, name, is_dir: false, size: 12 })
const a = entry('A.fa')
const b = entry('B.FA')
const other = entry('ignored.vcf')
const listing = { path: dir, parent: null, entries: [a, b, other] }
const confirm = '.mf .primary'
const manual = '#picker-path'
const discover = '.mb button:nth-of-type(2)'
const mountPicker = (props = {}) => mount(PathPicker, { props, global: { plugins: [i18n] } })
async function render(props = { multiple: false, filterExt: ['fa'] }) {
  mocks.post.mockResolvedValueOnce(listing).mockResolvedValueOnce(listing.entries)
  const w = mountPicker(props)
  await flushPromises()
  return w
}

it('requires an explicit single pick after discovery, filters incompatible files and keeps paths in POST bodies', async () => {
  const w = await render()
  await w.get('.entry').trigger('keydown.enter')
  await w.get(discover).trigger('click')
  await flushPromises()
  expect(mocks.post.mock.calls).toEqual([
    ['/api/v1/fs/browse', { path: null }, expect.any(AbortSignal)],
    ['/api/v1/fs/discover', { path: dir, max_depth: 4 }, expect.any(AbortSignal)],
  ])
  expect(w.get(confirm).attributes('disabled')).toBeDefined()
  expect(w.text()).not.toContain(other.name)
  expect(w.find('input:checked').exists()).toBe(false)
  const radios = w.findAll('input[type=radio]')
  expect(radios).toHaveLength(2)
  expect(radios[0].attributes('name')).toBe(radios[1].attributes('name'))
  await radios[0].setValue()
  await radios[1].setValue()
  expect(w.findAll('input:checked')).toHaveLength(1)
  expect(w.get('.mf [role=status]').text()).toBe('已选 1 项')
  await w.get(confirm).trigger('click')
  expect(w.emitted('pick')).toEqual([[[b.path]]])
  expect(w.emitted('close')).toHaveLength(1)
})

it('replaces a radio selection with manual input and never restores a hidden selection when the input is cleared', async () => {
  const w = await render()
  await w.get(discover).trigger('click')
  await flushPromises()
  await w.get('input[type=radio]').setValue()
  await w.get(manual).setValue(' /private/chosen.fa ')
  expect(w.find('input:checked').exists()).toBe(false)
  await w.get(manual).setValue('')
  expect(w.get(confirm).attributes('disabled')).toBeDefined()
  await w.get(manual).setValue(' /private/chosen.fa ')
  await w.get(confirm).trigger('click')
  expect(w.emitted('pick')).toEqual([[['/private/chosen.fa']]])
  expect(mocks.post).toHaveBeenCalledTimes(2)
})

it('returns from discovery to the same folder and replaces manual input via Space in single mode', async () => {
  const w = await render()
  await w.get(discover).trigger('click')
  await flushPromises()
  await w.get('input[type=radio]').setValue()
  mocks.post.mockResolvedValueOnce(listing)
  await w.get(discover).trigger('click')
  await flushPromises()
  expect(mocks.post).toHaveBeenLastCalledWith('/api/v1/fs/browse', { path: dir }, expect.any(AbortSignal))
  expect(w.get(confirm).attributes('disabled')).toBeDefined()
  await w.get(manual).setValue('/private/from-paste.fa')
  await w.get('.entry').trigger('keydown.space')
  expect((w.get(manual).element as HTMLInputElement).value).toBe('')
  await w.get(confirm).trigger('click')
  expect(w.emitted('pick')).toEqual([[[a.path]]])
})

it('still supports a checkbox subset and manual additions in multi-file mode', async () => {
  const w = await render({ multiple: true, filterExt: ['fa'] })
  await w.get(discover).trigger('click')
  await flushPromises()
  expect(w.findAll('input[type=checkbox]:checked')).toHaveLength(2)
  await w.get('input[type=checkbox]').setValue(false)
  await w.get(manual).setValue('/extra.fa')
  await w.get(confirm).trigger('click')
  expect(w.emitted('pick')).toEqual([[[b.path, '/extra.fa']]])
})

it('allows ZIP selection by browsing without offering genome-only discovery', async () => {
  const zip = entry('copy.ZIP')
  mocks.post.mockResolvedValueOnce({ ...listing, entries: [zip] })
  const w = mountPicker({ multiple: false, filterExt: ['zip'] })
  await flushPromises()
  expect(w.find(discover).exists()).toBe(false)
  await w.get('.entry').trigger('click')
  await w.get(confirm).trigger('click')
  expect(w.emitted('pick')).toEqual([[[zip.path]]])
})

it.each(['', '/other'])('preserves folder mode with optional manual override %s', async (path) => {
  mocks.post.mockResolvedValueOnce(listing)
  const w = mountPicker({ mode: 'dir' })
  await flushPromises()
  expect(w.find(discover).exists()).toBe(false)
  expect(w.find('.entry').exists()).toBe(false)
  await w.get(manual).setValue(path)
  await w.get(confirm).trigger('click')
  expect(w.emitted('pick')).toEqual([[[path || dir]]])
})

it('keeps native single file filters and folder cancellation separate from NAS browsing', async () => {
  mocks.isTauri.mockReturnValue(true)
  mocks.pickFiles.mockResolvedValueOnce([b.path])
  mocks.pickDirectory.mockResolvedValueOnce(null)
  const file = mountPicker({ multiple: false, filterExt: ['fa'] })
  const folder = mountPicker({ mode: 'dir' })
  await flushPromises()
  expect(mocks.pickFiles).toHaveBeenCalledExactlyOnceWith(false, [{ name: 'Genome', extensions: ['fa'] }])
  expect(file.emitted('pick')).toEqual([[[b.path]]])
  expect(folder.emitted('pick')).toEqual([[[]]])
  expect(folder.emitted('close')).toHaveLength(1)
  expect(mocks.post).not.toHaveBeenCalled()
})
