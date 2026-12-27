// SPDX-License-Identifier: AGPL-3.0-only
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { createPinia } from 'pinia'
import { reactive } from 'vue'
import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { i18n } from '../i18n'
import { useLive } from '../stores/live'
import { useApp } from '../stores/app'
import ConvertView from '../views/ConvertView.vue'
import PathPicker from './PathPicker.vue'

const mocks = vi.hoisted(() => ({
  get: vi.fn(),
  post: vi.fn(),
  push: vi.fn(),
  jobs: vi.fn(),
  requestId: vi.fn(),
  query: { kind: 'reads_pack', file: '' },
}))
vi.mock('../api/client', () => ({ api: mocks, errorText: String, requestId: mocks.requestId }))
vi.mock('vue-router', () => ({
  useRoute: () => ({ query: mocks.query }),
  useRouter: () => ({ push: mocks.push, replace: vi.fn() }),
}))
const original = i18n.global.locale.value
mocks.query = reactive(mocks.query)
const mib = 1024 ** 2
const raw = {
  id: 'f1',
  display_name: 'demo.R1.fq',
  format: 'fastq',
  byte_size: 2 * mib,
  exists: true,
  path: '/private/first',
}
const gzip = {
  id: 'f2',
  display_name: 'demo.R2.FASTQ.gz',
  format: 'fastq_gz',
  byte_size: mib,
  exists: true,
  path: '/private/second',
}
const files = [raw, gzip, { ...raw, id: 'missing', exists: false }, { ...raw, id: 'wrong', format: 'bam' }]
const verified = {
  id: 'r1',
  name: 'Reference',
  validation_status: 'verified',
  total_bytes: mib,
  seq_count: 2,
  total_length: 1000,
  release_id: 'Release-1',
  fasta_path: '/private/ref',
}
const ready = { minimap2: { ok: true, version: '2.31-r1302' }, samtools: { ok: true } }
const pick1 = '[data-test=read-first]'
const pick2 = '[data-test=read-second]'
const reference = '[data-test=pack-reference]'
const action = '[data-test=pack-start]'
const agree = '[data-test=confirm-cram]'
const estimate = '[data-test=pack-estimate]'

function render() {
  return mount(ConvertView, {
    global: { plugins: [createPinia(), i18n], stubs: { RouterLink: true, PathPicker: true } },
  })
}
function library(url: string) {
  if (url.endsWith('/references'))
    return [verified, { ...verified, id: 'bad', validation_status: 'validating' }]
  if (url.endsWith('/engines')) return ready
  return { file: files.find((f) => url.endsWith('/' + f.id)) }
}
function post(url: string, body: { format: string; search?: string }) {
  if (url === '/api/v1/jobs') return mocks.jobs(body)
  const items = files.filter(
    (f) => f.format === body.format && (!body.search || f.display_name.includes(body.search)),
  )
  return { items, total: items.length }
}
enableAutoUnmount(afterEach)
beforeEach(() => {
  vi.resetAllMocks()
  mocks.query.kind = 'reads_pack'
  mocks.query.file = ''
  i18n.global.locale.value = 'en'
  mocks.get.mockImplementation(async (url: string) => library(url))
  mocks.post.mockImplementation(post)
  mocks.jobs.mockResolvedValue({ id: 'job' })
  mocks.requestId.mockReturnValue('req')
})
afterEach(() => {
  i18n.global.locale.value = original
})

it('starts on ZIP, pre-fills the selected gzip even outside the search page, and requires explicit layout', async () => {
  mocks.query.file = 'f2'
  mocks.post.mockImplementation((url, body) =>
    url.endsWith('/jobs') ? post(url, body) : { items: [], total: 500 },
  )
  const w = render()
  await flushPromises()
  expect(w.find('.cols').exists()).toBe(false)
  expect(w.get<HTMLInputElement>('[value=reads_zip]').element.checked).toBe(true)
  expect(w.get<HTMLSelectElement>(pick1).element.value).toBe('f2')
  expect(w.get('#pack-name').attributes('placeholder')).toBe('demo.R2.reads.zip')
  expect(w.get<HTMLButtonElement>(action).element.disabled).toBe(true)
  await w.get('[value=single]').setValue(true)
  expect(w.get(estimate).text()).toBe('17.0 MiB')
  await w.get(action).trigger('click')
  await flushPromises()
  expect(mocks.jobs).toHaveBeenCalledExactlyOnceWith({
    kind: 'reads_zip',
    file_id: 'f2',
    second_file_id: null,
    reference_id: null,
    output_name: null,
    output_dir: null,
    threads: null,
    client_request_id: 'req',
  })
  expect(mocks.push).toHaveBeenCalledWith('/jobs?id=job')
})

it('does not select absent or non-FASTQ inputs, prevents duplicates and drops R2 when switching to single', async () => {
  mocks.query.file = 'wrong'
  const w = render()
  await flushPromises()
  expect(
    w
      .get(pick1)
      .findAll('option')
      .map((o) => o.attributes('value')),
  ).toEqual(['', 'f1', 'f2'])
  await w.get('[value=paired]').setValue(true)
  await w.get(pick1).setValue('f1')
  expect(w.get(pick2 + ' option[value=f1]').attributes('disabled')).toBeDefined()
  expect(w.get<HTMLButtonElement>(action).element.disabled).toBe(true)
  await w.get(pick2).setValue('f2')
  expect(w.get(estimate).text()).toBe('19.1 MiB')
  expect(w.get(reference).find('option[value=bad]').exists()).toBe(false)
  await w.get(reference).setValue('r1')
  expect(w.text()).toContain('Release-1')
  expect(w.text()).toContain('No FASTA is included')
  expect(w.html()).not.toContain('/private/')
  await w.get('[value=single]').setValue(true)
  expect(w.find(pick2).exists()).toBe(false)
  await w.get(action).trigger('click')
  expect(mocks.jobs).toHaveBeenCalledWith(
    expect.objectContaining({ file_id: 'f1', second_file_id: null, reference_id: 'r1' }),
  )
})

it('requires current reference and fresh CRAM consent, checks both input sizes and submits only chosen options', async () => {
  i18n.global.locale.value = 'zh-CN'
  const w = render()
  await flushPromises()
  await w.get('[value=reads_cram]').setValue(true)
  await w.get('[value=paired]').setValue(true)
  await w.get(pick1).setValue('f1')
  await w.get(pick2).setValue('f2')
  await flushPromises()
  expect(w.get('#pack-name').attributes('placeholder')).toBe('demo.R1.reads.cram')
  expect(w.get<HTMLInputElement>(agree).element.disabled).toBe(true)
  expect(w.text()).toContain('原 FASTQ 头部注释无法还原')
  expect(w.text()).toContain('测序方确认使用 Phred+33')
  expect(w.text()).toContain('QNAME')
  await w.get(reference).setValue('r1')
  expect(w.get(estimate).text()).toBe('153 MiB')
  expect(w.get<HTMLButtonElement>(action).element.disabled).toBe(true)
  await w.get(agree).setValue(true)
  expect(w.get<HTMLButtonElement>(action).element.disabled).toBe(false)
  await w.get('#pack-threads').setValue('4')
  expect(w.get<HTMLInputElement>(agree).element.checked).toBe(false)
  await w.get('#pack-name').setValue('safe.cram')
  await w.get('button[aria-label=选择输出目录]').trigger('click')
  const picker = w.getComponent(PathPicker)
  picker.vm.$emit('pick', ['/selected'])
  picker.vm.$emit('close')
  await flushPromises()
  await w.get(agree).setValue(true)
  await w.get(action).trigger('click')
  expect(mocks.jobs).toHaveBeenCalledExactlyOnceWith({
    kind: 'reads_cram',
    file_id: 'f1',
    second_file_id: 'f2',
    reference_id: 'r1',
    output_name: 'safe.cram',
    output_dir: '/selected',
    threads: 4,
    client_request_id: 'req',
  })
})

it.each([
  { ...ready, minimap2: { ok: true, version: 'wrong' } },
  { ...ready, samtools: { ok: false } },
  null,
])('blocks CRAM on unavailable or incompatible engines %#', async (data) => {
  mocks.get.mockImplementation(async (url: string) => (url.endsWith('engines') ? data : library(url)))
  const w = render()
  await flushPromises()
  await w.get('[value=reads_cram]').setValue(true)
  await w.get('[value=single]').setValue(true)
  await w.get(pick1).setValue('f1')
  await w.get(reference).setValue('r1')
  await flushPromises()
  expect(w.get<HTMLInputElement>(agree).element.disabled).toBe(true)
  expect(w.get<HTMLButtonElement>(action).element.disabled).toBe(true)
  await w.get('[value=reads_zip]').setValue(true)
  expect(w.get<HTMLButtonElement>(action).element.disabled).toBe(false)
})

it('keeps private search in POST, ignores older results and keeps the first end selected after a second search', async () => {
  const w = render()
  await flushPromises()
  await w.get('[value=paired]').setValue(true)
  await w.get(pick1).setValue('f1')
  const term = 'privateName?sample=secret'
  let finish!: (r: unknown) => void
  mocks.post.mockReturnValueOnce(
    new Promise((r) => {
      finish = r
    }),
  )
  const input = w.get('input[type=search]')
  await input.setValue(term)
  await w.get('form').trigger('submit')
  await input.setValue('R2')
  await w.get('form').trigger('submit')
  finish({ items: [{ ...raw, id: 'old', display_name: term }], total: 1 })
  await flushPromises()
  expect(w.text()).not.toContain(term)
  expect(w.get<HTMLSelectElement>(pick1).element.value).toBe('f1')
  expect(w.get(pick2).find('option[value=f2]').exists()).toBe(true)
  expect(mocks.get.mock.calls.every(([url]) => !url.includes(term))).toBe(true)
  expect(
    mocks.post.mock.calls.filter(([url, body]) => url === '/api/v1/files/search' && body.search === term),
  ).toHaveLength(2)
  expect(mocks.push).not.toHaveBeenCalled()
})

it('rejects unsafe output names, blocks re-entry and never renders raw error details', async () => {
  const w = render()
  await flushPromises()
  await w.get('[value=single]').setValue(true)
  await w.get(pick1).setValue('f1')
  for (const name of [
    '../a.zip',
    'invalid.ZIP',
    'AUX.zip',
    '-bad.zip',
    'bad.cram',
    'bad##idx##.zip',
    '长'.repeat(70) + '.zip',
  ]) {
    await w.get('#pack-name').setValue(name)
    expect(w.get<HTMLButtonElement>(action).element.disabled).toBe(true)
  }
  await w.get('#pack-name').setValue('private.zip')
  let fail!: (r: unknown) => void
  mocks.jobs.mockReturnValueOnce(
    new Promise((_, r) => {
      fail = r
    }),
  )
  await w.get(action).trigger('click')
  await w.get(action).trigger('click')
  fail({ body: { code: 'OUTPUT_EXISTS', message_en: '/private/first', detail: '/private/first' } })
  await flushPromises()
  expect(mocks.jobs).toHaveBeenCalledTimes(1)
  expect(w.text()).toContain('Choose a new name')
  expect(w.text()).not.toContain('/private/')
  expect(mocks.push).not.toHaveBeenCalled()
})

it('invalidates a stale reference or file instead of silently changing ZIP metadata', async () => {
  const w = render()
  await flushPromises()
  await w.get('[value=single]').setValue(true)
  await w.get(pick1).setValue('f1')
  await w.get(reference).setValue('r1')
  mocks.get.mockResolvedValueOnce([])
  useLive().refsTick++
  await flushPromises()
  expect(w.get<HTMLButtonElement>(action).element.disabled).toBe(true)
  await w.get(reference).setValue('')
  expect(w.get<HTMLButtonElement>(action).element.disabled).toBe(false)
  useLive().filesTick++
  await flushPromises()
  expect(w.get<HTMLButtonElement>(action).element.disabled).toBe(false)
  mocks.get.mockResolvedValueOnce({ file: { ...raw, exists: false } })
  useLive().filesTick++
  await flushPromises()
  expect(w.get<HTMLButtonElement>(action).element.disabled).toBe(true)
  expect(mocks.jobs).not.toHaveBeenCalled()
})

it('registers a single input in place in an empty library, without guessing layout or writing paths to URLs', async () => {
  let imported = false
  mocks.post.mockImplementation((url, body) => {
    if (url.endsWith('/register')) {
      imported = true
      return { registered: [gzip], errors: [] }
    }
    return imported ? post(url, body) : { items: [], total: 0 }
  })
  const w = render()
  await flushPromises()
  expect(w.get(pick1).findAll('option')).toHaveLength(1)
  await w.get('[data-test=import-reads]').trigger('click')
  const picker = w.getComponent(PathPicker)
  expect(picker.props('mode')).toBe('files')
  picker.vm.$emit('pick', ['/private/run.fq.gz'])
  picker.vm.$emit('close')
  await flushPromises()
  expect(mocks.post).toHaveBeenCalledWith('/api/v1/files/register', { paths: ['/private/run.fq.gz'] })
  expect(w.get<HTMLSelectElement>(pick1).element.value).toBe('f2')
  expect(w.get<HTMLButtonElement>(action).element.disabled).toBe(true)
  expect(mocks.push).not.toHaveBeenCalled()
  expect(w.html()).not.toContain('/private/')
  await w.get('[value=single]').setValue(true)
  expect(w.get<HTMLButtonElement>(action).element.disabled).toBe(false)
})

it('distinguishes duplicates by number, revealing only needed parent directories on request', async () => {
  const one = { ...raw, path: '/private/A/data/demo.R1.fq' }
  const two = { ...raw, id: 'f5', path: '/private/B/data/demo.R1.fq' }
  mocks.post.mockImplementation((_url, body) => ({
    items: body.format === 'fastq' ? [one, two] : [],
    total: 2,
  }))
  const w = render()
  await flushPromises()
  await w.get('[value=paired]').setValue(true)
  const reveal = w.get('[data-test=reveal-folders]')
  expect(w.get(pick1).text()).toContain('#1')
  expect(w.get(pick2).text()).toContain('#2')
  expect(w.html()).not.toContain('A/data')
  await reveal.trigger('click')
  expect(w.get(pick1).text()).toContain('A/data')
  expect(w.get(pick2).text()).toContain('B/data')
  expect(w.html()).not.toContain('/private/')
  await reveal.trigger('click')
  expect(w.html()).not.toContain('A/data')
})

it('explains NAS registration and missing reference with an empty server library', async () => {
  mocks.get.mockImplementation(async (url: string) => (url.endsWith('/references') ? [] : library(url)))
  mocks.post.mockResolvedValue({ items: [], total: 0 })
  const w = render()
  useApp().auth = { mode: 'server', setup_required: false, authenticated: true }
  await flushPromises()
  expect(w.text()).toContain('authorized folder on the server')
  await w.get('[value=reads_cram]').setValue(true)
  await flushPromises()
  expect(w.text()).toContain('No verified FASTA')
  expect(w.get<HTMLInputElement>(agree).element.disabled).toBe(true)
})

it('allows clearing one or both ends while retaining the selected reference and resetting consent', async () => {
  const w = render()
  await flushPromises()
  await w.get('[value=paired]').setValue(true)
  await w.get(pick1).setValue('f1')
  await w.get(pick2).setValue('f2')
  await w.get(reference).setValue('r1')
  await w.get('[value=reads_cram]').setValue(true)
  await flushPromises()
  await w.get(agree).setValue(true)
  await w.get(pick1).setValue('')
  expect(w.get<HTMLButtonElement>(action).element.disabled).toBe(true)
  expect(w.get<HTMLInputElement>(agree).element.checked).toBe(false)
  expect(w.get<HTMLSelectElement>(pick2).element.value).toBe('f2')
  expect(w.text()).toContain('Still needed R1')
  await w.get(pick1).setValue('f1')
  await w.get(agree).setValue(true)
  await w.get('[data-test=clear-reads]').trigger('click')
  for (const pick of [pick1, pick2]) expect(w.get<HTMLSelectElement>(pick).element.value).toBe('')
  expect(w.get<HTMLSelectElement>(reference).element.value).toBe('r1')
  expect(w.get<HTMLInputElement>(agree).element.checked).toBe(false)
  expect(w.get(estimate).text()).toBe('—')
  expect(mocks.jobs).not.toHaveBeenCalled()
})

it('preserves mode-specific names and selection within Convert but invalidates consent when leaving CRAM', async () => {
  const w = render()
  await flushPromises()
  await w.get('[value=single]').setValue(true)
  await w.get(pick1).setValue('f1')
  await w.get(reference).setValue('r1')
  await w.get('#pack-name').setValue('base.zip')
  await w.get('[value=reads_cram]').setValue(true)
  await flushPromises()
  expect(w.get<HTMLInputElement>('#pack-name').element.value).toBe('')
  await w.get('#pack-name').setValue('base.cram')
  await w.get(agree).setValue(true)
  expect(w.get<HTMLButtonElement>(action).element.disabled).toBe(false)
  await w.get('[value=reads_zip]').setValue(true)
  expect(w.get<HTMLInputElement>('#pack-name').element.value).toBe('base.zip')
  await w.get('[value=reads_cram]').setValue(true)
  await flushPromises()
  expect(w.get<HTMLInputElement>('#pack-name').element.value).toBe('base.cram')
  expect(w.get<HTMLInputElement>(agree).element.checked).toBe(false)
  await w.get(agree).setValue(true)
  mocks.get.mockImplementation(async (url: string) =>
    url.includes('?') ? { items: [], total: 0 } : library(url),
  )
  mocks.query.kind = 'cram_to_bam'
  await flushPromises()
  expect(w.find('.packing').exists()).toBe(false)
  mocks.query.kind = 'reads_pack'
  await flushPromises()
  expect(w.get<HTMLInputElement>('#pack-name').element.value).toBe('base.cram')
  expect(w.get<HTMLSelectElement>(pick1).element.value).toBe('f1')
  expect(w.get<HTMLInputElement>(agree).element.checked).toBe(false)
})
