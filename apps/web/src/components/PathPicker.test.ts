// SPDX-License-Identifier: AGPL-3.0-only
import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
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

const reads = {
  maxFiles: 2,
  filterExt: ['fq', 'fastq', 'gz'],
  allowedSuffixes: ['.fastq', '.fastq.gz', 'fq', 'fq.gz'],
}
const good = [entry('Read 1.FASTQ.GZ'), entry('Read 2.fq.gz'), entry('Third.fastq')]
const bad = [entry('other.bam.gz'), entry('hidden.vcf.gz'), entry('fastq.gz.txt')]
const clear = '[data-picker-clear]'
const retry = '[data-picker-retry]'
const warning = '[data-picker-limit]'

describe('opt-in desktop paths', () => {
  const open = '[data-test="local-path-open"]'
  const input = '[data-test="local-path-input"]'
  const error = '[data-test="local-path-error"]'
  const use = '[data-test="local-path-confirm"]'
  const cancel = '[data-test="local-path-cancel"]'
  const options = { ...reads, allowLocalPaths: true }
  const one = 'C:\\本地 #1\\READ B.fastq.GZ'
  const two = 'd:/本地 %2/READ A.FQ'

  beforeEach(() => {
    mocks.isTauri.mockReturnValue(true)
    vi.spyOn(navigator, 'platform', 'get').mockReturnValue('Win32')
  })
  afterEach(() => vi.restoreAllMocks())

  it('waits for confirmation, preserves spelling and order, and supports quoted paths and CRLF', async () => {
    const w = mount(PathPicker, { props: options, attachTo: document.body, global: { plugins: [i18n] } })
    await flushPromises()
    expect(document.activeElement).toBe(w.get(open).element)
    expect(w.get(use).attributes('disabled')).toBeDefined()
    const text = w.get(input)
    await text.setValue('"' + one + '"\r\n' + two + '\r\n')
    await text.trigger('keydown.enter')
    expect(w.emitted('pick')).toBeUndefined()
    expect(w.get(use).attributes('disabled')).toBeUndefined()
    await w.get(use).trigger('click')
    expect(w.emitted('pick')).toEqual([[[one, two]]])
    expect(w.emitted('close')).toHaveLength(1)
    expect(w.find(input).exists()).toBe(false)
    expect(mocks.pickFiles).not.toHaveBeenCalled()
    expect(mocks.post).not.toHaveBeenCalled()
  })

  it('rejects every invalid list without exposing paths in messages or picking a subset', async () => {
    const w = mountPicker(options)
    for (const badPath of [
      ' ', '""', 'a.fq', 'C:read.fq', '/tmp/read.fq', 'https://sample/read.fq', 'file:///C:/read.fq',
      '\\\\server\\samples\\read.fq', '//server/sample/read.fq', '\\\\?\\C:\\read.fq', '\\\\.\\C:\\read.fq',
      'C:/NUL.fq', 'C:/con/READ.fq', 'C:/Lpt1.txt/READ.fq', 'C:/..\\read.fq', 'C:/read:extra.fq',
      'C:/test.\u0001/READ.fq', 'C:/a\tb.fq', 'C:/a\u202Eb.fq', 'C:/wrong.gz', 'C:/read.txt',
      '"' + two, two + '"', '"' + two + '" "' + one + '"', one.toLowerCase().replaceAll('\\', '/'),
      '\n' + two, 'C:/another.fq\n' + two,
    ]) {
      await w.get(input).setValue(one + '\n' + badPath)
      expect(w.get(use).attributes('disabled')).toBeDefined()
      expect(w.get(error).text()).not.toContain('本地 #1')
      await w.get(use).trigger('click')
    }
    expect(w.get(warning).text()).toContain('最多选择 2')
    expect(w.emitted('pick')).toBeUndefined()
    expect(mocks.post).not.toHaveBeenCalled()
    await w.get(input).setValue(two)
    expect(w.find(error).exists()).toBe(false)
    await w.get(cancel).trigger('click')
    expect(w.emitted('close')).toHaveLength(1)
  })

  it('clears pasted text on native cancel and accepts only a valid new selection', async () => {
    i18n.global.locale.value = 'en'
    mocks.pickFiles.mockResolvedValueOnce([]).mockRejectedValueOnce(new Error(one))
      .mockResolvedValueOnce(['C:/wrong.gz']).mockResolvedValueOnce([two, one])
    const w = mountPicker(options)
    await w.get(input).setValue(one)
    await w.get(open).trigger('click')
    await flushPromises()
    expect(w.get<HTMLTextAreaElement>(input).element.value).toBe('')
    expect(w.get(use).attributes('disabled')).toBeDefined()
    expect(w.emitted('close')).toBeUndefined()
    expect(w.emitted('pick')).toBeUndefined()
    await w.get(open).trigger('click')
    await flushPromises()
    expect(w.get(error).text()).toContain('Try again')
    expect(w.text()).not.toContain(one)
    await w.get(open).trigger('click')
    await flushPromises()
    expect(w.get(error).text()).toContain('.fastq.gz')
    expect(w.emitted('pick')).toBeUndefined()
    await w.get(open).trigger('click')
    await flushPromises()
    expect(w.emitted('pick')).toEqual([[[two, one]]])
    expect(w.emitted('close')).toHaveLength(1)
    expect(mocks.post).not.toHaveBeenCalled()
  })

  it('rejects excess single file paths, keeps long Unix paths and treats names as case-sensitive', async () => {
    vi.spyOn(navigator, 'platform', 'get').mockReturnValue('Linux x86_64')
    const file = '/demo/' + 'folder/'.repeat(55) + 'sample.FA'
    const w = mountPicker({ allowLocalPaths: true, multiple: false, filterExt: ['fa'] })
    await w.get(input).setValue(file + '\n' + file.toLowerCase())
    expect(w.get(warning).text()).toContain('最多选择 1')
    await w.get(input).setValue('/demo/ref.vcf')
    expect(w.get(error).text()).toContain('.fa')
    await w.get(input).setValue(file)
    await w.get(use).trigger('click')
    expect(w.emitted('pick')).toEqual([[[file]]])
    const pair = mountPicker({ allowLocalPaths: true, filterExt: ['fa'] })
    await pair.get(input).setValue(file + '\n' + file.toLowerCase())
    await pair.get(use).trigger('click')
    expect(pair.emitted('pick')).toEqual([[[file, file.toLowerCase()]]])
    expect(mocks.post).not.toHaveBeenCalled()
  })

  it('ignores a late response after Escape and blocks overlapping native dialogs', async () => {
    let resolve!: (paths: string[]) => void
    mocks.pickFiles.mockReturnValueOnce(new Promise((done) => (resolve = done)))
    const w = mountPicker(options)
    await w.get(open).trigger('click')
    await w.get(open).trigger('click')
    expect(mocks.pickFiles).toHaveBeenCalledTimes(1)
    await w.get('dialog').trigger('keydown', { key: 'Escape' })
    resolve([one])
    await flushPromises()
    expect(w.emitted('pick')).toBeUndefined()
    expect(w.emitted('close')).toHaveLength(1)
    expect(w.find(input).exists()).toBe(false)
    expect(mocks.post).not.toHaveBeenCalled()
  })

  it('discards the draft when desktop paste is revoked and never switches to the NAS picker', async () => {
    const w = mountPicker(options)
    await w.get(input).setValue(one)
    await w.setProps({ allowLocalPaths: false })
    expect(w.find(input).exists()).toBe(false)
    expect(w.emitted('close')).toHaveLength(1)
    await w.setProps({ allowLocalPaths: true })
    expect(w.find(input).exists()).toBe(false)
    expect(w.emitted('pick')).toBeUndefined()
    expect(mocks.pickFiles).not.toHaveBeenCalled()
    expect(mocks.post).not.toHaveBeenCalled()
  })

  it('does not enable local paste on a NAS even when the prop is supplied', async () => {
    mocks.isTauri.mockReturnValue(false)
    mocks.post.mockResolvedValueOnce(listing)
    const w = mountPicker(options)
    await flushPromises()
    expect(w.find(input).exists()).toBe(false)
    expect(w.find(manual).exists()).toBe(true)
    expect(mocks.post).toHaveBeenCalledTimes(1)
    expect(mocks.pickFiles).not.toHaveBeenCalled()
  })
})

it('never silently picks a partial discovery, and allows choosing a subset after a clear', async () => {
  const entries = [...good, ...bad]
  mocks.post.mockResolvedValueOnce({ ...listing, entries }).mockResolvedValueOnce(entries)
  const w = mountPicker(reads)
  await flushPromises()
  const rows = w.findAll('.entry')
  expect(rows[0].attributes('aria-disabled')).toBe('false')
  expect(rows[3].attributes('aria-disabled')).toBe('true')
  await rows[3].trigger('keydown.enter')
  expect(w.get(confirm).attributes('disabled')).toBeDefined()
  await w.get(discover).trigger('click')
  await flushPromises()
  const boxes = w.findAll('input[type=checkbox]')
  expect(boxes).toHaveLength(3)
  expect(w.findAll('input:checked')).toHaveLength(0)
  expect(w.get('.mf ' + warning).text()).toContain('未自动勾选')
  await w.get(manual).trigger('keydown.enter')
  expect(w.emitted('pick')).toBeUndefined()
  for (const box of boxes) await box.setValue(true)
  expect(w.get(warning).text()).toContain('最多选择 2')
  expect(w.get(confirm).attributes('disabled')).toBeDefined()
  await w.get(clear).trigger('click')
  expect(w.findAll('input:checked')).toHaveLength(0)
  expect(w.find(warning).exists()).toBe(false)
  await boxes[0].setValue(true)
  await boxes[2].setValue(true)
  await w.get(confirm).trigger('click')
  expect(w.emitted('pick')).toEqual([[[good[0].path, good[2].path]]])
})

it.each(['/', '\\'])(
  'displays discoverable names and their distinct relative directories using %s',
  async (sep) => {
    const root = sep === '/' ? '/test/long folder/' : 'D:\\test\\long folder'
    const name = 'sample.subset.01.Read.001.FASTQ.gz'
    const entries = ['A', 'B', ''].map((folder) => ({
      ...entry(name),
      path: [root.replace(/[\\/]$/, ''), folder, name].filter(Boolean).join(sep),
    }))
    mocks.post
      .mockResolvedValueOnce({ ...listing, path: root, entries: [entries[2]] })
      .mockResolvedValueOnce(entries)
    const w = mount(PathPicker, { props: reads, global: { plugins: [i18n] }, attachTo: document.body })
    await flushPromises()
    expect(w.get('.entry .identity').text()).toBe(name)
    await w.get(discover).trigger('click')
    await flushPromises()
    const rows = w.findAll('.entry .identity')
    expect(rows.map((row) => row.get('bdi').text())).toEqual([name, name, name])
    expect(rows.map((row) => (row.find('.muted').exists() ? row.get('.muted').text() : ''))).toEqual([
      'A',
      'B',
      '',
    ])
    expect(w.get('.list').text()).not.toContain(root)
    await w.get(clear).trigger('click')
    expect(document.activeElement).toBe(w.get('.entry input').element)
    await w.findAll('.entry input')[1].setValue(true)
    await w.get(confirm).trigger('click')
    expect(w.emitted('pick')).toEqual([[[entries[1].path]]])
  },
)

it('shows resolved destinations for aliases and never selects an incompatible target automatically', async () => {
  const alias = { ...good[0], path: dir + '/actual.fq.gz' }
  mocks.post.mockResolvedValueOnce(listing).mockResolvedValueOnce([alias, { ...good[1], path: bad[0].path }])
  const w = mountPicker(reads)
  await flushPromises()
  await w.get(discover).trigger('click')
  await flushPromises()
  expect(w.findAll('.entry')).toHaveLength(1)
  expect(w.get('.entry .identity').text()).toContain(alias.path)
  await w.get(confirm).trigger('click')
  expect(w.emitted('pick')).toEqual([[[alias.path]]])
})

it('guards mixed manual, keyboard and cross-folder selections even after a limit change', async () => {
  const folder = { ...entry('next'), is_dir: true }
  mocks.post.mockResolvedValueOnce({ ...listing, entries: [good[0], folder] })
  mocks.post.mockResolvedValueOnce({ ...listing, path: folder.path, entries: [good[1], good[2]] })
  const w = mountPicker(reads)
  await flushPromises()
  await w.get('.entry').trigger('keydown.space')
  await w.findAll('.entry')[1].trigger('keydown.enter')
  await flushPromises()
  await w.get('.entry').trigger('keydown.enter')
  await w.findAll('.entry')[1].trigger('click')
  expect(w.get(warning).text()).toContain('超限')
  await w.get(manual).trigger('keydown.enter')
  expect(w.emitted('pick')).toBeUndefined()
  await w.findAll('.entry')[1].trigger('click')
  await w.get(manual).setValue('/private/extra.fq.gz')
  expect(w.get(confirm).attributes('disabled')).toBeDefined()
  await w.get(manual).trigger('keydown.enter')
  expect(w.emitted('pick')).toBeUndefined()
  await w.get(clear).trigger('click')
  expect(w.get<HTMLInputElement>(manual).element.value).toBe('')
  await w.get(manual).setValue('/private/other.vcf.gz')
  expect(w.get('[role=alert]').text()).toContain('.fastq.gz')
  expect(w.get('[role=alert]').text()).not.toContain('private')
  await w.get(manual).trigger('keydown.enter')
  expect(w.emitted('pick')).toBeUndefined()
  await w.get(manual).setValue('/new.fq')
  await w.get('.entry').trigger('click')
  await w.setProps({ maxFiles: 1 })
  await w.get(manual).trigger('keydown.enter')
  expect(w.emitted('pick')).toBeUndefined()
  await w.get('.entry').trigger('click')
  await w.get(manual).trigger('keydown.enter', { isComposing: true })
  expect(w.emitted('pick')).toBeUndefined()
  await w.get(manual).trigger('keydown.enter')
  expect(w.emitted('pick')).toEqual([[['/new.fq']]])
  expect(w.emitted('close')).toHaveLength(1)
})

it('applies precise discovery filters before deciding whether to select automatically', async () => {
  mocks.post.mockResolvedValueOnce(listing).mockResolvedValueOnce([...bad, ...good.slice(0, 2)])
  const w = mountPicker(reads)
  await flushPromises()
  await w.get(discover).trigger('click')
  await flushPromises()
  expect(w.find(warning).exists()).toBe(false)
  expect(w.findAll('input:checked')).toHaveLength(2)
  await w.get(confirm).trigger('click')
  expect(w.emitted('pick')).toEqual([[[good[0].path, good[1].path]]])
})

it('keeps directory mode independent of file restrictions and never submits after cancellation', async () => {
  mocks.post.mockResolvedValueOnce(listing)
  const folder = mountPicker({ ...reads, mode: 'dir' })
  await flushPromises()
  await folder.get(manual).setValue('/chosen/folder')
  await folder.get(confirm).trigger('click')
  expect(folder.emitted('pick')).toEqual([[['/chosen/folder']]])
  mocks.post.mockResolvedValueOnce({ ...listing, entries: good })
  const files = mountPicker(reads)
  await flushPromises()
  for (const item of files.findAll('.entry')) await item.trigger('keydown.enter')
  await files.get('dialog').trigger('keydown', { key: 'Escape' })
  expect(files.emitted('close')).toHaveLength(1)
  expect(files.emitted('pick')).toBeUndefined()
})

it('rejects over-limit checks on desktop even if the limit changed while choosing', async () => {
  mocks.isTauri.mockReturnValue(true)
  let resolve!: (paths: string[]) => void
  mocks.pickFiles.mockReturnValueOnce(new Promise((done) => (resolve = done)))
  const w = mountPicker(reads)
  await w.setProps({ maxFiles: 1 })
  resolve(good.slice(0, 2).map((e) => e.path))
  await flushPromises()
  expect(w.get(warning).text()).toContain('1 个文件')
  expect(w.emitted('pick')).toBeUndefined()
  await w.setProps({ maxFiles: 0 })
  expect(w.get(warning).text()).not.toContain('null')
  mocks.pickFiles.mockResolvedValueOnce([])
  await w.get(retry).trigger('click')
  await flushPromises()
  expect(w.emitted('pick')).toEqual([[[]]])
  expect(w.emitted('close')).toHaveLength(1)
})

it('explains desktop rejection and retries the entire native selection without NAS calls', async () => {
  mocks.isTauri.mockReturnValue(true)
  i18n.global.locale.value = 'en'
  mocks.pickFiles
    .mockResolvedValueOnce(good.map((e) => e.path))
    .mockResolvedValueOnce([good[0].path, bad[0].path])
    .mockRejectedValueOnce(new Error('/private/failed'))
    .mockResolvedValueOnce([good[1].path])
  const w = mountPicker(reads)
  await flushPromises()
  expect(w.get(warning).text()).toContain('at most 2')
  expect(w.text()).not.toContain('private')
  expect(w.emitted('pick')).toBeUndefined()
  expect(w.emitted('close')).toBeUndefined()
  await w.get(retry).trigger('click')
  await flushPromises()
  expect(w.get('[role=alert]').text()).toContain('.fq.gz')
  await w.get(retry).trigger('click')
  await flushPromises()
  expect(w.get('[role=alert]').text()).toContain('Try again')
  expect(w.text()).not.toContain('private')
  expect(w.emitted('pick')).toBeUndefined()
  await w.get(retry).trigger('click')
  await flushPromises()
  expect(mocks.pickFiles).toHaveBeenLastCalledWith(true, [{ name: 'Genome', extensions: reads.filterExt }])
  expect(w.emitted('pick')).toEqual([[[good[1].path]]])
  expect(w.emitted('close')).toHaveLength(1)
  expect(mocks.post).not.toHaveBeenCalled()
})

it('keeps cancel accessible after an over-limit desktop choice and ignores late native responses', async () => {
  mocks.isTauri.mockReturnValue(true)
  mocks.pickFiles.mockResolvedValueOnce(good.map((e) => e.path))
  const w = mountPicker(reads)
  await flushPromises()
  expect(w.get(warning).text()).toContain('超限')
  await w.get('.mf button').trigger('click')
  expect(w.emitted('pick')).toBeUndefined()
  expect(w.emitted('close')).toHaveLength(1)
  let resolve!: (paths: string[]) => void
  mocks.pickFiles.mockReturnValueOnce(new Promise((done) => (resolve = done)))
  const late = mountPicker(reads)
  late.unmount()
  resolve([good[0].path])
  await flushPromises()
  expect(late.emitted('pick')).toBeUndefined()
  expect(late.emitted('close')).toBeUndefined()
})

it.each([0, -1, 1.5, Number.NaN, Number.POSITIVE_INFINITY])(
  'ignores non-positive or invalid limits %s',
  async (maxFiles) => {
    mocks.isTauri.mockReturnValue(true)
    mocks.pickFiles.mockResolvedValueOnce(good.map((e) => e.path))
    const w = mountPicker({ maxFiles })
    await flushPromises()
    expect(w.emitted('pick')).toEqual([[good.map((e) => e.path)]])
  },
)
