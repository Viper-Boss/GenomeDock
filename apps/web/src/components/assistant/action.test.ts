// SPDX-License-Identifier: AGPL-3.0-only
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { createPinia } from 'pinia'
import { i18n } from '../../i18n'
import { useApp } from '../../stores/app'
import { useLive } from '../../stores/live'
import AssistantAction from './AssistantAction.vue'
import ReadPack from '../ReadPack.vue'
import InstrumentPack from '../InstrumentPack.vue'
import type { ActionKind } from './action'

const api = vi.hoisted(() => ({ get: vi.fn(), post: vi.fn(), job: vi.fn(), push: vi.fn(), key: vi.fn() }))
vi.mock('../../api/client', () => ({ api, requestId: api.key, errorText: String }))
vi.mock('vue-router', () => ({ useRouter: () => ({ push: api.push }), useRoute: () => ({ query: {} }) }))

const file = (id: string, format: string, name: string) => ({
  id,
  format,
  display_name: name,
  path: '/private/' + name,
  exists: true,
  byte_size: 1200,
  mtime: 'a',
  created_at: 'b',
  sha256: id.padEnd(64, '0'),
})
const files = [
  file('a', 'fastq', 'Demo_R1.fq'),
  file('b', 'fastq', 'Demo_R2.fq'),
  file('c', 'bam', 'Demo.bam'),
  { ...file('d', 'bam', 'Demo.bam'), path: '/other/Demo.bam' },
  { ...file('e', 'bam', 'Missing.bam'), exists: false },
]
const reference = {
  name: 'Local FASTA',
  id: 'ref',
  validation_status: 'verified',
  fasta_path: '/private/ref.fa',
  total_length: 1000,
  seq_count: 1,
  total_bytes: 1400,
}
const filesUrl = '/api/v1/files/'
const jobs = '/api/v1/jobs'
const pick = '[data-test=assistant-file]'
const confirm = '[data-test=assistant-confirm]'
const submit = '[data-test=assistant-submit]'
const checkZip = '[data-test=assistant-zip-confirm]'
const pack = '[data-test=pack-start]'
const first = '[data-test=read-first]'
const second = '[data-test=read-second]'
const refs = '[data-test=pack-reference]'
const original = i18n.global.locale.value
function open(kind: ActionKind, fileIds: string[] = [], referenceId?: string, active = true) {
  const pinia = createPinia()
  useApp(pinia).auth = { authenticated: true, mode: 'server', setup_required: false }
  return mount(AssistantAction, {
    props: { kind, fileIds, referenceId, active },
    global: { plugins: [pinia, i18n], stubs: { RouterLink: true, PathPicker: true } },
  })
}
function delayed<T>() {
  let resolve!: (result: T) => void
  const promise = new Promise<T>((accept) => {
    resolve = accept
  })
  return { promise, resolve }
}
enableAutoUnmount(afterEach)
beforeEach(() => {
  vi.resetAllMocks()
  i18n.global.locale.value = 'en'
  api.key.mockReturnValue('key')
  api.get.mockImplementation(async (url: string) => {
    if (url.includes('/files?')) return { items: files, total: files.length }
    if (url.startsWith(filesUrl)) return { file: files.find((f) => url === filesUrl + f.id) }
    if (url.endsWith('/references'))
      return [reference, { ...reference, id: 'bad', validation_status: 'pending' }]
    if (url.endsWith('/settings/storage')) return { output_dir: '' }
    if (url.endsWith('/engines'))
      return { minimap2: { ok: true, version: '2.31-r1302' }, samtools: { ok: true } }
    throw new Error()
  })
  api.post.mockImplementation(async (url: string, body: { format?: string }, signal?: AbortSignal) => {
    if (url === jobs) return api.job(body, signal)
    if (url === '/api/v1/instrument/preview')
      return {
        files: 1,
        bytes: 800,
        skipped: 0,
        estimated_output_bytes: 18000000,
        formats: { bcl: 1 },
        fingerprint: 'ab'.repeat(32),
      }
    if (url === '/api/v1/files/search') {
      const items = files.filter((f) => f.format === body.format)
      return { items, total: items.length }
    }
    throw new Error()
  })
  api.job.mockImplementation(async (body) => ({
    id: 'job',
    kind: body.kind,
    input_file_id: body.file_id ?? null,
    params: { request: body, second_file_id: body.second_file_id, reference_id: body.reference_id },
  }))
})
afterEach(() => {
  i18n.global.locale.value = original
  expect(api.push).not.toHaveBeenCalled()
})

it('only sends a fresh confirmed selection; never exposes paths or submits twice', async () => {
  const w = open('sha256')
  await flushPromises()
  expect(w.html()).not.toContain('/private/')
  expect(w.text()).not.toContain('Missing.bam')
  expect(w.get(submit).attributes('disabled')).toBeDefined()
  await w.get(pick).setValue('a')
  await w.get(confirm).setValue(true)
  await w.get(pick).setValue('c')
  expect(w.get<HTMLInputElement>(confirm).element.checked).toBe(false)
  expect(w.emitted('context')?.slice(-1)).toEqual([[['c'], undefined]])
  expect(api.job).not.toHaveBeenCalled()
  await w.get(confirm).setValue(true)
  const trigger = w.get(submit)
  await Promise.all([trigger.trigger('click'), trigger.trigger('click')])
  await flushPromises()
  expect(api.job).toHaveBeenCalledOnce()
  expect(api.job.mock.calls[0][0]).toEqual({ file_id: 'c', kind: 'sha256', client_request_id: 'key' })
  expect(w.emitted('submitted')).toEqual([['job']])
  expect(w.find(submit).exists()).toBe(false)
})

it('restricts quickcheck to available alignments; search never includes private text in a URL', async () => {
  i18n.global.locale.value = 'zh-CN'
  const w = open('quickcheck', ['a'])
  await flushPromises()
  expect(w.text()).not.toContain('Demo_R1')
  expect(w.text()).toContain('格式不符')
  await w.get('input[type=search]').setValue('私人')
  await w.get('form').trigger('submit')
  await flushPromises()
  expect(api.post.mock.calls.every(([url]) => url === '/api/v1/files/search')).toBe(true)
  expect(api.get.mock.calls.every(([url]) => !url.includes('私人'))).toBe(true)
  await w.get(pick).setValue('d')
  await w.get('button[aria-expanded]').trigger('click')
  expect(w.text()).toContain('/other/Demo.bam')
  await w.get(confirm).setValue(true)
  await w.get(submit).trigger('click')
  await flushPromises()
  expect(api.job.mock.calls[0][0]).toEqual({ kind: 'quickcheck', file_id: 'd', client_request_id: 'key' })
})

it('handles ambiguity, registration changes, and metadata drift before creating a job', async () => {
  const w = open('sha256', ['a', 'b'])
  await flushPromises()
  expect(w.get<HTMLSelectElement>(pick).element.value).toBe('')
  await w.get(pick).setValue('a')
  await w.get(confirm).setValue(true)
  useLive().filesTick++
  await flushPromises()
  expect(w.get<HTMLInputElement>(confirm).element.checked).toBe(false)
  await w.get(pick).setValue('a')
  await w.get(confirm).setValue(true)
  api.get.mockResolvedValueOnce({ file: { ...files[0], mtime: 'changed' } })
  await w.get(submit).trigger('click')
  await flushPromises()
  expect(api.job).not.toHaveBeenCalled()
  expect(w.text()).toContain('changed')
  expect(w.emitted('busy')).toEqual([[true], [false]])
})

it('keeps the same turn busy across the confirmation check and the job response', async () => {
  const w = open('quickcheck', ['c'])
  await flushPromises()
  const detail = delayed<unknown>()
  const result = delayed<unknown>()
  api.get.mockReturnValueOnce(detail.promise)
  api.job.mockReturnValueOnce(result.promise)
  await w.get(confirm).setValue(true)
  expect(w.emitted('busy')).toBeUndefined()
  await w.get(submit).trigger('click')
  expect(w.emitted('busy')).toEqual([[true]])
  expect(api.job).not.toHaveBeenCalled()
  detail.resolve({ file: files[2] })
  await flushPromises()
  await w.get(submit).trigger('click')
  expect(api.job).toHaveBeenCalledOnce()
  expect(w.emitted('busy')).toEqual([[true]])
  result.resolve({
    id: 'job',
    input_file_id: 'c',
    kind: 'quickcheck',
    params: { request: api.job.mock.calls[0][0] },
  })
  await flushPromises()
  expect(w.emitted('busy')).toEqual([[true], [false]])
  expect(w.emitted('submitted')).toEqual([['job']])
})

it('keeps one idempotency key after a lost response and rejects the wrong receipt', async () => {
  const w = open('sha256', ['a'])
  await flushPromises()
  api.job
    .mockRejectedValueOnce(new Error('/private/test'))
    .mockResolvedValueOnce({ id: 'wrong', input_file_id: 'b', kind: 'sha256' })
  for (const n of [1, 2, 3]) {
    await w.get(confirm).setValue(true)
    await w.get(submit).trigger('click')
    await flushPromises()
    if (n < 3) {
      expect(w.text()).not.toContain('/private/')
      expect(w.emitted('submitted')).toBeUndefined()
    }
  }
  expect(api.key).toHaveBeenCalledOnce()
  expect(w.emitted('busy')).toEqual([[true], [false], [true], [false], [true], [false]])
  expect(w.emitted('submitted')).toEqual([['job']])
})

it('aborts a pending validation when a conversation is closed and does not reactivate it', async () => {
  const w = open('sha256', ['a'])
  await flushPromises()
  const pending = delayed<unknown>()
  api.get.mockReturnValueOnce(pending.promise)
  await w.get(confirm).setValue(true)
  await w.get(submit).trigger('click')
  await w.setProps({ active: false })
  expect(w.emitted('busy')).toEqual([[true], [false]])
  expect(api.get.mock.calls.slice(-1)[0][1].aborted).toBe(true)
  await w.setProps({ active: true })
  pending.resolve({ file: files[0] })
  await flushPromises()
  expect(w.find(submit).exists()).toBe(false)
  expect(api.job).not.toHaveBeenCalled()
})

it('requires an explicit layout for a single FASTQ and resets consent after editing', async () => {
  const w = open('reads_zip', ['a'])
  await flushPromises()
  expect(w.get<HTMLSelectElement>(first).element.value).toBe('a')
  expect(w.find('input[name=assistant-read-layout]:checked').exists()).toBe(false)
  expect(w.find('#batch-mode').exists()).toBe(false)
  expect(w.find('[data-test=import-reads]').exists()).toBe(false)
  await w.get('input[value=single]').setValue()
  await w.get(checkZip).setValue(true)
  await w.get('#assistant-pack-name').setValue('demo.zip')
  expect(w.get<HTMLInputElement>(checkZip).element.checked).toBe(false)
  expect(w.get(pack).attributes('disabled')).toBeDefined()
  await w.get(checkZip).setValue(true)
  await w.get(pack).trigger('click')
  await flushPromises()
  expect(api.job.mock.calls[0][0]).toMatchObject({ kind: 'reads_zip', file_id: 'a', second_file_id: null })
  expect(w.emitted('submitted')).toEqual([['job']])
})

it('revalidates paired reads, reference and CRAM controls before emitting only IDs', async () => {
  const w = open('reads_cram', ['a', 'b'], 'ref')
  await flushPromises()
  expect(w.get<HTMLSelectElement>(second).element.value).toBe('b')
  expect(w.get<HTMLSelectElement>(refs).element.value).toBe('ref')
  expect(w.get(pack).attributes('disabled')).toBeDefined()
  expect(api.job).not.toHaveBeenCalled()
  await w.get('[data-test=confirm-cram]').setValue(true)
  await w.get(pack).trigger('click')
  await flushPromises()
  expect(api.job.mock.calls[0][0]).toMatchObject({
    kind: 'reads_cram',
    file_id: 'a',
    second_file_id: 'b',
    reference_id: 'ref',
  })
  expect(w.emitted('context')?.slice(-1)).toEqual([[['a', 'b'], 'ref']])
  expect(w.emitted('busy')).toEqual([[true], [false]])
  expect(w.emitted('submitted')).toEqual([['job']])
})

it('does not reuse a stale pair or an unverified reference', async () => {
  const w = open('reads_cram', ['b', 'a'], 'bad')
  await flushPromises()
  expect(w.find('[data-test=read-pair-rejected]').exists()).toBe(true)
  expect(w.get<HTMLSelectElement>(first).element.value).toBe('')
  expect(w.text()).toContain('Reference unavailable')
  expect(w.get(pack).attributes('disabled')).toBeDefined()
  expect(api.job).not.toHaveBeenCalled()
})

it('only accepts instrument ZIP after an explicit folder preview and confirmation', async () => {
  const w = open('instrument_zip', [], 'ref')
  await flushPromises()
  await w.get('#assistant-instrument-source').setValue('/private/demo')
  await w.get('form').trigger('submit')
  await flushPromises()
  await w.get('#assistant-instrument-output').setValue('/private/target')
  await w.get('#assistant-instrument-confirm').setValue(true)
  expect(w.emitted('busy')).toBeUndefined()
  expect(api.job).not.toHaveBeenCalled()
  await w.get('#assistant-instrument-start').trigger('click')
  await flushPromises()
  expect(api.job.mock.calls[0][0]).toMatchObject({
    kind: 'instrument_zip',
    reference_id: 'ref',
    instrument: { directory: '/private/demo', confirmed: true, fingerprint: 'ab'.repeat(32) },
  })
  expect(w.emitted('busy')).toEqual([[true], [false]])
  expect(w.emitted('submitted')).toEqual([['job']])
})

it.each(['reads_zip', 'instrument_zip'] as const)(
  'unlocks %s after a timeout; only a fresh consent retries the same request',
  async (kind) => {
    const reads = kind === 'reads_zip'
    const w = open(kind, reads ? ['a'] : [])
    await flushPromises()
    if (reads) await w.get('input[value=single]').setValue()
    else {
      await w.get('#assistant-instrument-source').setValue('/private/demo')
      await w.get('form').trigger('submit')
      await flushPromises()
      await w.get('#assistant-instrument-output').setValue('/private/target')
    }
    const consent = reads ? checkZip : '#assistant-instrument-confirm'
    const button = reads ? pack : '#assistant-instrument-start'
    api.job.mockImplementationOnce(
      (_, signal: AbortSignal) =>
        new Promise((_, reject) => {
          signal.addEventListener('abort', () => reject(Error('/private/timeout')), { once: true })
        }),
    )
    vi.useFakeTimers()
    try {
      await w.get(consent).setValue(true)
      await w.get(button).trigger('click')
      expect(w.emitted('busy')).toEqual([[true]])
      await vi.advanceTimersByTimeAsync(60001)
      expect(w.emitted('busy')).toEqual([[true], [false]])
      expect(w.emitted('submitted')).toBeUndefined()
      expect(w.text()).toContain('Submission not confirmed')
      expect(w.text()).not.toContain('/private/timeout')
      expect(w.get<HTMLInputElement>(consent).element.checked).toBe(false)
      await w.get(button).trigger('click')
      expect(api.job).toHaveBeenCalledOnce()
    } finally {
      vi.useRealTimers()
    }
    await w.get(consent).setValue(true)
    await w.get(button).trigger('click')
    await flushPromises()
    expect(api.key).toHaveBeenCalledOnce()
    expect(api.job.mock.calls[1][0]).toEqual(api.job.mock.calls[0][0])
    expect(api.job.mock.calls[1][1].aborted).toBe(false)
    expect(w.emitted('busy')).toEqual([[true], [false], [true], [false]])
    expect(w.emitted('submitted')).toEqual([['job']])
  },
)

it('ignores a delayed ZIP response after logout', async () => {
  const w = open('reads_zip', ['a'])
  await flushPromises()
  const pending = delayed<unknown>()
  api.job.mockReturnValueOnce(pending.promise)
  await w.get('input[value=single]').setValue()
  await w.get(checkZip).setValue(true)
  await w.get(pack).trigger('click')
  useApp().clearSession()
  await flushPromises()
  expect(api.job.mock.calls[0][1].aborted).toBe(true)
  pending.resolve({ id: 'job', kind: 'reads_zip', input_file_id: 'a', params: { second_file_id: null } })
  await flushPromises()
  expect(w.emitted('submitted')).toBeUndefined()
})

it('never requests a path from an invalid ID and leaves the form usable when a contextual file is gone', async () => {
  const invalid = open('sha256', ['../../file'])
  await flushPromises()
  expect(api.get.mock.calls.some(([url]) => url.includes('../'))).toBe(false)
  expect(invalid.get(submit).attributes('disabled')).toBeDefined()
  const gone = open('quickcheck', ['gone'])
  await flushPromises()
  expect(gone.get('[data-test=assistant-error]').text()).toContain('unavailable')
  await gone.get(pick).setValue('c')
  await gone.get(confirm).setValue(true)
  expect(gone.get(submit).attributes('disabled')).toBeUndefined()
  expect(api.job).not.toHaveBeenCalled()
})

it('does not accept a receipt from a differently configured archive', async () => {
  api.job.mockResolvedValueOnce({
    kind: 'reads_zip',
    id: 'wrong',
    input_file_id: 'a',
    params: { second_file_id: 'b', reference_id: null },
  })
  const w = open('reads_zip', ['a'])
  await flushPromises()
  await w.get('input[value=single]').setValue()
  await w.get(checkZip).setValue(true)
  await w.get(pack).trigger('click')
  await flushPromises()
  expect(w.emitted('submitted')).toBeUndefined()
  expect(w.get<HTMLInputElement>(checkZip).element.checked).toBe(false)
})

it('does not fetch a library or create a task for an inactive turn', async () => {
  const w = open('sha256', ['a'], undefined, false)
  await flushPromises()
  expect(w.find(pick).exists()).toBe(false)
  expect(api.get).not.toHaveBeenCalled()
  expect(api.post).not.toHaveBeenCalled()
})

it('isolates live assistant controls from a parked manual pack form', async () => {
  const pinia = createPinia()
  useApp(pinia).auth = { authenticated: true, mode: 'server', setup_required: false }
  const w = mount(
    {
      components: { ReadPack, InstrumentPack, AssistantAction },
      template:
        '<div><div inert><ReadPack initial-file="a" /><InstrumentPack /></div>' +
        '<AssistantAction kind="reads_zip" :file-ids="[&quot;a&quot;]" /></div>',
    },
    {
      attachTo: document.body,
      global: { plugins: [pinia, i18n], stubs: { RouterLink: true, PathPicker: true } },
    },
  )
  await flushPromises()
  const manual = w.get<HTMLInputElement>('input[name=read-layout][value=paired]')
  await manual.setValue()
  await w.get('[data-test=assistant-missing]').trigger('click')
  expect(document.activeElement).toBe(w.get('input[name=assistant-read-layout][value=single]').element)
  expect(manual.element.checked).toBe(true)
  await w.get('input[name=assistant-read-layout][value=single]').setValue()
  await flushPromises()
  expect(manual.element.checked).toBe(true)
  expect(w.find('.assistant-action #assistant-archive-space-check').exists()).toBe(true)
  const ids = w.findAll('[id]').map((node) => node.attributes('id'))
  expect(new Set(ids).size).toBe(ids.length)
  expect(api.job).not.toHaveBeenCalled()
})
