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
import { exceedsReadPath } from './readTarget'

const mocks = vi.hoisted(() => ({
  get: vi.fn(),
  post: vi.fn(),
  push: vi.fn(),
  jobs: vi.fn(),
  requestId: vi.fn(),
  query: { kind: 'reads_pack' } as {
    kind: string | string[]
    file?: string | string[] | null
    mate?: string | string[] | null
  },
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
const storage = '/api/v1/settings/storage'
const target = '[data-test=pack-target]'
const showTarget = '[data-test=pack-target-toggle]'
const targetPath = '[data-test=pack-target-path]'
const retryTarget = '[data-test=pack-target-retry]'
const storageRequests = () => mocks.get.mock.calls.filter(([url]) => url === storage)

function render() {
  const pinia = createPinia()
  useApp(pinia).auth = { mode: 'server', setup_required: false, authenticated: true }
  return mount(ConvertView, {
    global: { plugins: [pinia, i18n], stubs: { RouterLink: true, PathPicker: true } },
  })
}
function library(url: string) {
  if (url.endsWith('/settings/storage')) return { output_dir: '' }
  if (url.startsWith('/api/v1/files?')) return { items: [], total: 0 }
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
  delete mocks.query.file
  delete mocks.query.mate
  i18n.global.locale.value = 'en'
  mocks.get.mockImplementation(async (url: string) => library(url))
  mocks.post.mockImplementation(post)
  mocks.jobs.mockResolvedValue({ id: 'job' })
  mocks.requestId.mockReturnValue('req')
})
afterEach(() => {
  i18n.global.locale.value = original
})

const leftRead = { ...raw, path: '/private/' + raw.display_name, sha256: 'ab'.repeat(32) }
const rightRead = { ...gzip, path: '/private/' + gzip.display_name, sha256: 'CD'.repeat(32) }
function deliveryPair() {
  mocks.query.file = leftRead.id
  mocks.query.mate = rightRead.id
  const records = new Map([[leftRead.id, leftRead], [rightRead.id, rightRead]])
  mocks.get.mockImplementation(async (url: string) => {
    const record = records.get(url.slice(url.lastIndexOf('/') + 1))
    return record ? { file: record } : library(url)
  })
  return records
}

it('prefills a verified pair off-page without starting a job, granting consent or exposing paths or digests', async () => {
  deliveryPair()
  mocks.post.mockImplementation((url, body) => url.endsWith('/jobs') ? post(url, body) : { items: [], total: 500 })
  const w = render()
  await flushPromises()
  expect(w.get('[data-test=read-pair-prefilled]').text()).toContain('No new checksum')
  expect(w.get<HTMLInputElement>('[value=reads_zip]').element.checked).toBe(true)
  expect(w.get<HTMLInputElement>('[value=paired]').element.checked).toBe(true)
  expect(w.get<HTMLSelectElement>(pick1).element.value).toBe('f1')
  expect(w.get<HTMLSelectElement>(pick2).element.value).toBe('f2')
  expect(w.get<HTMLButtonElement>(action).element.disabled).toBe(false)
  expect(w.get<HTMLSelectElement>(reference).element.value).toBe('')
  expect(w.html()).not.toContain('/private/')
  expect(w.html()).not.toContain(leftRead.sha256)
  expect(w.html()).not.toContain(rightRead.sha256)
  expect(mocks.push).not.toHaveBeenCalled()
  expect(mocks.jobs).not.toHaveBeenCalled()
  await w.get(reference).setValue('r1')
  await w.get('[value=reads_cram]').setValue(true)
  await flushPromises()
  expect(w.get<HTMLInputElement>(agree).element.checked).toBe(false)
  expect(w.get<HTMLButtonElement>(action).element.disabled).toBe(true)
  await w.get('#pack-dir').setValue('/chosen')
  await w.get(agree).setValue(true)
  await w.get(action).trigger('click')
  expect(mocks.jobs).toHaveBeenCalledExactlyOnceWith(expect.objectContaining({
    kind: 'reads_cram', file_id: 'f1', second_file_id: 'f2', reference_id: 'r1', output_dir: '/chosen',
  }))
})

it.each([
  { mate: 'f2' }, { file: '', mate: 'f2' }, { file: 'f1', mate: null }, { file: 'f1', mate: '' },
  { file: 'f1', mate: ['f2'] }, { file: ['f1', 'f2'], mate: 'f2' }, { file: ['f1'] },
  { file: 'f1', mate: 'f1' }, { file: 'f1', mate: '../f2' }, { file: 'constructor', mate: 'f2' },
  { file: 'f1', mate: 'a'.repeat(129) }, { kind: ['reads_pack', 'realign'], file: 'f1', mate: 'f2' },
])('rejects malformed query %j with no detail requests or fallback to single', async (query) => {
  Object.assign(mocks.query, query)
  const w = render()
  await flushPromises()
  expect(w.get('[role=alert]').text()).toMatch(/Neither was selected|Select again/)
  expect(w.get<HTMLSelectElement>(pick1).element.value).toBe('')
  expect(w.find(pick2).exists()).toBe(false)
  expect(mocks.get.mock.calls.some(([url]) => url.startsWith('/api/v1/files/'))).toBe(false)
  expect(mocks.jobs).not.toHaveBeenCalled()
})

it.each([
  { exists: false }, { format: 'bam' }, { extension_mismatch: true }, { byte_size: 0 },
  { id: 'f3' }, { sha256: null }, { sha256: 'f'.repeat(63) }, { sha256: 'x'.repeat(64) },
  { sha256: leftRead.sha256.toUpperCase() }, { display_name: 'unrelated.fq' },
  { path: '/different/' + rightRead.display_name },
  { path: '/private/demo.R1.fq.gz', display_name: 'demo.R1.fq.gz' },
  { path: '/private/demo.R2_003.fq.gz', display_name: 'demo.R2_003.fq.gz' },
])('rejects the entire pair for unusable or mismatched R2 %j', async (changes) => {
  deliveryPair()
  const get = mocks.get.getMockImplementation()!
  mocks.get.mockImplementation((url: string) => url.endsWith('/files/f2') ? { file: { ...rightRead, ...changes } } : get(url))
  const w = render()
  await flushPromises()
  expect(w.find('[data-test=read-pair-rejected]').exists()).toBe(true)
  expect(w.get<HTMLSelectElement>(pick1).element.value).toBe('')
  expect(w.find(pick2).exists()).toBe(false)
  expect(w.get<HTMLButtonElement>(action).element.disabled).toBe(true)
  expect(mocks.jobs).not.toHaveBeenCalled()
})

it('times out both files together, unlocks selection, and discards a later result', async () => {
  vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] })
  try {
    deliveryPair()
    let late!: (value: unknown) => void
    const get = mocks.get.getMockImplementation()!
    mocks.get.mockImplementation((url: string) =>
      url.endsWith('/files/f1') ? new Promise((resolve) => { late = resolve }) : get(url),
    )
    const w = render()
    await vi.advanceTimersByTimeAsync(30_000)
    expect(w.find('[data-test=read-pair-rejected]').exists()).toBe(true)
    expect(w.get<HTMLSelectElement>(pick1).element.disabled).toBe(false)
    late({ file: leftRead })
    await flushPromises()
    expect(w.get<HTMLSelectElement>(pick1).element.value).toBe('')
    expect(w.find(pick2).exists()).toBe(false)
    expect(mocks.jobs).not.toHaveBeenCalled()
  } finally {
    vi.useRealTimers()
  }
})

it('rejects reversed order, discards revoked pairs as a unit and lets a user choose manually', async () => {
  const records = deliveryPair()
  Object.assign(mocks.query, { file: 'f2', mate: 'f1' })
  const w = render()
  await flushPromises()
  expect(w.find('[data-test=read-pair-rejected]').exists()).toBe(true)
  Object.assign(mocks.query, { file: 'f1', mate: 'f2' })
  await flushPromises()
  expect(w.get<HTMLSelectElement>(pick2).element.value).toBe('f2')
  records.set('f2', { ...rightRead, sha256: 'dd'.repeat(32) })
  useLive().filesTick++
  await flushPromises()
  expect(w.find('[data-test=read-pair-rejected]').exists()).toBe(true)
  expect(w.get<HTMLSelectElement>(pick1).element.value).toBe('')
  expect(w.find(pick2).exists()).toBe(false)
  await w.get('[value=single]').setValue(true)
  await w.get(pick1).setValue('f2')
  expect(w.find('[data-test=read-pair-rejected]').exists()).toBe(false)
  expect(mocks.jobs).not.toHaveBeenCalled()
})

it.each(['new mate', 'drop mate', 'drop both', 'refresh', 'replace', 'unmount', 'sign out', 'switch tab'])(
  'never revives a late mate or retains a half-filled pair after %s', async (change) => {
    deliveryPair()
    const get = mocks.get.getMockImplementation()!
    let late!: (value: unknown) => void
    let started = false
    let signal!: AbortSignal
    mocks.get.mockImplementation((url: string, current: AbortSignal) => {
      if (!url.endsWith('/files/f2') || started) return get(url)
      started = true
      signal = current
      return new Promise((resolve) => { late = resolve })
    })
    const w = render()
    await flushPromises()
    expect(w.get<HTMLSelectElement>(pick1).element.value).toBe('')
    if (change === 'new mate') mocks.query.mate = 'missing'
    if (change === 'drop mate' || change === 'drop both') delete mocks.query.mate
    if (change === 'drop both') delete mocks.query.file
    if (change === 'refresh') useLive().filesTick++
    if (change === 'replace') {
      mocks.post.mockResolvedValueOnce({ registered: [gzip], errors: [] })
      await w.get('[data-test=import-reads]').trigger('click')
      const picker = w.getComponent(PathPicker)
      picker.vm.$emit('pick', ['new.fq.gz'])
      picker.vm.$emit('close')
    }
    if (change === 'unmount') w.unmount()
    if (change === 'sign out') useApp().clearSession()
    if (change === 'switch tab') mocks.query.kind = 'cram_to_bam'
    await flushPromises()
    expect(signal.aborted).toBe(true)
    late({ file: { ...rightRead, exists: change !== 'refresh' } })
    await flushPromises()
    if (change === 'switch tab') {
      mocks.query.kind = 'reads_pack'
      await flushPromises()
      expect(mocks.get.mock.calls.filter(([url]) => url.endsWith('/files/f2'))).toHaveLength(2)
    }
    if (change === 'refresh' || change === 'switch tab') {
      expect(w.get<HTMLSelectElement>(pick2).element.value).toBe('f2')
    } else if (change !== 'unmount') {
      const first = change === 'replace' ? 'f2' : change === 'drop mate' ? 'f1' : ''
      expect(w.get<HTMLSelectElement>(pick1).element.value).toBe(first)
      expect(w.find(pick2).exists()).toBe(false)
    }
    expect(mocks.jobs).not.toHaveBeenCalled()
  },
)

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
    output_dir: '/private',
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

it('does not guess the working size of a previously imported compressed FASTA', async () => {
  mocks.get.mockImplementation(async (url: string) =>
    url.endsWith('/references') ? [{ ...verified, total_bytes: 180 }] : library(url),
  )
  const w = render()
  await flushPromises()
  await w.get('[value=reads_cram]').setValue(true)
  await w.get('[value=single]').setValue(true)
  await w.get(pick1).setValue('f1')
  await flushPromises()
  expect(w.find('#archive-space-check').exists()).toBe(false)
  await w.get(reference).setValue('r1')
  expect(w.get('[data-test=pack-size-stale]').text()).toContain('current file size')
  expect(w.get(estimate).text()).not.toContain('MiB')
  expect(w.get('#archive-space-check').attributes('disabled')).toBeUndefined()
  expect(mocks.post.mock.calls.some(([url]) => url.endsWith('/archive/space'))).toBe(false)
  await w.get(agree).setValue(true)
  expect(w.get<HTMLButtonElement>(action).element.disabled).toBe(false)
  await w.get('[value=reads_zip]').setValue(true)
  expect(w.find('[data-test=pack-size-stale]').exists()).toBe(false)
  expect(w.get(estimate).text()).toBe('18.0 MiB')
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

it('rechecks engines in place, blocks stale consent, and preserves CRAM selections across failures', async () => {
  const w = render()
  await flushPromises()
  await w.get('[value=reads_cram]').setValue(true)
  await w.get('[value=paired]').setValue(true)
  await w.get(pick1).setValue('f1')
  await w.get(pick2).setValue('f2')
  await w.get(reference).setValue('r1')
  await w.get('#pack-threads').setValue('4')
  await w.get('#pack-name').setValue('demo.cram')
  await flushPromises()
  await w.get(agree).setValue(true)
  expect(w.get<HTMLButtonElement>(action).element.disabled).toBe(false)
  let finish!: (result: unknown) => void
  mocks.post.mockReturnValueOnce(
    new Promise((resolve) => {
      finish = resolve
    }),
  )
  const check = w.get<HTMLButtonElement>('[data-test=pack-reprobe]')
  await check.trigger('click')
  expect(mocks.post).toHaveBeenLastCalledWith('/api/v1/engines/reprobe', {}, expect.any(AbortSignal))
  useLive().enginesTick++
  await flushPromises()
  expect(check.element.disabled).toBe(true)
  expect(w.text()).toContain('Checking engines')
  expect(w.get<HTMLInputElement>(agree).element.checked).toBe(false)
  expect(w.get<HTMLInputElement>(agree).element.disabled).toBe(true)
  expect(w.get<HTMLButtonElement>(action).element.disabled).toBe(true)
  finish({ ...ready, minimap2: { ok: true, version: '2.30', source: 'override' } })
  await flushPromises()
  expect(w.text()).toContain('Minimap2 version mismatch')
  expect(w.text()).toContain('GENOMEDOCK_MINIMAP2')
  expect(w.get<HTMLInputElement>(agree).element.disabled).toBe(true)
  mocks.post.mockRejectedValueOnce(new Error('/secret/path'))
  await check.trigger('click')
  await flushPromises()
  expect(w.text()).toContain('Engine status unavailable')
  expect(w.text()).not.toContain('/secret/path')
  expect(w.get<HTMLInputElement>(agree).element.disabled).toBe(true)
  mocks.post.mockResolvedValueOnce(ready)
  await check.trigger('click')
  await flushPromises()
  expect(w.get<HTMLSelectElement>(pick1).element.value).toBe('f1')
  expect(w.get<HTMLSelectElement>(pick2).element.value).toBe('f2')
  expect(w.get<HTMLSelectElement>(reference).element.value).toBe('r1')
  expect(w.get<HTMLSelectElement>('#pack-threads').element.value).toBe('4')
  expect(w.get<HTMLInputElement>('#pack-name').element.value).toBe('demo.cram')
  expect(w.get<HTMLInputElement>(agree).element.disabled).toBe(false)
  expect(w.get<HTMLButtonElement>(action).element.disabled).toBe(true)
  await w.get(agree).setValue(true)
  expect(w.get<HTMLButtonElement>(action).element.disabled).toBe(false)
  expect(mocks.jobs).not.toHaveBeenCalled()
})

it('ignores an old engine status response after a newer change event', async () => {
  const w = render()
  await flushPromises()
  let finish!: (result: unknown) => void
  const delayed = new Promise((resolve) => {
    finish = resolve
  })
  mocks.get.mockImplementation((url: string) => (url.endsWith('/engines') ? delayed : library(url)))
  await w.get('[value=reads_cram]').setValue(true)
  await flushPromises()
  expect(w.text()).toContain('Checking engines')
  mocks.get.mockResolvedValueOnce({ ...ready, samtools: { ok: false, source: 'override' } })
  useLive().enginesTick++
  await flushPromises()
  finish(ready)
  await flushPromises()
  expect(w.text()).toContain('samtools unavailable')
  expect(w.text()).toContain('GENOMEDOCK_SAMTOOLS')
  expect(w.get<HTMLInputElement>(agree).element.disabled).toBe(true)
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

it('requires an explicit layout after replacing a single-end selection with two files', async () => {
  const w = render()
  await flushPromises()
  await w.get('[value=single]').setValue(true)
  await w.get(pick1).setValue('f1')
  await flushPromises()
  expect(w.get<HTMLButtonElement>(action).element.disabled).toBe(false)
  let done!: () => void
  mocks.post.mockImplementationOnce(
    () =>
      new Promise((resolve) => {
        done = () => resolve({ registered: [gzip, raw], errors: [] })
      }),
  )
  await w.get('[data-test=import-reads]').trigger('click')
  const picker = w.getComponent(PathPicker)
  picker.vm.$emit('pick', ['r2.fq.gz', 'r1.fq'])
  picker.vm.$emit('close')
  await flushPromises()
  expect(w.get('fieldset.layout').attributes('disabled')).toBeDefined()
  expect(w.find('input[name=read-layout]:checked').exists()).toBe(false)
  done()
  await flushPromises()
  expect(w.find('input[name=read-layout]:checked').exists()).toBe(false)
  expect(w.text()).toContain('Single-end packs only one file')
  expect(w.get<HTMLSelectElement>(pick1).element.value).toBe('')
  await w.get(pick1).setValue('f1')
  await flushPromises()
  expect(w.get<HTMLButtonElement>(action).element.disabled).toBe(true)
  expect(mocks.jobs).not.toHaveBeenCalled()
  await w.get('[value=paired]').setValue(true)
  expect(w.get<HTMLSelectElement>(pick2).element.value).toBe('')
  expect(w.get<HTMLButtonElement>(action).element.disabled).toBe(true)
  await w.get(pick2).setValue('f2')
  await w.get(action).trigger('click')
  expect(mocks.jobs).toHaveBeenCalledExactlyOnceWith(
    expect.objectContaining({ kind: 'reads_zip', file_id: 'f1', second_file_id: 'f2' }),
  )
})

it('distinguishes duplicates by folder, revealing only needed parent directories on request', async () => {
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

it('keeps both ends on the same directory marker independent of IDs and checks cross-folder pairs', async () => {
  const choices = [
    { ...raw, id: 'a1', path: '/private/A/R1.fq' },
    { ...raw, id: 'b1', path: '/private/B/R1.fq' },
    { ...gzip, id: 'z2', path: '/private/A/R2.fq' },
    { ...gzip, id: 'a2', path: '/private/B/R2.fq' },
  ]
  mocks.post.mockImplementation((url, body) => {
    if (url.endsWith('/jobs')) return mocks.jobs(body)
    const items = choices.filter(
      (f) => f.format === body.format && (!body.search || f.display_name.includes(body.search)),
    )
    return { items, total: items.length }
  })
  const w = render()
  await flushPromises()
  await w.get('[value=paired]').setValue(true)
  expect(w.get(pick1 + ' option[value=a1]').text()).toContain('Folder #1')
  expect(w.get(pick2 + ' option[value=z2]').text()).toContain('Folder #1')
  expect(w.get(pick2 + ' option[value=a2]').text()).toContain('Folder #2')
  await w.get(pick1).setValue('a1')
  await w.get('input[type=search]').setValue('R2')
  await w.get('form').trigger('submit')
  await flushPromises()
  await w.get(pick2).setValue('a2')
  expect(w.html()).not.toContain('/private/')
  expect(w.get<HTMLButtonElement>(action).element.disabled).toBe(true)
  await w.get('[data-test=pack-file-paths]').trigger('click')
  expect(w.text()).toContain('/private/A/R1.fq')
  expect(w.text()).toContain('/private/B/R2.fq')
  const confirm = '[data-test=confirm-folders]'
  await w.get(confirm).setValue(true)
  expect(w.get<HTMLButtonElement>(action).element.disabled).toBe(false)
  await w.get(pick2).setValue('z2')
  expect(w.find(confirm).exists()).toBe(false)
  expect(w.html()).not.toContain('/private/')
  await w.get(pick2).setValue('a2')
  expect(w.get<HTMLInputElement>(confirm).element.checked).toBe(false)
  expect(w.get<HTMLButtonElement>(action).element.disabled).toBe(true)
})

it.each(['extension', 'count', 'partial', 'failed', 'pair'])(
  'clears prior reads and consent on replacement import: %s',
  async (scenario) => {
    const w = render()
    await flushPromises()
    await w.get('[value=reads_cram]').setValue(true)
    await w.get('[value=paired]').setValue(true)
    await w.get(pick1).setValue('f1')
    await w.get(pick2).setValue('f2')
    await w.get(reference).setValue('r1')
    await w.get(agree).setValue(true)
    expect(w.get<HTMLButtonElement>(action).element.disabled).toBe(false)
    if (scenario === 'partial')
      mocks.post.mockResolvedValueOnce({ registered: [raw], errors: ['/private/incomplete'] })
    if (scenario === 'failed') mocks.post.mockRejectedValueOnce(new Error('/private/failure'))
    if (scenario === 'pair') mocks.post.mockResolvedValueOnce({ registered: [gzip, raw], errors: [] })
    const paths =
      scenario === 'extension'
        ? ['/private/X.vcf']
        : scenario === 'count'
          ? ['a.fq', 'b.fq', 'c.fq']
          : ['a.fq', 'b.fq']
    await w.get('[data-test=import-reads]').trigger('click')
    const picker = w.getComponent(PathPicker)
    picker.vm.$emit('pick', paths)
    picker.vm.$emit('close')
    await flushPromises()
    expect(w.text()).toContain('Previous file selection cleared')
    expect(w.html()).not.toContain('/private/')
    for (const input of [pick1, pick2]) expect(w.get<HTMLSelectElement>(input).element.value).toBe('')
    expect(w.get<HTMLInputElement>(agree).element.checked).toBe(false)
    expect(w.get<HTMLButtonElement>(action).element.disabled).toBe(true)
    expect(mocks.jobs).not.toHaveBeenCalled()
  },
)

it('does not restore an old route prefill after replacement; cancelling a picker keeps current reads', async () => {
  mocks.query.file = 'f1'
  let finish!: (r: unknown) => void
  mocks.get.mockImplementation((url: string) =>
    url.endsWith('/files/f1')
      ? new Promise((r) => {
          finish = r
        })
      : library(url),
  )
  const w = render()
  await flushPromises()
  mocks.post.mockResolvedValueOnce({ registered: [gzip], errors: [] })
  async function pick(paths: string[]) {
    await w.get('[data-test=import-reads]').trigger('click')
    const picker = w.getComponent(PathPicker)
    picker.vm.$emit('pick', paths)
    picker.vm.$emit('close')
    await flushPromises()
  }
  await pick(['new.fq.gz'])
  finish({ file: raw })
  await flushPromises()
  expect(w.get<HTMLSelectElement>(pick1).element.value).toBe('f2')
  await pick([])
  expect(w.get<HTMLSelectElement>(pick1).element.value).toBe('f2')
})

it('distinguishes same-release references, hides changed paths and enforces the CRAM length limit only in CRAM', async () => {
  const large = { ...verified, id: 'large', total_length: 4_000_000_001, fasta_path: '/private/other.fa' }
  mocks.get.mockImplementation(async (url: string) =>
    url.endsWith('/references') ? [verified, large] : library(url),
  )
  const w = render()
  await flushPromises()
  await w.get('[value=single]').setValue(true)
  await w.get(pick1).setValue('f1')
  const largeOption = reference + ' option[value=large]'
  expect(w.get(largeOption).text()).not.toEqual(w.get(reference + ' option[value=r1]').text())
  await w.get(reference).setValue('r1')
  expect(w.html()).not.toContain('/private/')
  await w.get('[data-test=pack-ref-path]').trigger('click')
  expect(w.text()).toContain('/private/ref')
  await w.get(reference).setValue('large')
  expect(w.html()).not.toContain('/private/')
  expect(w.get<HTMLButtonElement>(action).element.disabled).toBe(false)
  await w.get('[value=reads_cram]').setValue(true)
  await flushPromises()
  expect(w.get(largeOption).attributes('disabled')).toBeDefined()
  expect(w.text()).toContain('4,000,000,000')
  expect(w.get<HTMLInputElement>(agree).element.disabled).toBe(true)
  expect(w.get<HTMLButtonElement>(action).element.disabled).toBe(true)
  await w.get(reference).setValue('r1')
  expect(w.get<HTMLInputElement>(agree).element.disabled).toBe(false)
})

it('distinguishes an active target from generic submission failure', async () => {
  mocks.jobs.mockRejectedValueOnce({ body: { code: 'IN_USE', detail: '/private/error' } })
  const w = render()
  await flushPromises()
  await w.get('[value=single]').setValue(true)
  await w.get(pick1).setValue('f1')
  await w.get(action).trigger('click')
  await flushPromises()
  expect(w.text()).toContain('Another task is using this output')
  expect(w.html()).not.toContain('/private/')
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

it('keeps a replacement import under a per-mode file limit and never guesses pairs in the ZIP list', async () => {
  const w = render()
  await flushPromises()
  const open = async () => {
    await w.get('[data-test=import-reads]').trigger('click')
    const picker = w.getComponent(PathPicker)
    expect(picker.props('allowLocalPaths')).toBe(true)
    expect(picker.props('allowedSuffixes')).toEqual(['.fq', '.fastq', '.fq.gz', '.fastq.gz'])
    return picker
  }
  const one = await open()
  expect(one.props('maxFiles')).toBe(2)
  one.vm.$emit('close')
  await flushPromises()
  await w.get('#batch-mode').setValue(true)
  expect(w.find(action).exists()).toBe(false)
  const many = await open()
  expect(many.props('maxFiles')).toBe(24)
  const third = { ...raw, id: 'f3', display_name: 'late.fq', path: '/private/late.fq' }
  const fourth = { ...gzip, id: 'f4', display_name: 'later.FASTQ.GZ', path: '/private/later.FASTQ.GZ' }
  mocks.post.mockResolvedValueOnce({ registered: [raw, gzip, third, fourth], errors: [] })
  many.vm.$emit('pick', ['a.fq', 'b.fq.gz', 'c.fq', 'd.FASTQ.GZ'])
  many.vm.$emit('close')
  await flushPromises()
  expect(w.text()).toContain('4 files available')
  expect(w.get<HTMLSelectElement>(pick1).element.value).toBe('')
  expect(w.get<HTMLButtonElement>('#batch-add').element.disabled).toBe(true)
  await w.get('[value=paired]').setValue(true)
  expect(w.get<HTMLSelectElement>(pick2).element.value).toBe('')
  await w.get(pick1).setValue('f3')
  await w.get(pick2).setValue('f4')
  await w.get(reference).setValue('r1')
  await w.get('#pack-name').setValue('Test-one.zip')
  await w.get('#batch-add').trigger('click')
  await flushPromises()
  const group = w.get('[data-test=batch-row]')
  expect(group.text()).toContain('late.fq')
  expect(group.text()).toContain('later.FASTQ.GZ')
  expect(group.text()).toContain('Test-one.zip')
  expect(group.text()).toContain('Reference')
  expect(group.text()).not.toContain('/private/')
  expect(w.get<HTMLSelectElement>(pick1).element.value).toBe('')
  expect(w.get<HTMLSelectElement>(pick2).element.value).toBe('')
  expect(w.get<HTMLSelectElement>(reference).element.value).toBe('r1')
  expect(w.get<HTMLInputElement>('#pack-name').element.value).toBe('')
  expect(w.get<HTMLOptionElement>(pick1 + ' option[value=f4]').element.disabled).toBe(true)
  expect(w.get<HTMLOptionElement>(pick2 + ' option[value=f3]').element.disabled).toBe(true)
  expect(w.get<HTMLInputElement>('[value=reads_cram]').element.disabled).toBe(true)
  expect(w.get<HTMLInputElement>('#batch-mode').element.disabled).toBe(true)
  await w.get('#batch-confirm').setValue(true)
  await w.get(pick1).setValue('f1')
  expect(w.find('#batch-editing').exists()).toBe(true)
  expect(w.get<HTMLInputElement>('#batch-confirm').element.checked).toBe(false)
  expect(w.get<HTMLButtonElement>('#batch-submit').element.disabled).toBe(true)
  await w.get('[data-test=batch-remove]').trigger('click')
  await flushPromises()
  expect(w.get<HTMLOptionElement>(pick2 + ' option[value=f3]').element.disabled).toBe(false)
  expect(w.get<HTMLInputElement>('#batch-mode').element.disabled).toBe(false)
  expect(mocks.jobs).not.toHaveBeenCalled()
  expect(mocks.push).not.toHaveBeenCalled()
})

it('coalesces per-file changes and never restores revoked candidates from a late registration', async () => {
  const w = render()
  await flushPromises()
  await w.get('#batch-mode').setValue(true)
  await w.get('[data-test=import-reads]').trigger('click')
  const picker = w.getComponent(PathPicker)
  const paths = Array.from({ length: 24 }, (_, i) => '/private/' + i + '.fq')
  const registered = paths.map((path, i) => ({ ...raw, path, id: 'batch-' + i, display_name: i + '.fq' }))
  let finish!: (reply: unknown) => void
  mocks.get.mockClear()
  mocks.post.mockClear().mockImplementationOnce(
    () =>
      new Promise((resolve) => {
        finish = resolve
      }),
  )
  picker.vm.$emit('pick', paths)
  picker.vm.$emit('close')
  for (const _ of paths) {
    useLive().filesTick++
    await flushPromises()
  }
  expect(mocks.post).toHaveBeenCalledTimes(1)
  const current = [
    raw,
    { ...registered[7], display_name: 'renamed.fq' },
    registered[4],
    { ...registered[1], exists: false },
    { ...registered[2], extension_mismatch: true },
    { ...registered[3], id: '../bad' },
  ]
  mocks.post.mockImplementation((_url, body) =>
    body.format === 'fastq' ? { items: current, total: 401 } : { items: [], total: 0 },
  )
  finish({ registered, errors: [] })
  await flushPromises()
  expect(mocks.post.mock.calls.map(([url]) => url)).toEqual([
    '/api/v1/files/register',
    '/api/v1/files/search',
    '/api/v1/files/search',
  ])
  expect(mocks.get).not.toHaveBeenCalled()
  expect(w.findAll(pick1 + ' option').map((opt) => opt.attributes('value'))).toEqual([
    '',
    'batch-4',
    'batch-7',
    'f1',
  ])
  expect(w.get(pick1).text()).toContain('renamed.fq')
  expect(w.text()).toContain('search by file name')
  expect(w.html()).not.toContain('/private/')
  expect(mocks.jobs).not.toHaveBeenCalled()
})

it('expires old candidate snapshots before refresh and keeps a checked off-page selection', async () => {
  const w = render()
  await flushPromises()
  await w.get('#batch-mode').setValue(true)
  await w.get('[value=single]').setValue(true)
  await w.get('[data-test=import-reads]').trigger('click')
  const picker = w.getComponent(PathPicker)
  const gone = { ...raw, id: 'gone', display_name: 'gone.fq', path: '/private/gone.fq' }
  mocks.post.mockResolvedValueOnce({ registered: [raw, gone], errors: [] })
  picker.vm.$emit('pick', ['demo.fq', 'gone.fq'])
  picker.vm.$emit('close')
  await flushPromises()
  await w.get(pick1).setValue('f1')
  expect(w.get(pick1).text()).toContain('gone.fq')
  let reply!: (response: unknown) => void
  mocks.post.mockImplementationOnce(
    () =>
      new Promise((resolve) => {
        reply = resolve
      }),
  )
  await w.get('form').trigger('submit')
  mocks.get.mockClear()
  mocks.post.mockClear().mockResolvedValue({ items: [], total: 500 })
  for (let i = 0; i < 8; i++) {
    useLive().filesTick++
    await flushPromises()
  }
  expect(w.get(pick1).text()).not.toContain('gone.fq')
  reply({ items: [gone], total: 1 })
  await flushPromises()
  expect(w.get(pick1).text()).not.toContain('gone.fq')
  await vi.waitFor(() => expect(mocks.get).toHaveBeenCalledExactlyOnceWith('/api/v1/files/f1'))
  await flushPromises()
  expect(mocks.post).toHaveBeenCalledTimes(2)
  expect(w.get<HTMLSelectElement>(pick1).element.value).toBe('f1')
  expect(w.get<HTMLButtonElement>('#batch-add').element.disabled).toBe(false)
  await w.get('input[type=search]').setValue('gone')
  await w.get('form').trigger('submit')
  await w.get('input[type=search]').setValue('')
  mocks.post.mockRejectedValue(new Error('/private/broken'))
  await w.get('form').trigger('submit')
  await flushPromises()
  expect(w.get(pick1).text()).not.toContain('gone.fq')
  expect(w.html()).not.toContain('/private/')
  expect(mocks.jobs).not.toHaveBeenCalled()
})

it('drops just the revoked mate, including its cached copy, and ignores an older detail failure', async () => {
  const w = render()
  await flushPromises()
  await w.get('#batch-mode').setValue(true)
  await w.get('[value=paired]').setValue(true)
  await w.get('[data-test=import-reads]').trigger('click')
  const picker = w.getComponent(PathPicker)
  mocks.post.mockResolvedValueOnce({ registered: [raw, gzip], errors: [] })
  picker.vm.$emit('pick', ['demo.fq', 'demo.fq.gz'])
  picker.vm.$emit('close')
  await flushPromises()
  await w.get(pick1).setValue('f1')
  await w.get(pick2).setValue('f2')
  let fail!: (err: Error) => void
  mocks.get.mockClear().mockImplementationOnce(
    () =>
      new Promise((_, reject) => {
        fail = reject
      }),
  )
  useLive().filesTick++
  await vi.waitFor(() => expect(mocks.get).toHaveBeenCalledTimes(2))
  mocks.post.mockResolvedValue({ items: [], total: 0 })
  mocks.get.mockImplementation(async (url: string) =>
    url.endsWith('/f2') ? { file: { ...gzip, exists: false } } : library(url),
  )
  useLive().filesTick++
  await vi.waitFor(() => expect(w.get<HTMLSelectElement>(pick2).element.value).toBe(''))
  fail(new Error('/private/expired'))
  await flushPromises()
  expect(w.get<HTMLSelectElement>(pick1).element.value).toBe('f1')
  expect(w.get(pick1).text()).not.toContain(gzip.display_name)
  expect(w.get(pick2).text()).not.toContain(gzip.display_name)
  expect(w.text()).toContain('file is unavailable')
  expect(w.get<HTMLButtonElement>('#batch-add').element.disabled).toBe(true)
  expect(w.html()).not.toContain('/private/')
  expect(mocks.jobs).not.toHaveBeenCalled()
})

it('retains folder numbers across reversed grouping, filtering and row removal', async () => {
  const items = ['A', 'B'].map((id) => ({ ...raw, id, path: '/hidden/' + id + '/' + raw.display_name }))
  let key = 0
  mocks.requestId.mockImplementation(() => 'key-' + ++key)
  mocks.post.mockImplementation((_url, body) => {
    const list = body.format !== 'fastq' ? [] : body.search ? items.slice(1) : items
    return { items: list, total: list.length }
  })
  const w = render()
  await flushPromises()
  await w.get('#batch-mode').setValue(true)
  await w.get('[value=single]').setValue(true)
  const second = () => w.get(pick1 + ' option[value=B]')
  expect(second().text()).toContain('Folder #2')
  await w.get('input[type=search]').setValue('B')
  await w.get('form').trigger('submit')
  await flushPromises()
  expect(second().text()).toContain('Folder #2')
  await w.get(pick1).setValue('B')
  await w.get('#batch-add').trigger('click')
  await w.get('input[type=search]').setValue('')
  await w.get('form').trigger('submit')
  await flushPromises()
  expect(second().text()).toContain('In list · Folder #2')
  await w.get(pick1).setValue('A')
  await w.get('#batch-add').trigger('click')
  const entries = () => w.findAll('[data-test=batch-row]')
  expect(entries()).toHaveLength(2)
  for (const [i, number] of [2, 1].entries()) {
    expect(entries()[i].get('.inputs').text()).toContain('Folder #' + number)
    expect(entries()[i].get('[data-test=batch-target]').text()).toBe('Output folder #' + number)
  }
  await w.get('[data-test=batch-remove]').trigger('click')
  expect(entries()[0].get('.inputs').text()).toContain('Folder #1')
  expect(second().text()).toContain('Folder #2')
  expect(w.html()).not.toContain('/hidden')
})

it('revokes consent on next-group edits without rewriting a queued draft or exposing paths', async () => {
  const w = render()
  await flushPromises()
  await w.get('#batch-mode').setValue(true)
  await w.get('[value=single]').setValue(true)
  await w.get(pick1).setValue('f1')
  await w.get(reference).setValue('r1')
  await w.get('#pack-dir').setValue('/private/first-target')
  await w.get('#pack-name').setValue('Review.zip')
  await w.get('#batch-add').trigger('click')
  await flushPromises()
  expect(w.text()).toContain('next group only')
  const snapshot = () => w.get('[data-test=batch-row]').text()
  const before = snapshot()
  expect(before).toContain('Review.zip')
  expect(before).toContain('Reference · #r1')
  for (const [field, value] of [
    ['#pack-dir', '/private/new-target'],
    ['#pack-name', 'Change.zip'],
    [reference, ''],
    ['[value=paired]', true],
  ] as const) {
    await w.get('#batch-confirm').setValue(true)
    expect(w.get<HTMLButtonElement>('#batch-submit').element.disabled).toBe(false)
    await w.get(field).setValue(value)
    expect(w.get<HTMLInputElement>('#batch-confirm').element.checked).toBe(false)
    expect(w.get<HTMLButtonElement>('#batch-submit').element.disabled).toBe(true)
    expect(snapshot()).toBe(before)
    expect(snapshot()).not.toContain('/private')
  }
  await w.get('#batch-paths').trigger('click')
  expect(snapshot()).toContain('/private/first-target')
  expect(snapshot()).not.toContain('/private/new-target')
  expect(mocks.jobs).not.toHaveBeenCalled()
})

it('rejects oversized batch payloads without sending registration or reusing a prior selection', async () => {
  const w = render()
  await flushPromises()
  await w.get('#batch-mode').setValue(true)
  await w.get('[value=single]').setValue(true)
  await w.get(pick1).setValue('f1')
  await w.get('[data-test=import-reads]').trigger('click')
  const p = w.getComponent(PathPicker)
  p.vm.$emit(
    'pick',
    Array.from({ length: 25 }, (_, i) => '/private/' + i + '.fq'),
  )
  p.vm.$emit('close')
  await flushPromises()
  expect(w.get<HTMLSelectElement>(pick1).element.value).toBe('')
  expect(w.get<HTMLButtonElement>('#batch-add').element.disabled).toBe(true)
  expect(w.text()).toContain('up to 24')
  expect(mocks.post.mock.calls.some(([url]) => url.endsWith('/register'))).toBe(false)
  expect(mocks.jobs).not.toHaveBeenCalled()
})

it.each([
  ['reads_zip', 'demo #1.zip', 'GenomeDock-archive.zip'],
  ['reads_cram', 'demo #1.cram', 'GenomeDock-reads.cram'],
])(
  'warns about portable file names before creating %s and only renames on request',
  async (mode, name, suggestion) => {
    const w = render()
    await flushPromises()
    if (mode === 'reads_cram') await w.get('[value=reads_cram]').setValue(true)
    await w.get('[value=single]').setValue(true)
    await w.get(pick1).setValue('f1')
    await w.get('#pack-name').setValue(name)
    expect(w.get('[data-archive-hint]').text()).toContain('SHA256SUMS.txt')
    expect(w.get<HTMLInputElement>('#pack-name').element.value).toBe(name)
    await w.get('[data-archive-rename]').trigger('click')
    expect(w.get<HTMLInputElement>('#pack-name').element.value).toBe(suggestion)
    expect(w.find('[data-archive-hint]').exists()).toBe(false)
    expect(mocks.jobs).not.toHaveBeenCalled()
  },
)

it.each([
  ['reads_zip', 'x'.repeat(196) + '.zip', 200],
  ['reads_cram', 'x'.repeat(190) + '.cram', 195],
  ['reads_cram', '测'.repeat(63) + 'z.cram', 195],
] as const)('counts the index suffix at the %s UTF-8 boundary', async (mode, valid, limit) => {
  const w = render()
  await flushPromises()
  if (mode === 'reads_cram') await w.get('[value=reads_cram]').setValue(true)
  await w.get('#pack-name').setValue(valid)
  expect(w.get('#pack-name').attributes('aria-invalid')).toBe('false')
  await w.get('#pack-name').setValue('x' + valid)
  expect(w.get('#pack-name').attributes('aria-invalid')).toBe('true')
  expect(w.get('[data-test=pack-length]').text()).toContain(limit + ' UTF-8')
  expect(w.get('[data-test=pack-length]').text().includes('.crai')).toBe(mode === 'reads_cram')
})
it('explains a server-side path limit without displaying a local path', async () => {
  const w = render()
  await flushPromises()
  await w.get('[value=single]').setValue(true)
  await w.get(pick1).setValue('f1')
  mocks.jobs.mockRejectedValueOnce({ body: { code: 'PATH_TOO_LONG', detail: '/private/hidden' } })
  await w.get(action).trigger('click')
  await flushPromises()
  expect(w.text()).toContain('shorter local output')
  expect(w.text()).not.toContain('/private')
})

it('pins the settings destination for both space checks and submission without revealing it by default', async () => {
  const settings = { output_dir: '/private/backup' }
  mocks.get.mockImplementation(async (url) => (url === storage ? settings : library(url)))
  const w = render()
  await flushPromises()
  expect(storageRequests()).toHaveLength(0)
  await w.get('[value=single]').setValue(true)
  await w.get(pick1).setValue('f1')
  await flushPromises()
  expect(w.get(target).attributes('data-origin')).toBe('settings')
  expect(w.html()).not.toContain(settings.output_dir)
  expect(w.get<HTMLInputElement>('#pack-dir').element.value).toBe('')
  expect(w.get(showTarget).attributes('aria-expanded')).toBe('false')
  await w.get(showTarget).trigger('click')
  expect(w.get(targetPath).text()).toBe('/private/backup')
  await w.get(showTarget).trigger('click')
  expect(w.html()).not.toContain('/private/backup')
  settings.output_dir = '/private/replaced'
  await w.get('#pack-name').setValue('new.zip')
  await w.get(reference).setValue('r1')
  await w.get('#archive-space-check').trigger('click')
  await flushPromises()
  expect(mocks.post.mock.calls.find(([url]) => url.endsWith('/archive/space'))?.[1].items[0].output_dir).toBe(
    '/private/backup',
  )
  await w.get(action).trigger('click')
  await flushPromises()
  expect(mocks.jobs).toHaveBeenCalledWith(expect.objectContaining({ output_dir: '/private/backup' }))
  expect(storageRequests()).toHaveLength(1)
  expect(mocks.push).toHaveBeenCalledExactlyOnceWith('/jobs?id=job')
})

it.each([
  ['/read.fq', '/'],
  ['C:\\read.fq', 'C:\\'],
  ['C:\\私密\\read.fq', 'C:\\私密'],
  ['/private/folder/run.fq', '/private/folder'],
])('pins the exact R1 parent of %s when there is no global output folder', async (path, parent) => {
  const custom = { ...raw, path }
  mocks.query.file = raw.id
  mocks.get.mockImplementation(async (url) => (url.endsWith('/files/f1') ? { file: custom } : library(url)))
  const w = render()
  await flushPromises()
  await w.get('[value=single]').setValue(true)
  expect(w.get(target).attributes('data-origin')).toBe('first')
  await w.get(showTarget).trigger('click')
  expect(w.get(targetPath).text()).toBe(parent)
  await w.get(action).trigger('click')
  expect(mocks.jobs).toHaveBeenCalledWith(expect.objectContaining({ output_dir: parent }))
})

it('supports manual entry after a failed settings read, hides it again and drops consent on edits', async () => {
  i18n.global.locale.value = 'zh-CN'
  mocks.get.mockImplementation(async (url) => {
    if (url === storage) throw new Error('/private/blocked')
    return library(url)
  })
  const w = render()
  await flushPromises()
  await w.get('[value=reads_cram]').setValue(true)
  await w.get('[value=single]').setValue(true)
  await w.get(pick1).setValue('f1')
  await w.get(reference).setValue('r1')
  await flushPromises()
  expect(w.get(target).text()).toContain('无法确认')
  expect(w.html()).not.toContain('/private/blocked')
  expect(w.get<HTMLInputElement>(agree).element.disabled).toBe(true)
  expect(w.get<HTMLButtonElement>(action).element.disabled).toBe(true)
  expect(w.find('#archive-space-check').exists()).toBe(false)
  const field = w.get<HTMLInputElement>('#pack-dir')
  await field.trigger('focus')
  for (const dir of ['relative', '//nas/path', 'C:\\..\\other', '/private/\u202eabc']) {
    await field.setValue(dir)
    expect(w.get<HTMLInputElement>(agree).element.disabled).toBe(true)
  }
  await field.setValue('/manual/backup')
  await field.trigger('blur')
  expect(field.element.value).toBe('')
  expect(w.html()).not.toContain('/manual/backup')
  expect(w.get(target).attributes('data-origin')).toBe('manual')
  await w.get(agree).setValue(true)
  await field.trigger('focus')
  expect(field.element.value).toBe('/manual/backup')
  await field.setValue('/manual/second')
  await field.trigger('blur')
  expect(w.get<HTMLInputElement>(agree).element.checked).toBe(false)
  await w.get(showTarget).trigger('click')
  expect(w.get(targetPath).text()).toBe('/manual/second')
  await w.get(agree).setValue(true)
  await w.get(action).trigger('click')
  expect(mocks.jobs).toHaveBeenCalledWith(expect.objectContaining({ output_dir: '/manual/second' }))
  expect(storageRequests()).toHaveLength(1)
})

it('does not substitute R1 for a bad default, and retries only on demand', async () => {
  let folder: unknown = null
  mocks.get.mockImplementation(async (url) => (url === storage ? { output_dir: folder } : library(url)))
  const w = render()
  await flushPromises()
  await w.get('[value=single]').setValue(true)
  await w.get(pick1).setValue('f1')
  await flushPromises()
  expect(w.get<HTMLButtonElement>(action).element.disabled).toBe(true)
  folder = 'relative'
  await w.get(retryTarget).trigger('click')
  await flushPromises()
  expect(w.get<HTMLButtonElement>(action).element.disabled).toBe(true)
  folder = '/private/ok'
  await w.get(retryTarget).trigger('click')
  await flushPromises()
  expect(w.get<HTMLButtonElement>(action).element.disabled).toBe(false)
  expect(w.get(target).attributes('data-origin')).toBe('settings')
  expect(mocks.jobs).not.toHaveBeenCalled()
})

it('ignores late settings reads after R1 changes, manual selection, deactivation and session end', async () => {
  const deferred: ((result: unknown) => void)[] = []
  mocks.get.mockImplementation(async (url) =>
    url === storage ? new Promise((resolve) => deferred.push(resolve)) : library(url),
  )
  const w = render()
  await flushPromises()
  await w.get('[value=single]').setValue(true)
  await w.get(pick1).setValue('f1')
  expect(w.get<HTMLButtonElement>(action).element.disabled).toBe(true)
  await w.get(pick1).setValue('f2')
  expect(storageRequests()[0][1].aborted).toBe(true)
  deferred[1]({ output_dir: '/new' })
  deferred[0]({ output_dir: '/stale' })
  await flushPromises()
  await w.get(showTarget).trigger('click')
  expect(w.get(targetPath).text()).toBe('/new')
  await w.get(pick1).setValue('f1')
  expect(w.find(targetPath).exists()).toBe(false)
  await w.get('#pack-dir').setValue('/manual')
  deferred[2]({ output_dir: '/stale' })
  await flushPromises()
  await w.get(showTarget).trigger('click')
  expect(w.get(targetPath).text()).toBe('/manual')
  await w.get('#pack-dir').setValue('')
  mocks.query.kind = 'cram_to_bam'
  await flushPromises()
  expect(storageRequests()[3][1].aborted).toBe(true)
  deferred[3]({ output_dir: '/stale' })
  mocks.query.kind = 'reads_pack'
  await flushPromises()
  expect(w.get<HTMLButtonElement>(action).element.disabled).toBe(true)
  useApp().clearSession()
  deferred[4]({ output_dir: '/stale' })
  await flushPromises()
  expect(storageRequests()[4][1].aborted).toBe(true)
  expect(w.find(target).exists()).toBe(false)
  expect(w.html()).not.toContain('/stale')
  expect(w.get<HTMLButtonElement>(action).element.disabled).toBe(true)
  expect(mocks.jobs).not.toHaveBeenCalled()
})

it('keeps the batch R1 rule and does not fetch settings while making a list', async () => {
  const w = render()
  await flushPromises()
  await w.get('#batch-mode').setValue(true)
  await w.get('[value=single]').setValue(true)
  await w.get(pick1).setValue('f1')
  await w.get('#batch-add').trigger('click')
  expect(w.find(target).exists()).toBe(false)
  expect(storageRequests()).toHaveLength(0)
  await w.get('#batch-paths').trigger('click')
  expect(w.get('[data-test=batch-row]').text()).toContain('/private')
})

it('times out safely and never lets the late default overwrite a retry', async () => {
  const w = render()
  await flushPromises()
  await w.get('[value=single]').setValue(true)
  let finish!: (data: unknown) => void
  mocks.get.mockImplementationOnce(
    () =>
      new Promise((resolve) => {
        finish = resolve
      }),
  )
  vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] })
  try {
    await w.get(pick1).setValue('f1')
    await vi.advanceTimersByTimeAsync(12001)
    expect(storageRequests()[0][1].aborted).toBe(true)
    expect(w.get<HTMLButtonElement>(action).element.disabled).toBe(true)
    await w.get(retryTarget).trigger('click')
    finish({ output_dir: '/private/late' })
    await flushPromises()
    expect(w.get(target).attributes('data-origin')).toBe('first')
    await w.get(showTarget).trigger('click')
    expect(w.get(targetPath).text()).toBe('/private')
    await w.get(showTarget).trigger('keydown', { key: 'Escape' })
    expect(w.find(targetPath).exists()).toBe(false)
    expect(mocks.jobs).not.toHaveBeenCalled()
  } finally {
    vi.useRealTimers()
  }
})

it('prevents an overlong Windows default from reaching either API without revealing it', async () => {
  const path = 'C:/Private/' + 'a'.repeat(205)
  mocks.get.mockImplementation(async (url) => (url === storage ? { output_dir: path } : library(url)))
  const w = render()
  await flushPromises()
  await w.get('[value=single]').setValue(true)
  await w.get(pick1).setValue('f1')
  await flushPromises()
  expect(w.get<HTMLButtonElement>(action).element.disabled).toBe(false)
  await w.get('[value=reads_cram]').setValue(true)
  await w.get(reference).setValue('r1')
  await flushPromises()
  expect(w.get(target).text()).toContain('shorter local output path')
  expect(w.html()).not.toContain(path)
  expect(w.find('#archive-space-check').exists()).toBe(false)
  expect(w.get<HTMLInputElement>(agree).element.disabled).toBe(true)
  expect(w.get<HTMLButtonElement>(action).element.disabled).toBe(true)
  await w.get('#pack-dir').setValue('D:/short')
  expect(w.get<HTMLInputElement>(agree).element.disabled).toBe(false)
  expect(w.find('#archive-space-check').exists()).toBe(true)
  expect(mocks.jobs).not.toHaveBeenCalled()
})

it.each([
  [true, 213, '.cram'],
  [false, 229, '.zip'],
] as const)('mirrors server UTF-16 scratch and output limits for %s', (cram, limit, suffix) => {
  const folder = (n: number) => 'C:/' + 'a'.repeat(n - 5) + '📂'
  expect(exceedsReadPath(folder(limit), 'x' + suffix, cram)).toBe(false)
  expect(exceedsReadPath(folder(limit + 1), 'x' + suffix, cram)).toBe(true)
  const name = 'a'.repeat((cram ? 251 : 256) - 101 - suffix.length) + suffix
  expect(exceedsReadPath(folder(100), name, cram)).toBe(false)
  expect(exceedsReadPath(folder(101), name, cram)).toBe(true)
})
