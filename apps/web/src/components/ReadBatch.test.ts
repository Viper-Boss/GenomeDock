// SPDX-License-Identifier: AGPL-3.0-only
import { beforeEach, afterEach, expect, it, vi } from 'vitest'
import { enableAutoUnmount, mount, flushPromises, RouterLinkStub } from '@vue/test-utils'
import { createPinia } from 'pinia'
import { defineComponent, nextTick } from 'vue'
import { i18n } from '../i18n'
import type { FileRecord, ReferenceRecord, Job } from '../api/types'
import { useLive } from '../stores/live'
import ReadBatch from './ReadBatch.vue'
import { prepareReadPlan, type ReadBatchDraft, type ReadPlan } from './readBatch'

const mocks = vi.hoisted(() => ({ get: vi.fn(), post: vi.fn(), requestId: vi.fn() }))
vi.mock('../api/client', () => ({ api: mocks, requestId: mocks.requestId }))
const locale = i18n.global.locale.value
const refGenome = {
  id: 'ref1',
  name: 'Assembly 1',
  validation_status: 'verified',
  fasta_path: '/private/asm.fa',
  seq_count: 1,
  total_length: 25,
  total_bytes: 26,
} as ReferenceRecord
function file(id: string) {
  return {
    id,
    display_name: id + '.fq.gz',
    format: 'fastq_gz',
    path: '/private/' + id + '.fq.gz',
    exists: true,
    byte_size: 1000,
    mtime: '2026-01-01',
    sha256: null,
  } as FileRecord
}
function draft(name: string, extra: Partial<ReadBatchDraft> = {}): ReadBatchDraft {
  return {
    first: file(name),
    second: null,
    reference: null,
    directory: '',
    outputName: name + '.zip',
    estimate: 20 * 1024 ** 2,
    ...extra,
  }
}
const pair = draft('a', { second: file('b'), reference: refGenome })
const plan = (r: ReadBatchDraft) => prepareReadPlan(r, []) as ReadPlan
function job(row: ReadBatchDraft, extra: Partial<Job> = {}) {
  return {
    id: 'job-' + row.first.id,
    kind: 'reads_zip',
    input_file_id: row.first.id,
    state: 'queued',
    params: {
      file_id: row.first.id,
      second_file_id: row.second?.id ?? null,
      reference_id: row.reference?.id ?? null,
    },
    ...extra,
  } as Job
}
function deferred<T>() {
  let done!: (value: T) => void
  const promise = new Promise<T>((resolve) => {
    done = resolve
  })
  return { promise, done }
}
const row = '[data-test=batch-row]'
const recheck = '[data-test=batch-recheck]'
const linked = '[data-test=batch-job]'
const render = () =>
  mount(ReadBatch, {
    props: { draft: pair, disabled: false },
    global: { plugins: [createPinia(), i18n], stubs: { RouterLink: RouterLinkStub } },
  })
type Wrapper = ReturnType<typeof render>
async function add(w: Wrapper, data: ReadBatchDraft) {
  await w.setProps({ draft: data })
  expect(w.vm.add()).toBe(true)
  await w.setProps({ draft: null })
}
async function submit(w: Wrapper) {
  await w.get('#batch-confirm').setValue(true)
  await w.get('#batch-submit').trigger('click')
  await flushPromises()
}
function states(w: Wrapper) {
  return w.findAll(row).map((r) => r.attributes('data-state'))
}
enableAutoUnmount(afterEach)
beforeEach(() => {
  vi.resetAllMocks()
  i18n.global.locale.value = 'en'
  let seq = 0
  mocks.requestId.mockImplementation(() => 'key-' + ++seq)
  mocks.get.mockImplementation(async (url: string) =>
    url.endsWith('/references') ? [refGenome] : { file: file(url.split('/').pop()!) },
  )
})
afterEach(() => {
  vi.useRealTimers()
  i18n.global.locale.value = locale
})

it.each([
  ['/a.fq', '/'],
  ['D:\\a.fq', 'D:\\'],
  ['C:/reads/a.fq', 'C:/reads'],
])('targets the actual input folder of %s when no directory was chosen', (path, directory) => {
  expect(plan(draft('a', { first: { ...file('a'), path } })).directory).toBe(directory)
})
it.each(['\\\\server\\share', '//nas/share'])(
  'requires a local output folder for UNC inputs from %s',
  (folder) => {
    const first = { ...file('a'), path: folder + '/a.fq' }
    expect(prepareReadPlan(draft('a', { first }), [])).toBe('directory')
    expect(prepareReadPlan(draft('a', { directory: folder }), [])).toBe('directory')
    expect(plan(draft('a', { first, directory: '/mnt/archive' })).directory).toBe('/mnt/archive')
  },
)
it('rejects reused inputs and normalized aliases in either slot, and colliding ZIPs in the same directory', () => {
  const existing = [plan(pair)]
  const check = (overrides: Partial<ReadBatchDraft>) => prepareReadPlan(draft('c', overrides), existing)
  expect(check({ first: { ...file('b'), path: '/different/f' } })).toBe('duplicate')
  expect(check({ second: { ...file('d'), path: '/PRIVATE//A.fq.gz' } })).toBe('duplicate')
  expect(check({ second: file('c') })).toBe('duplicate')
  expect(check({ directory: '/PRIVATE/', outputName: 'Ａ.zip' })).toBe('collision')
  expect(check({ directory: '/separate', outputName: 'a.zip' })).toMatchObject({ directory: '/separate' })
  expect(check({ first: { ...file('c'), exists: false } })).toBe('invalid')
  expect(check({ reference: { ...refGenome, validation_status: 'failed' } })).toBe('reference')
  for (const directory of ['..', '/safe/../other', 'C:', '\\\\?\\C:\\top', './rel', '/dir\npath']) {
    expect(check({ directory })).toBe('invalid')
  }
  for (const outputName of ['DIR/a.zip', 'CON.zip', 'A\u202e.zip', '-invalid.zip', 'x.cram']) {
    expect(check({ outputName })).toBe('invalid')
  }
})
it('starts empty, retains snapshots, hides paths again, resets review on edits, bounds the list and never auto-starts', async () => {
  const w = render()
  const selected = draft('first')
  await add(w, selected)
  selected.first.display_name = 'later'
  expect(w.text()).toContain('first.fq.gz')
  expect(w.html()).not.toContain('/private')
  await w.get('#batch-paths').trigger('click')
  expect(w.text()).toContain('/private/first.fq.gz')
  await w.get('#batch-paths').trigger('click')
  expect(w.html()).not.toContain('/private')
  await w.get('#batch-confirm').setValue(true)
  await add(w, pair)
  expect(w.vm.usedIds).toEqual(new Set(['first', 'a', 'b']))
  expect(w.get<HTMLButtonElement>('#batch-submit').element.disabled).toBe(true)
  expect(w.text()).toContain('40.0 MiB')
  expect(w.text()).toContain('Assembly 1')
  await w.setProps({ draft: pair })
  expect(w.vm.add()).toBe(false)
  expect(w.get('#batch-error').text()).toContain('only be used once')
  await w.findAll('[data-test=batch-remove]')[1].trigger('click')
  expect(w.vm.usedIds).toEqual(new Set(['first']))
  for (let i = 1; i < 12; i++) await add(w, draft('row' + i))
  expect(w.vm.canAdd).toBe(false)
  expect(w.get('#batch-error').text()).toContain('12')
  expect(w.emitted('added')).toHaveLength(13)
  expect(w.emitted('pending')).toEqual([[true]])
  await w.get('#batch-clear').trigger('click')
  expect(w.emitted('pending')).toEqual([[true], [false]])
  expect(w.find(row).exists()).toBe(false)
  expect(mocks.post).not.toHaveBeenCalled()
  expect(mocks.get).not.toHaveBeenCalled()
})
it('disambiguates repeated names without exposing folders and resets review while editing the next group', async () => {
  const w = render()
  await add(w, pair)
  await w.get('#batch-confirm').setValue(true)
  const more = draft('c', {
    first: { ...file('c'), path: '/hidden/a.fq.gz', display_name: pair.first.display_name },
  })
  await w.setProps({ editing: true, draft: more })
  expect(w.vm.canAdd).toBe(true)
  expect(w.get<HTMLInputElement>('#batch-confirm').element.disabled).toBe(true)
  expect(w.get<HTMLInputElement>('#batch-confirm').element.checked).toBe(false)
  expect(w.get<HTMLButtonElement>('#batch-submit').element.disabled).toBe(true)
  await add(w, more)
  await w.setProps({ editing: false })
  expect(w.text()).toContain('Folder #1')
  expect(w.text()).toContain('Folder #2')
  expect(w.html()).not.toMatch(/\/(hidden|private)/)
  expect(w.get<HTMLInputElement>('#batch-confirm').element.disabled).toBe(false)
})
it('distinguishes matching output names in separate folders without exposing paths', async () => {
  const w = render()
  await add(w, draft('a', { directory: '/private/one' }))
  await add(w, draft('b', { directory: '/private/two', outputName: 'A.zip' }))
  const markers = () => w.findAll('[data-test=batch-target]').map((n) => n.text())
  expect(markers()).toEqual(['Output folder #2', 'Output folder #3'])
  expect(w.html()).not.toContain('/private')
  await w.get('#batch-paths').trigger('click')
  expect(markers()).toEqual(['Output folder #2 · /private/one', 'Output folder #3 · /private/two'])
  expect(w.text()).toContain('/private/two')
  await w.findAll('[data-test=batch-remove]')[1].trigger('click')
  expect(markers()).toEqual(['Output folder #2'])
  expect(w.html()).not.toContain('/private')
})

it('keeps numbers for distinct outputs and disambiguates references with the same name', async () => {
  const w = render()
  await add(w, draft('a', { directory: 'D:\\One\\', reference: { ...refGenome, id: 'prefix-11111111' } }))
  await add(w, draft('b', { directory: 'D:/One', reference: { ...refGenome, id: 'prefix-22222222' } }))
  await add(w, draft('c', { directory: 'D:/Two' }))
  const targets = () => w.findAll('[data-test=batch-target]').map((n) => n.text())
  expect(targets()).toEqual(['Output folder #2', 'Output folder #2', 'Output folder #3'])
  expect(w.findAll(row)[0].text()).toContain('Assembly 1 · #11111111')
  expect(w.findAll(row)[1].text()).toContain('Assembly 1 · #22222222')
  expect(w.html()).not.toMatch(/prefix-|private|D:/)
  for (let i = 0; i < 2; i++) await w.get('[data-test=batch-remove]').trigger('click')
  expect(targets()).toEqual(['Output folder #3'])
  await add(w, draft('d', { directory: 'D:/One' }))
  expect(targets()).toEqual(['Output folder #3', 'Output folder #2'])
})

it('sends one immutable request at a time and distinguishes a submission from a completed job', async () => {
  const w = render()
  const second = draft('c', { directory: '/other' })
  const first = deferred<Job>()
  mocks.post.mockReturnValueOnce(first.promise).mockResolvedValueOnce(job(second))
  await add(w, pair)
  await add(w, second)
  await submit(w)
  expect(states(w)).toEqual(['sending', 'draft'])
  expect(mocks.post).toHaveBeenCalledExactlyOnceWith(
    '/api/v1/jobs',
    {
      kind: 'reads_zip',
      file_id: 'a',
      second_file_id: 'b',
      reference_id: 'ref1',
      output_dir: '/private',
      output_name: 'a.zip',
      threads: null,
      client_request_id: 'key-1',
    },
    expect.anything(),
  )
  expect(w.get<HTMLButtonElement>('#batch-clear').element.disabled).toBe(true)
  first.done(job(pair))
  await flushPromises()
  expect(mocks.post.mock.calls[1][1]).toEqual({
    kind: 'reads_zip',
    file_id: 'c',
    second_file_id: null,
    reference_id: null,
    output_name: 'c.zip',
    output_dir: '/other',
    threads: null,
    client_request_id: 'key-2',
  })
  expect(states(w)).toEqual(['submitted', 'submitted'])
  expect(w.vm.usedIds).toEqual(new Set(['a', 'b', 'c']))
  expect(w.get(linked).text()).toContain('Submitted')
  expect(w.get(linked).text()).not.toContain('Completed')
  expect(w.findComponent(RouterLinkStub).props('to')).toEqual({
    path: '/jobs',
    query: { group: 'archive', id: 'job-a' },
  })
  expect(w.emitted('pending')).toEqual([[true], [false]])
  expect(w.emitted('submitting')).toEqual([[true], [false]])
  useLive().updateJob(job(pair, { state: 'completed' }))
  await nextTick()
  expect(w.get(linked).text()).toContain(i18n.global.t('jobs.state.completed'))
  expect(w.html()).not.toContain('/private')
})
it.each(['input', 'reference', 'offline'])(
  'halts before POST when preflight fails (%s)',
  async (scenario) => {
    const w = render()
    await add(w, pair)
    await add(w, draft('c'))
    if (scenario === 'offline') mocks.get.mockRejectedValue(new Error('/private/failure'))
    else if (scenario === 'input')
      mocks.get.mockResolvedValueOnce({ file: { ...pair.first, mtime: 'changed' } })
    else
      mocks.get.mockImplementation(async (url: string) =>
        url.endsWith('/references') ? [] : { file: file(url.split('/').pop()!) },
      )
    await submit(w)
    expect(states(w)).toEqual(['failed', 'draft'])
    expect(w.html()).not.toContain('/private')
    expect(mocks.post).not.toHaveBeenCalled()
    await w.get('[data-test=batch-remove]').trigger('click')
    expect(w.get<HTMLButtonElement>('#batch-submit').element.disabled).toBe(true)
  },
)
it.each(['SAME_FILE', 'REFERENCE_MISMATCH'])('recognizes a definitive 422 refusal (%s)', async (code) => {
  const w = render()
  await add(w, pair)
  mocks.post.mockRejectedValueOnce({ status: 422, body: { code } })
  await submit(w)
  expect(states(w)).toEqual(['failed'])
})
it('continues tracking cancellation until the task reaches a terminal state', async () => {
  const w = render()
  await add(w, pair)
  mocks.post.mockResolvedValueOnce(job(pair, { state: 'cancel_requested' }))
  await submit(w)
  for (const state of ['cancelling', 'cancelled'] as const) {
    useLive().updateJob(job(pair, { state }))
    await nextTick()
    expect(w.get(linked).text()).toContain(i18n.global.t('jobs.state.' + state))
  }
})
it('treats a long path rejection as a known error and stops before the next group', async () => {
  const w = render()
  await add(w, pair)
  await add(w, draft('c'))
  mocks.post.mockRejectedValueOnce({ status: 422, body: { code: 'PATH_TOO_LONG', detail: '/private/file' } })
  await submit(w)
  expect(states(w)).toEqual(['failed', 'draft'])
  expect(w.get('[role=alert]').text()).toContain('shorter path')
  expect(w.html()).not.toContain('/private')
  expect(w.find(recheck).exists()).toBe(false)
  expect(mocks.post).toHaveBeenCalledTimes(1)
})

it('stops on explicit refusal, does not leak the backend message and requires manual correction', async () => {
  const w = render()
  await add(w, pair)
  await add(w, draft('c'))
  mocks.post.mockRejectedValueOnce({ status: 409, body: { code: 'OUTPUT_EXISTS', detail: '/private/file' } })
  await submit(w)
  expect(states(w)).toEqual(['failed', 'draft'])
  expect(w.get('[role=alert]').text()).toContain('exists')
  expect(w.html()).not.toContain('/private')
  expect(w.find('#batch-submit').exists()).toBe(false)
})
it.each([
  { id: 'unsafe/path' },
  { kind: 'reads_cram' },
  { input_file_id: 'b' },
  { params: null },
  { params: { file_id: 'a', second_file_id: null, reference_id: 'ref1' } },
  { params: { file_id: 'a', second_file_id: 'b', reference_id: 'other' } },
  { state: 'unexpected' },
])('treats a mismatched response as uncertain, only allowing lookup %#', async (bad) => {
  const w = render()
  await add(w, pair)
  await add(w, draft('c'))
  mocks.post
    .mockResolvedValueOnce({ ...job(pair), ...bad })
    .mockRejectedValueOnce({ status: 404 })
    .mockResolvedValueOnce(job(pair))
  await submit(w)
  expect(states(w)).toEqual(['unknown', 'draft'])
  expect(w.find(linked).exists()).toBe(false)
  expect(w.find('#batch-submit').exists()).toBe(false)
  await w.get(recheck).trigger('click')
  await flushPromises()
  expect(w.get('[role=alert]').text()).toContain('No task found yet')
  await w.get(recheck).trigger('click')
  await flushPromises()
  for (const args of mocks.post.mock.calls.slice(1))
    expect(args.slice(0, 2)).toEqual(['/api/v1/jobs/lookup', { client_request_id: 'key-1' }])
  expect(states(w)).toEqual(['submitted', 'draft'])
  expect(w.get<HTMLButtonElement>('#batch-submit').element.disabled).toBe(true)
  expect(mocks.post).toHaveBeenCalledTimes(3)
})
it('requires explicit manual review before discarding an uncertain request', async () => {
  i18n.global.locale.value = 'zh-CN'
  const w = render()
  await add(w, pair)
  mocks.post.mockRejectedValueOnce(new Error('secret'))
  await submit(w)
  expect(w.text()).toContain('提交结果不明')
  expect(w.html()).not.toContain('secret')
  expect(w.get<HTMLButtonElement>('#batch-discard').element.disabled).toBe(true)
  await w.get('#batch-reviewed').setValue(true)
  await w.get('#batch-discard').trigger('click')
  expect(w.emitted('pending')).toEqual([[true], [false]])
})
it.each(['preflight', 'dispatch', 'unmount', 'failure'])('stops the next request on %s', async (scenario) => {
  const w = render()
  await add(w, pair)
  await add(w, draft('c'))
  const check = deferred<unknown>()
  const first = deferred<Job>()
  if (scenario === 'preflight') mocks.get.mockReturnValueOnce(check.promise)
  mocks.post.mockReturnValueOnce(first.promise)
  await submit(w)
  if (scenario === 'unmount') w.unmount()
  else if (scenario !== 'failure') await w.get('#batch-stop').trigger('click')
  check.done({ file: pair.first })
  first.done(job(pair, { state: scenario === 'failure' ? 'failed' : 'queued' }))
  await flushPromises()
  expect(mocks.post).toHaveBeenCalledTimes(scenario === 'preflight' ? 0 : 1)
  if (scenario !== 'unmount')
    expect(states(w)).toEqual([
      scenario === 'preflight' ? 'draft' : scenario === 'dispatch' ? 'unknown' : 'submitted',
      'draft',
    ])
})
it.each(['preflight', 'post', 'lookup'])(
  'times out stalled %s even when the transport never settles',
  async (scenario) => {
    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] })
    const w = render()
    await add(w, pair)
    await add(w, draft('c'))
    const late = deferred<Job>()
    if (scenario === 'preflight') mocks.get.mockReturnValueOnce(late.promise)
    else {
      if (scenario === 'lookup') mocks.post.mockRejectedValueOnce(new Error())
      mocks.post.mockReturnValueOnce(late.promise)
    }
    await submit(w)
    if (scenario === 'lookup') await w.get(recheck).trigger('click')
    const signal = (
      scenario === 'preflight'
        ? mocks.get.mock.calls[0][1]
        : mocks.post.mock.calls[scenario === 'lookup' ? 1 : 0][2]
    ) as AbortSignal
    expect(signal.aborted).toBe(false)
    await vi.advanceTimersByTimeAsync(30001)
    expect(signal.aborted).toBe(true)
    expect(w.emitted('submitting')?.slice(-1)).toEqual([[false]])
    expect(states(w)).toEqual([scenario === 'preflight' ? 'failed' : 'unknown', 'draft'])
    if (scenario !== 'preflight') expect(w.get<HTMLButtonElement>(recheck).element.disabled).toBe(false)
    late.done(job(pair))
    await flushPromises()
    expect(states(w)).toEqual([scenario === 'preflight' ? 'failed' : 'unknown', 'draft'])
    expect(mocks.post).toHaveBeenCalledTimes(scenario === 'preflight' ? 0 : scenario === 'lookup' ? 2 : 1)
  },
)
it.each(['fetch', 'mismatch', 'failure', 'timeout', 'cleared', 'newer'])(
  'recovers only pending submissions after reconnect (%s)',
  async (scenario) => {
    const w = render()
    await add(w, pair)
    const single = draft('c')
    await add(w, single)
    mocks.post.mockResolvedValueOnce(job(pair)).mockResolvedValueOnce(job(single, { state: 'completed' }))
    await submit(w)
    const live = useLive()
    live.connected = false
    await nextTick()
    expect(w.get(linked).text()).toContain('Check Jobs')
    const snapshot = deferred<Job>()
    mocks.get.mockReset()
    if (scenario === 'failure') mocks.get.mockRejectedValueOnce(new Error('/private/secret'))
    else mocks.get.mockReturnValueOnce(snapshot.promise)
    if (scenario === 'timeout') vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] })
    live.connected = true
    live.reconnectTick++
    await flushPromises()
    expect(mocks.get).toHaveBeenCalledExactlyOnceWith('/api/v1/jobs/job-a', expect.anything())
    if (scenario === 'timeout') await vi.advanceTimersByTimeAsync(15001)
    if (scenario === 'cleared') await w.get('#batch-clear').trigger('click')
    if (scenario === 'newer') live.updateJob(job(pair, { state: 'failed' }))
    snapshot.done(job(pair, { id: scenario === 'mismatch' ? 'wrong' : 'job-a', state: 'completed' }))
    await flushPromises()
    if (scenario === 'cleared') expect(w.find(row).exists()).toBe(false)
    else if (scenario === 'fetch' || scenario === 'newer')
      expect(w.get(linked).text()).toContain(
        i18n.global.t('jobs.state.' + (scenario === 'newer' ? 'failed' : 'completed')),
      )
    else expect(w.get(linked).text()).toContain('Check Jobs')
    expect(w.html()).not.toContain('/private')
    expect(mocks.post).toHaveBeenCalledTimes(2)
  },
)
it('recovers a submitted job on activation without resending it', async () => {
  const w = mount(
    defineComponent({
      components: { ReadBatch },
      data: () => ({ on: true, pair }),
      template: '<KeepAlive><ReadBatch v-if="on" :draft="pair" :disabled="false" /></KeepAlive>',
    }),
    { global: { plugins: [createPinia(), i18n], stubs: { RouterLink: RouterLinkStub } } },
  )
  mocks.post.mockResolvedValueOnce(job(pair))
  const child = w.findComponent(ReadBatch)
  ;(child.vm as unknown as { add: () => boolean }).add()
  await nextTick()
  await w.get('#batch-confirm').setValue(true)
  await w.get('#batch-submit').trigger('click')
  await flushPromises()
  await w.setData({ on: false })
  mocks.get.mockResolvedValueOnce(job(pair, { state: 'completed' }))
  await w.setData({ on: true })
  await flushPromises()
  expect(w.get(linked).text()).toContain(i18n.global.t('jobs.state.completed'))
  expect(mocks.post).toHaveBeenCalledTimes(1)
})
it('deactivation blocks late updates, keeps a dispatched row uncertain and hides private paths', async () => {
  const w = mount(
    defineComponent({
      components: { ReadBatch },
      data: () => ({ on: true, pair }),
      template: '<KeepAlive><ReadBatch v-if="on" :draft="pair" :disabled="false" /></KeepAlive>',
    }),
    { global: { plugins: [createPinia(), i18n], stubs: { RouterLink: RouterLinkStub } } },
  )
  const result = deferred<Job>()
  mocks.post.mockReturnValueOnce(result.promise)
  const child = w.findComponent(ReadBatch)
  ;(child.vm as unknown as { add: () => boolean }).add()
  await nextTick()
  await w.get('#batch-confirm').setValue(true)
  await w.get('#batch-submit').trigger('click')
  await flushPromises()
  await w.get('#batch-paths').trigger('click')
  await w.setData({ on: false })
  result.done(job(pair))
  await flushPromises()
  await w.setData({ on: true })
  expect(w.get(row).attributes('data-state')).toBe('unknown')
  expect(w.html()).not.toContain('/private')
})
