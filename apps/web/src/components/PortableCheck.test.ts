// SPDX-License-Identifier: AGPL-3.0-only
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { createPinia } from 'pinia'
import { i18n } from '../i18n'
import { useLive } from '../stores/live'
import PortableCheck from './PortableCheck.vue'
import PathPicker from './PathPicker.vue'

const mock = vi.hoisted(() => ({ get: vi.fn(), post: vi.fn(), id: vi.fn() }))
vi.mock('../api/client', () => ({ api: mock, requestId: mock.id }))
const source = 'a'.repeat(64),
  index = 'b'.repeat(64),
  reference = 'c'.repeat(64)
const folder = '/synthetic-private/'
const zip = source + '  backup.zip\n'
const cram = source + '  run.cram\n' + index + '  run.cram.crai\n'
const job = { id: 'job-1', kind: 'pack_verify' }
const record = {
  schema: 1,
  kind: 'reads_cram',
  sha256: source,
  index_sha256: index,
  reference: { sha256: reference, sequence_count: 1, bases: 50, assembly: null },
}
const refRecord = {
  id: 'demo',
  name: 'private-name.fa',
  fasta_path: folder + 'private-name.fa',
  total_length: 50,
  validation_status: 'verified',
}
const locale = i18n.global.locale.value
enableAutoUnmount(afterEach)
beforeEach(() => {
  vi.resetAllMocks()
  i18n.global.locale.value = 'zh-CN'
  mock.id.mockReturnValueOnce('initial').mockReturnValue('second')
  mock.post.mockResolvedValue(job)
  mock.get.mockResolvedValue([refRecord, { ...refRecord, id: 'stale', validation_status: 'pending' }])
})
afterEach(() => {
  i18n.global.locale.value = locale
  vi.restoreAllMocks()
})
function render() {
  return mount(PortableCheck, {
    attachTo: document.body,
    global: { plugins: [createPinia(), i18n], stubs: { RouterLink: true, PathPicker: true } },
  })
}
type Panel = ReturnType<typeof render>
const check = '#portable-consent',
  start = '#portable-start',
  optional = '#portable-reference'
const refSelect = '#portable-reference-id'
const disabled = (w: Panel, selector: string) => w.get(selector).attributes('disabled') !== undefined
function file(content: string | Uint8Array) {
  const bytes = typeof content === 'string' ? new TextEncoder().encode(content) : content
  return {
    name: 'private-name.txt',
    size: bytes.byteLength,
    arrayBuffer: vi.fn().mockResolvedValue(bytes.buffer),
  }
}
async function upload(w: Panel, data: ReturnType<typeof file>, selector = '#portable-file') {
  const input = w.get(selector)
  Object.defineProperty(input.element, 'files', { configurable: true, value: [data] })
  await input.trigger('change')
  await flushPromises()
}
async function paste(w: Panel, content = zip) {
  await w.get('#portable-paste').trigger('click')
  await w.get('#portable-text').setValue(content)
  await w.get('#portable-parse').trigger('click')
  await flushPromises()
}
async function choose(w: Panel, paths = [folder + 'backup.zip']) {
  await w.get('#portable-pick').trigger('click')
  const picker = w.getComponent(PathPicker)
  expect(picker.props('multiple')).toBe(false)
  picker.vm.$emit('pick', paths)
  picker.vm.$emit('close')
  await flushPromises()
}
async function prepareReference() {
  const w = render()
  await paste(w, cram)
  await choose(w, [folder + 'run.cram'])
  await w.get(optional).setValue(true)
  await upload(w, file(JSON.stringify(record)), '#portable-json')
  return w
}

it('parses pasted data locally, hides identifying fields, and submits only on explicit confirmation', async () => {
  const w = render()
  expect(disabled(w, '#portable-pick')).toBe(true)
  const storage = vi.spyOn(Storage.prototype, 'setItem')
  await paste(w)
  expect(document.activeElement).toBe(w.get('#portable-pick').element)
  await choose(w)
  expect(w.find('#portable-text').exists()).toBe(false)
  expect(w.html()).not.toContain(folder)
  expect(w.html()).not.toContain('backup.zip')
  expect(w.html()).not.toContain(source)
  await w.get('#portable-reveal').trigger('click')
  expect(w.text()).toContain(folder + 'backup.zip')
  await w.get('#portable-reveal').trigger('click')
  expect(disabled(w, start)).toBe(true)
  await w.get(check).setValue(true)
  expect(mock.get).not.toHaveBeenCalled()
  expect(mock.post).not.toHaveBeenCalled()
  expect(storage).not.toHaveBeenCalled()
  await w.get(start).trigger('click')
  await flushPromises()
  expect(mock.post).toHaveBeenCalledExactlyOnceWith('/api/v1/jobs', {
    kind: 'pack_verify',
    portable: { path: folder + 'backup.zip', sha256: source, index_sha256: null },
    client_request_id: 'initial',
  })
  expect(w.emitted('created')).toEqual([[job]])
  expect(w.find('[data-test=portable-ready]').exists()).toBe(false)
})

it('supports English, Escape, strict UTF-8, large file rejection and a stale file read', async () => {
  i18n.global.locale.value = 'en'
  const w = render()
  await w.get('#portable-paste').trigger('click')
  await flushPromises()
  expect(document.activeElement).toBe(w.get('#portable-text').element)
  await w.get('#portable-text').trigger('keydown', { key: 'Escape' })
  expect(w.find('#portable-text').exists()).toBe(false)
  const huge = file('x'.repeat(2049))
  await upload(w, huge)
  expect(huge.arrayBuffer).not.toHaveBeenCalled()
  expect(w.get('#portable-error').text()).toContain('2 KiB')
  await upload(w, file(new Uint8Array([255, 254])))
  expect(w.get('#portable-error').text()).toContain('Invalid list')
  const slow = file(cram)
  let finish!: (value: ArrayBuffer) => void
  slow.arrayBuffer.mockReturnValue(
    new Promise((resolve) => {
      finish = resolve
    }),
  )
  await upload(w, slow)
  await upload(w, file(zip))
  finish(new TextEncoder().encode(cram).buffer)
  await flushPromises()
  expect(w.get('[data-test=portable-ready]').text()).toContain('ZIP')
  expect(w.text()).not.toContain('private-name')
  expect(mock.post).not.toHaveBeenCalled()
})

it('rejects renamed files and discards stale path and consent on cancel, clear and invalid replacement', async () => {
  const w = render()
  await upload(w, file(zip))
  await choose(w, [folder + 'Backup.zip'])
  expect(w.get('#portable-error').text()).toContain('原名')
  expect(disabled(w, check)).toBe(true)
  await choose(w)
  await w.get(check).setValue(true)
  await choose(w, [])
  expect(disabled(w, check)).toBe(true)
  await choose(w)
  expect(disabled(w, start)).toBe(true)
  await upload(w, file('x'))
  expect(disabled(w, check)).toBe(true)
  expect(w.find('[data-test=portable-ready]').exists()).toBe(false)
  await w.get('#portable-clear').trigger('click')
  expect(w.find('#portable-error').exists()).toBe(false)
  expect(mock.post).not.toHaveBeenCalled()
})

it('requires both hashes before listing verified references and protects the local reference name', async () => {
  const w = render()
  await paste(w, cram)
  await choose(w, [folder + 'run.cram'])
  await w.get(check).setValue(true)
  await w.get(optional).setValue(true)
  expect(disabled(w, check)).toBe(true)
  const huge = file('x'.repeat(2049))
  for (const candidate of [
    huge,
    file(new Uint8Array([255])),
    file('{'),
    file(JSON.stringify({ ...record, sha256: reference })),
    file(JSON.stringify({ ...record, index_sha256: reference })),
  ]) {
    await upload(w, candidate, '#portable-json')
    expect(w.find('#portable-reference-error').exists()).toBe(true)
    expect(disabled(w, check)).toBe(true)
    expect(mock.get).not.toHaveBeenCalled()
  }
  expect(huge.arrayBuffer).not.toHaveBeenCalled()
  await upload(w, file(JSON.stringify(record)), '#portable-json')
  expect(mock.get).toHaveBeenCalledExactlyOnceWith('/api/v1/references', expect.any(AbortSignal))
  expect(w.get('[data-test=portable-reference-ready]').text()).toContain('50 bp')
  expect(w.find('option[value=stale]').exists()).toBe(false)
  expect(w.html()).not.toContain(refRecord.name)
  expect(disabled(w, check)).toBe(true)
  await w.get(refSelect).setValue(refRecord.id)
  await w.get(check).setValue(true)
  await w.get(start).trigger('click')
  await flushPromises()
  expect(mock.post).toHaveBeenCalledExactlyOnceWith('/api/v1/jobs', {
    kind: 'pack_verify',
    reference_id: 'demo',
    client_request_id: 'initial',
    portable: { path: folder + 'run.cram', sha256: source, index_sha256: index, reference_sha256: reference },
  })
})

it('invalidates a reference on library updates and omits both fields after opt-out', async () => {
  const w = await prepareReference()
  await w.get(refSelect).setValue('demo')
  await w.get(check).setValue(true)
  useLive().refsTick++
  await flushPromises()
  expect(disabled(w, check)).toBe(true)
  await w.get(refSelect).setValue('demo')
  await w.get(check).setValue(true)
  await w.get(optional).setValue(false)
  expect(disabled(w, start)).toBe(true)
  await w.get(check).setValue(true)
  await w.get(start).trigger('click')
  await flushPromises()
  expect(mock.post).toHaveBeenCalledExactlyOnceWith('/api/v1/jobs', {
    kind: 'pack_verify',
    client_request_id: 'initial',
    portable: { path: folder + 'run.cram', sha256: source, index_sha256: index },
  })
})

it('keeps the archive but clears the inaccessible reference and consent on a stale library response', async () => {
  const w = await prepareReference()
  await w.get(refSelect).setValue('demo')
  await w.get(check).setValue(true)
  mock.post.mockRejectedValueOnce({ status: 409, body: { code: 'REFERENCE_MISMATCH', detail: folder } })
  await w.get(start).trigger('click')
  await flushPromises()
  expect(w.get('#portable-error').text()).toContain('参考')
  expect(w.text()).not.toContain(folder)
  expect((w.get(refSelect).element as HTMLSelectElement).value).toBe('')
  expect(disabled(w, check)).toBe(true)
  await w.get(refSelect).setValue('demo')
  expect(disabled(w, check)).toBe(false)
  expect(disabled(w, start)).toBe(true)
})

it('supports the optional reference with ZIP and forgets it on a new list', async () => {
  const w = render()
  await paste(w)
  await choose(w)
  await w.get(optional).setValue(true)
  await upload(
    w,
    file(JSON.stringify({ ...record, kind: 'reads_zip', index_sha256: null })),
    '#portable-json',
  )
  await w.get(refSelect).setValue('demo')
  await w.get(check).setValue(true)
  expect(disabled(w, start)).toBe(false)
  await upload(w, file(cram))
  expect(w.find(refSelect).exists()).toBe(false)
  expect((w.get(optional).element as HTMLInputElement).checked).toBe(false)
  expect(disabled(w, check)).toBe(true)
})

it('ignores a late library reply after the user switches lists', async () => {
  let finish!: (value: unknown) => void
  mock.get.mockReturnValueOnce(
    new Promise((resolve) => {
      finish = resolve
    }),
  )
  const w = await prepareReference()
  await upload(w, file(zip))
  expect(mock.get.mock.calls[0][1].aborted).toBe(true)
  finish([refRecord])
  await flushPromises()
  expect(w.find(refSelect).exists()).toBe(false)
  expect(disabled(w, check)).toBe(true)
})

it.each([400, 403, 404, 409, 422])(
  'clears rejected selection without echoing private errors (%i)',
  async (status) => {
    const w = render()
    await paste(w)
    await choose(w)
    await w.get(check).setValue(true)
    mock.post.mockRejectedValueOnce({ status, body: { detail: folder } })
    await w.get(start).trigger('click')
    await flushPromises()
    expect(w.find('#portable-error').exists()).toBe(true)
    expect(w.text()).not.toContain(folder)
    expect(disabled(w, check)).toBe(true)
  },
)

it('keeps the request key on ambiguous failure only for an unchanged selection', async () => {
  const w = render()
  await paste(w)
  await choose(w)
  mock.post.mockRejectedValueOnce({ status: 0 }).mockResolvedValueOnce({ kind: 'other', id: 'bad' })
  for (let i = 0; i < 3; i++) {
    if (i === 2) await choose(w)
    await w.get(check).setValue(true)
    await w.get(start).trigger('click')
    await flushPromises()
  }
  expect(mock.post.mock.calls.map((call) => call[1].client_request_id)).toEqual([
    'initial',
    'initial',
    'second',
  ])
  expect(w.emitted('created')).toEqual([[job]])
})

it('locks controls during submission and ignores responses after unmount', async () => {
  let finish!: (value: unknown) => void
  mock.post.mockReturnValueOnce(
    new Promise((resolve) => {
      finish = resolve
    }),
  )
  const w = render()
  await paste(w)
  await choose(w)
  await w.get(check).setValue(true)
  await w.get(start).trigger('click')
  for (const selector of [start, optional, '#portable-file', '#portable-pick', '#portable-clear'])
    expect(disabled(w, selector)).toBe(true)
  w.unmount()
  finish(job)
  await flushPromises()
  expect(w.emitted('created')).toBeUndefined()
})
