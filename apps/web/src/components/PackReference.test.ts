// SPDX-License-Identifier: AGPL-3.0-only
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { createPinia } from 'pinia'
import { h, KeepAlive, nextTick, ref } from 'vue'
import { enableAutoUnmount, flushPromises, mount, type VueWrapper } from '@vue/test-utils'
import type { Job, ReferenceRecord } from '../api/types'
import { i18n } from '../i18n'
import { useLive } from '../stores/live'
import PackReference from './PackReference.vue'
import PathPicker from './PathPicker.vue'

const api = vi.hoisted(() => ({ get: vi.fn(), post: vi.fn() }))
vi.mock('../api/client', () => ({ api }))
const locale = i18n.global.locale.value
const folder = 'C:/synthetic-private'
const file = folder + '/demo.fa.gz'
const reference: ReferenceRecord = {
  id: 'new-ref',
  name: 'Demo',
  validation_status: 'verified',
  total_length: 64,
  total_bytes: 130,
  seq_count: 1,
  fasta_path: folder + '/demo.fa',
  fai_path: folder + '/demo.fa.fai',
  created_at: '',
  downloaded_at: null,
  license_url: null,
  linked_files: 0,
  release_id: null,
  source_uri: null,
}
const old = { ...reference, id: 'original', name: 'Existing reference' }
const running: Job = {
  id: 'import-1',
  kind: 'reference_import',
  state: 'running',
  params: { reference_id: reference.id },
  title: 'Reference import',
  progress_kind: 'exact',
  progress_value: 0.25,
  stage: null,
  bytes_written: null,
  input_file_id: null,
  input_redacted: null,
  output_path: folder + '/demo.fa',
  output_redacted: null,
  started_at: null,
  finished_at: null,
  created_at: '',
  command_summary: null,
  error_code: null,
  error_message: null,
  tool_versions: null,
  result: null,
}
const completed: Job = { ...running, state: 'completed' }
const jobUrl = '/api/v1/jobs/' + running.id
const start = '[data-test=fasta-import]'
const browse = '[data-test=fasta-pick]'
const send = '[data-test=fasta-submit]'
const close = '[data-test=fasta-close]'
const choose = '[data-test=fasta-choose]'
const refresh = '[data-test=fasta-refresh]'
const cancel = 'button[aria-haspopup=dialog]'
const confirm = 'dialog .actions .danger'
const props = { selected: old.id, records: [old], align: true }
const global = () => ({ plugins: [createPinia(), i18n], stubs: { RouterLink: true, PathPicker: true } })
function render() {
  return mount(PackReference, { props, global: global() })
}
async function pick(w: VueWrapper, paths: string[] = [file]) {
  await w.get(browse).trigger('click')
  const picker = w.getComponent(PathPicker)
  expect(picker.props('multiple')).toBe(false)
  expect(picker.props('allowLocalPaths')).toBe(true)
  expect(picker.props('allowedSuffixes')).toEqual(
    expect.arrayContaining([
      'fa',
      'fna',
      'fasta',
      'fa.gz',
      'fna.gz',
      'fasta.gz',
      'fa.bgz',
      'fna.bgz',
      'fasta.bgz',
    ]),
  )
  expect(picker.props('filterExt')).toEqual(expect.arrayContaining(['fa', 'fasta', 'fna', 'gz', 'bgz']))
  picker.vm.$emit('pick', paths)
  picker.vm.$emit('close')
  await nextTick()
}
async function begin(w: VueWrapper) {
  await w.get(start).trigger('click')
  await pick(w)
  await w.get(send).trigger('click')
  await flushPromises()
}
function pending<T>() {
  let resolve!: (v: T) => void
  const promise = new Promise<T>((done) => {
    resolve = done
  })
  return { resolve, promise }
}
enableAutoUnmount(afterEach)
beforeEach(() => {
  i18n.global.locale.value = 'en'
  vi.resetAllMocks()
  api.get.mockResolvedValue(running)
  api.post.mockResolvedValue({ reference, job: running })
})
afterEach(() => {
  vi.useRealTimers()
  i18n.global.locale.value = locale
})

it('cancels the picker and the panel without submitting or changing an existing selection', async () => {
  const w = render()
  await w.get(start).trigger('click')
  expect(w.emitted('lock')).toEqual([[true]])
  await pick(w, [])
  expect(w.find(send).exists()).toBe(false)
  await pick(w, [file, file])
  expect(w.find(send).exists()).toBe(false)
  expect(w.get('[role=alert]').text()).toContain('one valid FASTA')
  await pick(w, [folder + '/bad\nname.fa'])
  expect(w.find(send).exists()).toBe(false)
  await pick(w, ['C:\\synthetic-private\\selected.fasta'])
  expect(w.get('bdi').text()).toBe('selected.fasta')
  expect(w.html()).not.toContain('synthetic-private')
  await pick(w, [])
  expect(w.text()).not.toContain('selected.fasta')
  expect(w.get('[role=status]').text()).toContain('Pending file cleared')
  expect(w.find(send).exists()).toBe(false)
  await w.get(close).trigger('click')
  expect(w.emitted('lock')).toEqual([[true], [false]])
  expect(w.get(start).attributes('aria-expanded')).toBe('false')
  expect(w.emitted('choose')).toBeUndefined()
  expect(w.props('selected')).toBe(old.id)
  expect(api.post).not.toHaveBeenCalled()
  await w.get(start).trigger('click')
  expect(w.find(send).exists()).toBe(false)
})

it('distinguishes same-named pending files on demand and discards the old path on close without pick', async () => {
  i18n.global.locale.value = 'zh-CN'
  const w = render()
  const toggle = '[data-test=fasta-path-toggle]'
  const source = '[data-test=fasta-source-path]'
  const first = 'C:\\synthetic-private\\A\\ref.fa'
  const second = 'C:\\synthetic-private\\B\\ref.fa'
  await w.get(start).trigger('click')
  await pick(w, [first])
  expect(w.get(toggle).attributes('aria-expanded')).toBe('false')
  expect(w.html()).not.toContain('synthetic-private')
  await w.get(toggle).trigger('click')
  expect(w.get(source).text()).toBe(first)
  expect(w.get(toggle).attributes('aria-expanded')).toBe('true')
  await w.get(toggle).trigger('keydown.esc')
  expect(w.html()).not.toContain('synthetic-private')
  await w.get(toggle).trigger('click')
  await w.get(browse).trigger('click')
  expect(w.find(send).exists()).toBe(false)
  expect(w.html()).not.toContain('synthetic-private')
  w.getComponent(PathPicker).vm.$emit('close')
  await nextTick()
  expect(w.find(send).exists()).toBe(false)
  expect(w.get('[role=status]').text()).toContain('已选参考不变')
  expect(w.props('selected')).toBe(old.id)
  expect(w.emitted('choose')).toBeUndefined()
  expect(api.post).not.toHaveBeenCalled()
  await pick(w, [first])
  await w.get(toggle).trigger('click')
  await pick(w, [second])
  expect(w.get('bdi').text()).toBe('ref.fa')
  expect(w.html()).not.toContain('synthetic-private')
  await w.get(toggle).trigger('click')
  expect(w.get(source).text()).toBe(second)
  await w.get(send).trigger('click')
  expect(w.html()).not.toContain('synthetic-private')
  expect(api.post).toHaveBeenCalledExactlyOnceWith('/api/v1/references/import', { path: second })
})

it('submits a compressed FASTA exactly once and requires a verified library entry plus explicit application', async () => {
  const w = render()
  const reply = pending<unknown>()
  api.post.mockReturnValueOnce(reply.promise)
  await w.get(start).trigger('click')
  await pick(w)
  expect(w.text()).toContain('Compressed references expand')
  expect(w.get('bdi').text()).toBe('demo.fa.gz')
  expect(w.html()).not.toContain(folder)
  expect(api.post).not.toHaveBeenCalled()
  await w.get(send).trigger('click')
  expect(w.get<HTMLButtonElement>(send).element.disabled).toBe(true)
  expect(w.get<HTMLButtonElement>(close).element.disabled).toBe(true)
  await w.get(send).trigger('click')
  expect(api.post).toHaveBeenCalledExactlyOnceWith('/api/v1/references/import', { path: file })
  reply.resolve({ reference, job: running })
  await flushPromises()
  expect(api.get).toHaveBeenCalledWith(jobUrl, expect.any(AbortSignal))
  expect(w.text()).toContain('25.0%')
  expect(w.html()).not.toContain(folder)
  useLive().updateJob(completed)
  await nextTick()
  expect(w.emitted('refresh')).toHaveLength(1)
  expect(w.find(choose).exists()).toBe(false)
  await w.setProps({ records: [old, { ...reference, validation_status: 'validating' }] })
  expect(w.find(choose).exists()).toBe(false)
  await w.get(refresh).trigger('click')
  expect(w.emitted('refresh')).toHaveLength(2)
  await w.setProps({ records: [old, reference], disabled: true })
  expect(w.find(choose).exists()).toBe(false)
  await w.setProps({ disabled: false })
  expect(w.emitted('choose')).toBeUndefined()
  expect(w.html()).not.toContain(folder)
  await w.get(choose).trigger('click')
  expect(w.emitted('choose')).toEqual([[reference.id]])
  expect(w.emitted('lock')?.slice(-1)).toEqual([[false]])
  expect(w.find('section').exists()).toBe(false)
  expect(api.post).toHaveBeenCalledTimes(1)
})

it.each([
  ['PATH_FORBIDDEN', 'Check folder permissions'],
  ['CONFLICT', 'Check the library'],
  ['DISK_SPACE_LOW', 'Free up disk space'],
  ['FORMAT_UNSUPPORTED', 'Choose one valid FASTA'],
  ['UNKNOWN', 'Import not confirmed'],
])('reports %s without rendering the supplied file or server error', async (code, message) => {
  api.post.mockRejectedValueOnce({ body: { code, detail: file, message_en: file }, message: file })
  const w = render()
  await begin(w)
  expect(w.get('[role=alert]').text()).toContain(message)
  expect(w.html()).not.toContain(folder)
  expect(w.html()).not.toContain('demo.fa.gz')
  expect(w.find(send).exists()).toBe(false)
  expect(w.emitted('choose')).toBeUndefined()
  expect(api.get).not.toHaveBeenCalled()
  await w.get(close).trigger('click')
  expect(w.props('selected')).toBe(old.id)
})

it.each([{ id: '../private' }, { params: { reference_id: old.id } }, { kind: 'reads_zip' }])(
  'rejects invalid task metadata before scheduling any polling %#',
  async (patch) => {
    api.post.mockResolvedValueOnce({ reference, job: { ...completed, ...patch } })
    const w = render()
    await begin(w)
    expect(w.get('[role=alert]').text()).toContain('Import not confirmed')
    expect(w.emitted('refresh')).toBeUndefined()
    expect(w.emitted('choose')).toBeUndefined()
    expect(w.find(choose).exists()).toBe(false)
    expect(api.get).not.toHaveBeenCalled()
  },
)

it('ignores updates for other tasks, kinds or references, and never revives a terminal task', async () => {
  const w = render()
  await w.setProps({ records: [old, reference] })
  await begin(w)
  const live = useLive()
  for (const event of [
    { ...completed, id: 'other' },
    { ...completed, kind: 'reads_zip' as const },
    { ...completed, params: { reference_id: old.id } },
  ]) {
    live.jobs[running.id] = event
    await nextTick()
    expect(w.emitted('refresh')).toBeUndefined()
    expect(w.find(choose).exists()).toBe(false)
    expect(w.text()).toContain('25.0%')
  }
  live.jobs[running.id] = completed
  await nextTick()
  live.jobs[running.id] = running
  await nextTick()
  expect(w.emitted('refresh')).toHaveLength(1)
  expect(w.find(choose).exists()).toBe(true)
  expect(w.emitted('choose')).toBeUndefined()
})

it('fails closed on an unrelated poll or transport failure and can refresh without a new import', async () => {
  api.get
    .mockResolvedValueOnce({ ...completed, params: { reference_id: old.id } })
    .mockRejectedValueOnce(new Error(file))
    .mockResolvedValueOnce(completed)
  const w = render()
  await begin(w)
  expect(w.get('[role=alert]').text()).toContain('Status unavailable')
  expect(w.emitted('refresh')).toBeUndefined()
  await w.get(refresh).trigger('click')
  await flushPromises()
  expect(w.html()).not.toContain(folder)
  expect(w.emitted('refresh')).toBeUndefined()
  await w.get(refresh).trigger('click')
  await flushPromises()
  expect(w.emitted('refresh')).toHaveLength(1)
  expect(w.find('[role=alert]').exists()).toBe(false)
  expect(api.post).toHaveBeenCalledTimes(1)
})

it('allows background verification and drops both stale polls and late events after closing', async () => {
  const request = pending<Job>()
  api.get.mockReturnValueOnce(request.promise)
  const w = render()
  await begin(w)
  const signal = api.get.mock.calls[0][1]
  expect(w.get(close).text()).toContain('Continue in background')
  await w.get(close).trigger('click')
  expect(signal.aborted).toBe(true)
  expect(w.emitted('lock')?.slice(-1)).toEqual([[false]])
  await w.get(start).trigger('click')
  request.resolve(completed)
  useLive().updateJob(completed)
  await flushPromises()
  expect(w.emitted('refresh')).toBeUndefined()
  expect(w.emitted('choose')).toBeUndefined()
  expect(w.find(browse).exists()).toBe(true)
  expect(api.post).toHaveBeenCalledTimes(1)
})

it('pauses polling while inactive and rechecks the same task when the panel is restored', async () => {
  const show = ref(true)
  const request = pending<Job>()
  api.get.mockReturnValueOnce(request.promise).mockResolvedValueOnce(completed)
  const host = mount(
    { render: () => h(KeepAlive, null, () => (show.value ? h(PackReference, props) : null)) },
    { global: global() },
  )
  const w = host.findComponent(PackReference)
  await begin(w)
  show.value = false
  await nextTick()
  expect(api.get.mock.calls[0][1].aborted).toBe(true)
  request.resolve(completed)
  useLive().updateJob(completed)
  useLive().reconnectTick++
  await flushPromises()
  expect(w.emitted('refresh')).toBeUndefined()
  expect(api.get).toHaveBeenCalledTimes(1)
  show.value = true
  await flushPromises()
  expect(api.get).toHaveBeenCalledTimes(2)
  expect(api.get).toHaveBeenLastCalledWith(jobUrl, expect.any(AbortSignal))
  expect(w.emitted('refresh')).toHaveLength(1)
  expect(w.emitted('choose')).toBeUndefined()
})

it('does not cancel a different reference even when the task ID and kind still match', async () => {
  const w = render()
  await begin(w)
  await w.get(cancel).trigger('click')
  api.get.mockResolvedValueOnce({ ...running, params: { reference_id: old.id } })
  await w.get(confirm).trigger('click')
  await flushPromises()
  expect(api.get).toHaveBeenLastCalledWith(jobUrl)
  expect(api.post).toHaveBeenCalledTimes(1)
  expect(w.get('dialog [role=alert]').text()).toContain('No change was requested')
  expect(w.emitted('choose')).toBeUndefined()
})

it('does not accept a cancellation reply referring to another reference', async () => {
  const w = render()
  await begin(w)
  await w.get(cancel).trigger('click')
  api.post.mockResolvedValueOnce({ ...running, params: { reference_id: old.id }, state: 'cancelled' })
  await w.get(confirm).trigger('click')
  await flushPromises()
  expect(api.post).toHaveBeenLastCalledWith(jobUrl + '/cancel')
  expect(w.get('dialog [role=alert]').text()).toContain('outcome is unknown')
  expect(w.emitted('refresh')).toBeUndefined()
  expect(w.emitted('choose')).toBeUndefined()
})

it('does not restore a cancel button when an older running poll arrives after the stop request', async () => {
  const prior = pending<Job>()
  api.get.mockReturnValueOnce(prior.promise)
  const w = render()
  await begin(w)
  await w.get(cancel).trigger('click')
  api.post.mockResolvedValueOnce({ ...running, state: 'cancel_requested' })
  await w.get(confirm).trigger('click')
  await flushPromises()
  expect(w.find(cancel).exists()).toBe(false)
  prior.resolve(running)
  await flushPromises()
  expect(w.find(cancel).exists()).toBe(false)
  expect(w.find(refresh).exists()).toBe(true)
  expect(api.post).toHaveBeenCalledTimes(2)
  useLive().updateJob({ ...running, state: 'cancelled' })
  await nextTick()
  expect(w.find(refresh).exists()).toBe(false)
  expect(w.emitted('choose')).toBeUndefined()
})

it('stops scheduling polls after closing a running import', async () => {
  vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] })
  const w = render()
  useLive().connected = false
  await begin(w)
  expect(api.get).toHaveBeenCalledTimes(1)
  await vi.advanceTimersByTimeAsync(2000)
  expect(api.get).toHaveBeenCalledTimes(2)
  await w.get(close).trigger('click')
  await vi.advanceTimersByTimeAsync(16000)
  expect(api.get).toHaveBeenCalledTimes(2)
  expect(api.post).toHaveBeenCalledTimes(1)
})

it('requires confirmation before cancelling only the running import, and retains the previous selection', async () => {
  const w = render()
  await begin(w)
  await w.get(cancel).trigger('click')
  await w.get('dialog button[autofocus]').trigger('click')
  expect(api.post).toHaveBeenCalledTimes(1)
  await w.get(cancel).trigger('click')
  api.post.mockResolvedValueOnce({ ...running, state: 'cancel_requested' })
  await w.get(confirm).trigger('click')
  await flushPromises()
  expect(api.post).toHaveBeenLastCalledWith(jobUrl + '/cancel')
  expect(w.find(cancel).exists()).toBe(false)
  useLive().updateJob({ ...running, state: 'cancelled', error_message: file })
  await nextTick()
  expect(w.text()).toContain('previous selection is unchanged')
  expect(w.html()).not.toContain(folder)
  expect(w.emitted('choose')).toBeUndefined()
  expect(w.emitted('refresh')).toBeUndefined()
  await w.get(close).trigger('click')
  expect(w.props('selected')).toBe(old.id)
})

it.each(['failed', 'interrupted'] as const)(
  'does not apply a %s verification or echo its backend message',
  async (state) => {
    i18n.global.locale.value = 'zh-CN'
    const w = render()
    await begin(w)
    useLive().updateJob({ ...running, state, error_message: file })
    await nextTick()
    expect(w.text()).toContain('原有选择未变')
    expect(w.html()).not.toContain(folder)
    expect(w.emitted('choose')).toBeUndefined()
    expect(w.find(choose).exists()).toBe(false)
  },
)

it.each([0, 4_000_000_001])(
  'disallows %i bp for CRAM but permits recording the reference for ZIP',
  async (length) => {
    api.post.mockResolvedValueOnce({ reference, job: completed })
    const w = render()
    await begin(w)
    expect(api.get).not.toHaveBeenCalled()
    await w.setProps({ records: [old, { ...reference, total_length: length }] })
    expect(w.text()).toContain('Outside the CRAM length range')
    expect(w.find(choose).exists()).toBe(false)
    await w.setProps({ records: [old, { ...reference, total_length: 4_000_000_000 }] })
    expect(w.find(choose).exists()).toBe(true)
    await w.setProps({ records: [old, { ...reference, total_length: length }], align: false })
    await w.get(choose).trigger('click')
    expect(w.emitted('choose')).toEqual([[reference.id]])
  },
)
