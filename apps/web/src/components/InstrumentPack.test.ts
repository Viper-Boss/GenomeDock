// SPDX-License-Identifier: AGPL-3.0-only
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { createPinia } from 'pinia'
import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { i18n } from '../i18n'
import { useLive } from '../stores/live'
import ConvertView from '../views/ConvertView.vue'
import PathPicker from './PathPicker.vue'

const mock = vi.hoisted(() => ({ get: vi.fn(), post: vi.fn(), push: vi.fn() }))
vi.mock('../api/client', () => ({ api: mock, requestId: () => 'ticket', errorText: String }))
vi.mock('vue-router', () => ({
  useRoute: () => ({ query: { kind: 'instrument_zip' } }),
  useRouter: () => ({ push: mock.push, replace: vi.fn() }),
}))
const previewURL = '/api/v1/instrument/preview'
const input = '/volume/private/demo-run'
const output = '/volume/private/demo-out'
const fingerprint = 'abcdef01'.repeat(8)
const summary = {
  files: 8,
  bytes: 4096,
  skipped: 3,
  estimated_output_bytes: 1048576,
  formats: { bcl: 2, 'bcl.gz': 1, cbcl: 1, fast5: 1, pod5: 1, blow5: 1, slow5: 1 },
  fingerprint,
}
const scan = '.instrument form'
const preview = '#instrument-summary'
const start = '#instrument-start'
const confirm = '#instrument-confirm'
const ref = '#instrument-ref'
const source = '#instrument-source'
const destination = '#instrument-output'
const name = '#instrument-name'
const lang = i18n.global.locale.value
enableAutoUnmount(afterEach)
beforeEach(() => {
  vi.resetAllMocks()
  i18n.global.locale.value = 'en'
  mock.get.mockResolvedValue([
    { id: 'ok', validation_status: 'verified', name: 'Demo', total_bytes: 200 },
    { id: 'pending', validation_status: 'pending', name: 'NotReady' },
  ])
  mock.post.mockImplementation(async (url: string) => (url === previewURL ? summary : { id: 'job' }))
})
afterEach(() => {
  i18n.global.locale.value = lang
})
function render() {
  return mount(ConvertView, {
    global: { plugins: [createPinia(), i18n], stubs: { PathPicker: true, RouterLink: true } },
  })
}
async function setup(directory = input) {
  const w = render()
  await w.get(source).setValue(directory)
  await w.get(scan).trigger('submit')
  await flushPromises()
  await w.get(destination).setValue(output)
  return w
}
it('previews the seven known types only on demand, accepts explicit consent and keeps details out of URLs', async () => {
  const w = render()
  expect(mock.post).not.toHaveBeenCalled()
  expect(w.find('.packing').exists()).toBe(false)
  expect(w.find('.cols').exists()).toBe(false)
  expect(w.get('.instrument-entry').attributes('aria-pressed')).toBe('true')
  await w.get('button[aria-label="Browse source folder"]').trigger('click')
  const picker = w.getComponent(PathPicker)
  expect(picker.props('mode')).toBe('dir')
  picker.vm.$emit('pick', [input])
  picker.vm.$emit('close')
  await flushPromises()
  expect(w.get<HTMLInputElement>(source).element.value).toBe(input)
  expect(mock.post).not.toHaveBeenCalled()
  await w.get(scan).trigger('submit')
  await flushPromises()
  expect(mock.post).toHaveBeenCalledExactlyOnceWith(previewURL, { directory: input }, expect.any(AbortSignal))
  expect(w.get(preview).findAll('li')).toHaveLength(7)
  expect(w.get(preview).text()).toContain('hidden entries')
  expect(w.get(preview).text()).toContain('All names of a hard-linked file are skipped')
  expect(w.find('.omissions').exists()).toBe(false)
  expect(
    w
      .get(preview)
      .findAll('dd')
      .map((el) => el.text()),
  ).toEqual(['8', '3', '4.0 KiB'])
  expect(w.html()).not.toContain(fingerprint)
  expect(w.text()).not.toContain(input)
  expect(
    w
      .get(ref)
      .findAll('option')
      .map((el) => el.attributes('value')),
  ).toEqual(['', 'ok'])
  expect(w.get<HTMLInputElement>(confirm).element.disabled).toBe(true)
  await w.get(destination).setValue(output)
  expect(w.get<HTMLButtonElement>(start).element.disabled).toBe(true)
  await w.get(confirm).setValue(true)
  await w.get(start).trigger('click')
  await flushPromises()
  expect(mock.post).toHaveBeenCalledTimes(2)
  expect(mock.post).toHaveBeenLastCalledWith('/api/v1/jobs', {
    kind: 'instrument_zip',
    instrument: { directory: input, fingerprint, confirmed: true },
    output_dir: output,
    output_name: null,
    reference_id: null,
    client_request_id: 'ticket',
  })
  expect(mock.push).toHaveBeenCalledExactlyOnceWith('/jobs?id=job')
})
it('keeps nonportable but valid archive names available, with explicit opt-in for renaming', async () => {
  i18n.global.locale.value = 'zh-CN'
  const w = await setup()
  expect(w.get(preview).text()).toContain('硬链接')
  expect(w.find('[data-archive-hint]').exists()).toBe(false)
  const original = '合成 #1.zip'
  await w.get(name).setValue(original)
  expect(w.get('[data-archive-hint]').text()).toContain('SHA256SUMS.txt')
  expect(w.text()).not.toContain(original)
  expect(w.get<HTMLInputElement>(name).element.value).toBe(original)
  await w.get(confirm).setValue(true)
  expect(w.get<HTMLButtonElement>(start).element.disabled).toBe(false)
  await w.get('[data-archive-rename]').trigger('click')
  expect(w.get<HTMLInputElement>(name).element.value).toBe('GenomeDock-archive.zip')
  expect(w.get<HTMLInputElement>(destination).element.value).toBe(output)
  expect(w.get<HTMLInputElement>(confirm).element.checked).toBe(false)
  expect(w.find('[data-archive-hint]').exists()).toBe(false)
  expect(mock.post).toHaveBeenCalledTimes(1)
  await w.get(name).setValue(original)
  await w.get(confirm).setValue(true)
  await w.get(start).trigger('click')
  expect(mock.post).toHaveBeenLastCalledWith(
    '/api/v1/jobs',
    expect.objectContaining({ output_name: original, output_dir: output }),
  )
})
it('drops late results after cancellation, edits and unmount', async () => {
  const w = render()
  let first!: (s: unknown) => void
  mock.post.mockReturnValueOnce(
    new Promise((resolve) => {
      first = resolve
    }),
  )
  await w.get(source).setValue(input)
  await w.get(scan).trigger('submit')
  expect(mock.post.mock.calls[0][2].aborted).toBe(false)
  await w.get('#instrument-cancel').trigger('click')
  expect(mock.post.mock.calls[0][2].aborted).toBe(true)
  await w.get(source).setValue(input + '-new')
  await w.get(scan).trigger('submit')
  await flushPromises()
  first({ ...summary, skipped: 777 })
  await flushPromises()
  expect(w.get(preview).text()).not.toContain('777')
  await w.get(destination).setValue(output)
  await w.get(confirm).setValue(true)
  await w.get(source).setValue(input + '-other')
  expect(w.find(preview).exists()).toBe(false)
  expect(w.get<HTMLInputElement>(confirm).element.checked).toBe(false)
  mock.post.mockReturnValue(new Promise(() => {}))
  await w.get(scan).trigger('submit')
  await w.get(source).setValue(input)
  expect(mock.post.mock.calls[2][2].aborted).toBe(true)
  await w.get(scan).trigger('submit')
  w.unmount()
  expect(mock.post.mock.calls[3][2].aborted).toBe(true)
})
it('refuses drive roots, UNC and device paths before any scan', async () => {
  const w = render()
  for (const directory of ['/', 'C:\\', '\\\\NAS\\share', '//host/share', '\\\\?\\C:\\data', '../data']) {
    await w.get(source).setValue(directory)
    expect(w.get<HTMLButtonElement>('#instrument-scan').element.disabled).toBe(true)
    await w.get(scan).trigger('submit')
  }
  expect(mock.post).not.toHaveBeenCalled()
})
it('blocks same folder, descendants and unsafe output names, and rechecks consent on changes', async () => {
  const w = await setup('D:\\Private\\Run\\')
  for (const folder of [
    'd:\\private\\run',
    'D:/PRIVATE/RUN/nested',
    'D:/Private/Run/./nested',
    '../dest',
    'D:/Private/../other',
    '\\\\NAS\\share',
  ]) {
    await w.get(destination).setValue(folder)
    expect(w.get<HTMLInputElement>(confirm).element.disabled).toBe(true)
  }
  await w.get(destination).setValue('D:/Private/RunOther')
  for (const unsafe of [
    'bad.ZIP',
    '../escape.zip',
    'foo.exe',
    'nul.zip',
    '-bad.zip',
    '长'.repeat(70) + '.zip',
  ]) {
    await w.get(name).setValue(unsafe)
    expect(w.get<HTMLInputElement>(confirm).element.disabled).toBe(true)
  }
  await w.get(name).setValue('archive.zip')
  await w.get(confirm).setValue(true)
  await w.get(ref).setValue('ok')
  expect(w.get<HTMLInputElement>(confirm).element.checked).toBe(false)
  await w.get(confirm).setValue(true)
  await w.get(name).setValue('new.zip')
  expect(w.get<HTMLInputElement>(confirm).element.checked).toBe(false)
  await w.get(confirm).setValue(true)
  await w.get(start).trigger('click')
  expect(mock.post).toHaveBeenLastCalledWith(
    '/api/v1/jobs',
    expect.objectContaining({ reference_id: 'ok', output_name: 'new.zip' }),
  )
})
it('distinguishes references with identical release labels and only shows selected paths explicitly', async () => {
  const base = { name: 'Demo', validation_status: 'verified', total_bytes: 200, release_id: 'release' }
  mock.get.mockResolvedValue([
    { ...base, id: 'one', fasta_path: '/private/one/ref.fa' },
    { ...base, id: 'two', fasta_path: '/private/two/ref.fa' },
  ])
  const w = await setup()
  expect(w.get(ref + ' option[value=one]').text()).not.toEqual(w.get(ref + ' option[value=two]').text())
  await w.get(ref).setValue('one')
  expect(w.html()).not.toContain('one/ref.fa')
  const button = '[data-test=pack-ref-path]'
  await w.get(button).trigger('click')
  expect(w.text()).toContain('/private/one/ref.fa')
  await w.get(ref).setValue('two')
  expect(w.html()).not.toContain('one/ref.fa')
  expect(w.html()).not.toContain('two/ref.fa')
  await w.get(button).trigger('click')
  expect(w.text()).toContain('/private/two/ref.fa')
  await w.get(button).trigger('click')
  expect(w.html()).not.toContain('two/ref.fa')
})
it('identifies an active target and requires another confirmation without rescanning', async () => {
  const w = await setup()
  mock.post.mockRejectedValueOnce({ body: { code: 'IN_USE', detail: 'secret-path' } })
  await w.get(confirm).setValue(true)
  await w.get(start).trigger('click')
  await flushPromises()
  expect(w.text()).toContain('Another task is using this output')
  expect(w.text()).not.toContain('secret-path')
  expect(w.find(preview).exists()).toBe(true)
  expect(w.get<HTMLInputElement>(confirm).element.checked).toBe(false)
})
const skipped = { hidden: 2, links_or_special: 0, unsupported: 1, excluded: 0 }
it('shows only nonzero fixed labels in both languages and clears the breakdown on rescan', async () => {
  mock.post.mockResolvedValueOnce({ ...summary, skip_reasons: skipped })
  const w = await setup()
  expect(w.findAll('.reasons dt').map(el => el.text())).toEqual(['Hidden or system', 'Unsupported formats'])
  expect(w.findAll('.reasons dd').map(el => el.text())).toEqual(['2', '1'])
  expect(w.get('.omissions').text()).toContain('Skipped folders were not opened')
  expect(w.get('.omissions').text()).toContain('not a full inventory')
  expect(w.text()).not.toContain(input)
  expect(w.html()).not.toContain(fingerprint)
  await w.get(confirm).setValue(true)
  i18n.global.locale.value = 'zh-CN'
  mock.post.mockResolvedValueOnce({
    ...summary,
    skip_reasons: { hidden: 0, links_or_special: 1, unsupported: 0, excluded: 2 },
  })
  await w.get(scan).trigger('submit')
  await flushPromises()
  expect(w.findAll('.reasons dt').map(el => el.text())).toEqual(['链接或特殊项', '授权策略排除'])
  expect(w.get('.omissions').text()).toContain('不是完整清单')
  expect(w.get<HTMLInputElement>(confirm).element.checked).toBe(false)
  await w.get(source).setValue(input + '2')
  expect(w.find('.omissions').exists()).toBe(false)
})
it('hides a zero-count breakdown without claiming a complete backup', async () => {
  mock.post.mockResolvedValueOnce({
    ...summary, skipped: 0, skip_reasons: { ...skipped, hidden: 0, unsupported: 0 },
  })
  const w = await setup()
  expect(w.get(preview).text()).toContain('Skipped')
  expect(w.find('.omissions').exists()).toBe(false)
  expect(w.text()).toContain('not a complete run backup')
})
it('does not archive an empty preview', async () => {
  mock.post.mockResolvedValueOnce({ ...summary, files: 0, bytes: 0, formats: {} })
  const w = await setup()
  expect(w.get(preview).text()).toContain('No supported files')
  expect(w.get<HTMLInputElement>(confirm).element.disabled).toBe(true)
})
it.each([
  { fingerprint: 'missing' }, { formats: { 'secret.bam': 8 } }, { files: 20 }, { skipped: -1 },
  { skip_reasons: null }, { skip_reasons: [] }, { skip_reasons: { hidden: 3 } },
  { skip_reasons: { ...skipped, hidden: 4 } },
  { skip_reasons: { ...skipped, hidden: 4, unsupported: -1 } },
  { skip_reasons: { ...skipped, hidden: 1.5, unsupported: 1.5 } },
  { skip_reasons: { ...skipped, 'secret.bam': 0 } },
])(
  'fails closed for malformed summaries %#',
  async (bad) => {
    mock.post.mockResolvedValueOnce({ ...summary, ...bad })
    const w = render()
    await w.get(source).setValue(input)
    await w.get(scan).trigger('submit')
    await flushPromises()
    expect(w.find(preview).exists()).toBe(false)
    expect(w.get('[role=alert]').text()).toContain('Cannot preview')
    expect(w.text()).not.toContain('secret.bam')
    expect(w.get<HTMLInputElement>(confirm).element.disabled).toBe(true)
  },
)
it('requires a new scan after conflict and suppresses server path and fingerprint', async () => {
  const w = await setup()
  i18n.global.locale.value = 'zh-CN'
  mock.post.mockRejectedValueOnce({
    status: 409,
    body: { code: 'CONFLICT', message_zh: input, detail: fingerprint },
  })
  await w.get(confirm).setValue(true)
  await w.get(start).trigger('click')
  await flushPromises()
  expect(w.get('[role=alert]').text()).toContain('重新扫描')
  expect(w.text()).not.toContain(input)
  expect(w.text()).not.toContain(fingerprint)
  expect(w.find(preview).exists()).toBe(false)
  expect(w.get<HTMLInputElement>(confirm).element.disabled).toBe(true)
  expect(mock.push).not.toHaveBeenCalled()
  await w.get(scan).trigger('submit')
  await flushPromises()
  expect(w.get<HTMLInputElement>(confirm).element.checked).toBe(false)
})
it('retains the preview after a filename collision, blocks double submit and rejects stale references', async () => {
  const w = await setup()
  await w.get(ref).setValue('ok')
  await w.get(confirm).setValue(true)
  let reject!: (reason: unknown) => void
  mock.post.mockReturnValueOnce(
    new Promise((_, r) => {
      reject = r
    }),
  )
  await w.get(start).trigger('click')
  await w.get(start).trigger('click')
  expect(mock.post).toHaveBeenCalledTimes(2)
  reject({ status: 409, body: { code: 'OUTPUT_EXISTS', message_en: input } })
  await flushPromises()
  expect(w.get('[role=alert]').text()).toContain('ZIP already exists')
  expect(w.find(preview).exists()).toBe(true)
  await w.get(name).setValue('again.zip')
  await w.get(confirm).setValue(true)
  mock.get.mockResolvedValueOnce([])
  useLive().refsTick++
  await flushPromises()
  expect(w.get<HTMLInputElement>(confirm).element.checked).toBe(false)
  expect(w.get<HTMLInputElement>(confirm).element.disabled).toBe(true)
  expect(w.get<HTMLButtonElement>(start).element.disabled).toBe(true)
})

it('requests a shorter output when Windows rejects a very deep folder', async () => {
  const w = await setup()
  mock.post.mockRejectedValueOnce({ body: { code: 'PATH_TOO_LONG', detail: 'secret-path' } })
  await w.get(confirm).setValue(true)
  await w.get(start).trigger('click')
  await flushPromises()
  expect(w.text()).toContain('shorter local output')
  expect(w.text()).not.toContain('secret-path')
  expect(w.find(preview).exists()).toBe(true)
  expect(w.get<HTMLInputElement>(confirm).element.checked).toBe(false)
})
