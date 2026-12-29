// SPDX-License-Identifier: AGPL-3.0-only
import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { defineComponent, h, KeepAlive, nextTick, ref } from 'vue'
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { api, request, requestId } from '../../api/client'
import { DELIVERY_QUEUE_LIMIT, useDeliveryQueue } from './deliveryQueue'

vi.mock('../../api/client', () => ({
  api: { post: vi.fn() },
  request: vi.fn(),
  requestId: vi.fn(),
}))

const post = vi.mocked(api.post)
const get = vi.mocked(request)
const hash = 'ab'.repeat(32)
const items = [
  { id: 'read1', expected: hash },
  { id: 'read2', expected: hash },
]
const secret = '/synthetic/private.fq'
const job = (n: number, state = 'completed') => ({
  id: 'job-' + n,
  input_file_id: 'read' + n,
  kind: 'sha256',
  state,
  progress_value: 0.25,
  result: state === 'completed' ? { sha256: hash.toUpperCase() } : null,
  title: secret,
  input_redacted: secret,
  command_summary: secret,
  params: { note: secret },
})
function deferred<T>() {
  let resolve!: (v: T) => void
  const promise = new Promise<T>((done) => {
    resolve = done
  })
  return { promise, resolve }
}
function render(withSingle = false) {
  const valid = vi.fn<(id: string, signal: AbortSignal) => boolean | Promise<boolean>>(() => true)
  const result = vi.fn()
  const singleResult = vi.fn()
  const visible = ref(true)
  let queue!: ReturnType<typeof useDeliveryQueue>
  const panel = defineComponent({
    setup() {
      queue = useDeliveryQueue({ valid, result, singleResult: withSingle ? singleResult : undefined })
      return () => h('div')
    },
  })
  const wrapper = mount({ render: () => h(KeepAlive, () => (visible.value ? h(panel) : null)) })
  return { ...queue, valid, result, singleResult, visible, wrapper }
}
enableAutoUnmount(afterEach)
beforeEach(() => {
  vi.resetAllMocks()
  let count = 0
  vi.mocked(requestId).mockImplementation(() => 'req-' + ++count)
  vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] })
})
afterEach(() => vi.useRealTimers())

const quick = (state = 'completed', passed = false) => ({
  ...job(1, state),
  kind: 'quickcheck',
  result: state === 'completed' ? { passed } : null,
  params: { request: { file_id: 'read1', kind: 'quickcheck', client_request_id: 'req-1' } },
})

it('single checks require a consumer, a safe file ID and an allowed action', async () => {
  const batch = render()
  await batch.runSingle('read1', 'sha256')
  expect(batch.state.value).toBe('invalid')
  const q = render(true)
  await q.runSingle('../other', 'sha256')
  await q.runSingle('constructor', 'quickcheck')
  await q.runSingle('read1', 'index' as 'quickcheck')
  expect(q.state.value).toBe('invalid')
  expect(q.valid).not.toHaveBeenCalled()
  expect(post).not.toHaveBeenCalled()
})

it('computes a single digest without an expected value or a presumed match', async () => {
  const q = render(true)
  post.mockResolvedValueOnce(job(1))
  await q.runSingle('read1', 'sha256')
  expect(post).toHaveBeenCalledExactlyOnceWith(
    '/api/v1/jobs',
    { kind: 'sha256', file_id: 'read1', client_request_id: 'req-1' },
    expect.any(AbortSignal),
  )
  expect(q.valid).toHaveBeenCalledTimes(2)
  expect(q.singleResult).toHaveBeenCalledExactlyOnceWith('read1', 'sha256', hash)
  expect(q.result).not.toHaveBeenCalled()
  expect(q.state.value).toBe('completed')
  expect(q.matched.value).toBe(0)
  expect(q.job.value).toMatchObject({ kind: 'sha256', progress_kind: 'exact', result: null })
  expect(JSON.stringify(q.job.value)).not.toContain(secret)
})

it.each([true, false])('returns quickcheck passed=%s only after a second validation', async (passed) => {
  const q = render(true)
  const after = deferred<boolean>()
  q.valid.mockReturnValueOnce(true).mockReturnValueOnce(after.promise)
  post.mockResolvedValueOnce(quick('running'))
  get.mockResolvedValueOnce(quick('completed', passed))
  const done = q.runSingle('read1', 'quickcheck')
  await q.runSingle('read1', 'sha256')
  await q.run(items, true)
  await flushPromises()
  expect(post).toHaveBeenCalledExactlyOnceWith(
    '/api/v1/jobs',
    { kind: 'quickcheck', file_id: 'read1', client_request_id: 'req-1' },
    expect.any(AbortSignal),
  )
  expect(q.job.value).toMatchObject({
    kind: 'quickcheck',
    progress_kind: 'unsupported',
    progress_value: null,
  })
  await vi.advanceTimersByTimeAsync(1800)
  expect(q.valid).toHaveBeenCalledTimes(2)
  expect(q.singleResult).not.toHaveBeenCalled()
  expect(q.job.value?.state).not.toBe('completed')
  after.resolve(true)
  await done
  expect(q.singleResult).toHaveBeenCalledExactlyOnceWith('read1', 'quickcheck', passed)
  expect(q.result).not.toHaveBeenCalled()
  expect(q.state.value).toBe('completed')
  expect(q.matched.value).toBe(0)
})

it.each(
  [
    { ...quick(), id: undefined },
    { ...quick(), id: 'job-2' },
    job(1),
    { ...quick(), input_file_id: 'read2' },
    { ...quick(), error_code: 'CONFLICT' },
    { ...quick(), result: { passed: 'false' } },
    { ...quick(), result: { passed: 1 } },
    { ...quick(), params: { request: null } },
    ...[{ kind: 'sha256' }, { file_id: 'read2' }, { client_request_id: 'other' }].map((fields) => ({
      ...quick(),
      params: { request: { ...quick().params.request, ...fields } },
    })),
  ].map((reply, i) => ({ reply, i })),
)('rejects unrelated or malformed single result #$i', async ({ reply }) => {
  const q = render(true)
  post.mockResolvedValueOnce(quick('queued'))
  get.mockResolvedValueOnce(reply)
  const done = q.runSingle('read1', 'quickcheck')
  await vi.advanceTimersByTimeAsync(1800)
  await done
  expect(q.state.value).toBe('uncertain')
  expect(q.singleResult).not.toHaveBeenCalled()
})

it.each(['cancel_requested', 'cancelling'])('rejects single completion after %s', async (state) => {
  const q = render(true)
  post.mockResolvedValueOnce(quick(state))
  get.mockResolvedValueOnce(quick())
  const done = q.runSingle('read1', 'quickcheck')
  await vi.advanceTimersByTimeAsync(1800)
  await done
  expect(q.state.value).toBe('uncertain')
  expect(q.singleResult).not.toHaveBeenCalled()
})

it('stops a single check before submission and rejects changes during hashing', async () => {
  const q = render(true)
  const first = q.runSingle('read1', 'sha256')
  q.stop()
  await first
  expect(post).not.toHaveBeenCalled()
  expect(q.state.value).toBe('stopped')
  post.mockResolvedValueOnce(job(1))
  q.valid.mockReturnValueOnce(true).mockReturnValueOnce(false)
  await q.runSingle('read1', 'sha256')
  expect(q.state.value).toBe('changed')
  expect(q.singleResult).not.toHaveBeenCalled()
})

it('holds both entry points after a lost single response until an explicit reset', async () => {
  const q = render(true)
  const response = deferred<unknown>()
  post.mockReturnValueOnce(response.promise)
  const done = q.runSingle('read1', 'quickcheck')
  await vi.advanceTimersByTimeAsync(30000)
  await done
  response.resolve(quick())
  await q.runSingle('read1', 'quickcheck')
  await q.run(items, true)
  expect(q.state.value).toBe('uncertain')
  expect(post).toHaveBeenCalledTimes(1)
  expect(q.singleResult).not.toHaveBeenCalled()
  q.reset()
  post.mockResolvedValueOnce(job(1))
  await q.runSingle('read1', 'sha256')
  expect(q.singleResult).toHaveBeenCalledExactlyOnceWith('read1', 'sha256', hash)
})

it('requires explicit confirmation and rejects the entire invalid selection without sending any request', async () => {
  const q = render()
  await q.run(items, false)
  expect(q.state.value).toBe('idle')
  for (const selection of [
    [],
    [items[0], items[0]],
    [items[0], { id: '../file', expected: hash }],
    [items[0], { id: 'constructor', expected: hash }],
    [items[0], { id: 'read2', expected: '' }],
    [items[0], { id: 'read2', expected: hash + '  reads' }],
    Array.from({ length: 25 }, (_, i) => ({ id: 'id-' + i, expected: hash })),
  ]) {
    await q.run(selection, true)
    expect(q.state.value).toBe('invalid')
  }
  expect(q.valid).not.toHaveBeenCalled()
  expect(post).not.toHaveBeenCalled()
  expect(get).not.toHaveBeenCalled()
})

it('accepts exactly 24 entries and checks each snapshot before and after the job', async () => {
  const q = render()
  expect(DELIVERY_QUEUE_LIMIT).toBe(24)
  const selection = Array.from({ length: 24 }, (_, i) => ({ id: 'read' + i, expected: hash }))
  selection.forEach((_, i) => post.mockResolvedValueOnce(job(i)))
  await q.run(selection, true)
  expect(q.state.value).toBe('completed')
  expect(q.matched.value).toBe(24)
  expect(q.valid).toHaveBeenCalledTimes(48)
  expect(q.result).toHaveBeenCalledTimes(24)
  expect(get).not.toHaveBeenCalled()
})

it('freezes the order and digests, polls one job at a time and never sends a digest or path', async () => {
  const q = render()
  const plan = items.map((item) => ({ ...item, expected: ' ' + item.expected.toUpperCase() + ' ' }))
  const polling = deferred<unknown>()
  post
    .mockResolvedValueOnce({
      ...job(1, 'queued'),
      params: {
        request: { kind: 'sha256', file_id: 'read1', client_request_id: 'req-1' },
      },
    })
    .mockResolvedValueOnce(job(2))
  get.mockResolvedValueOnce(job(1, 'running')).mockReturnValueOnce(polling.promise)
  const done = q.run(plan, true)
  plan.reverse()
  plan[0].expected = 'f'.repeat(64)
  await q.run(items, true)
  await flushPromises()
  expect(q.busy.value).toBe(true)
  expect(q.total.value).toBe(2)
  expect(q.currentId.value).toBe('read1')
  await vi.advanceTimersByTimeAsync(1800)
  expect(q.job.value?.progress_value).toBe(0.25)
  expect(q.job.value?.state).toBe('running')
  expect(JSON.stringify(q.job.value)).not.toContain(secret)
  await vi.advanceTimersByTimeAsync(10000)
  expect(post).toHaveBeenCalledTimes(1)
  expect(get.mock.calls).toEqual(
    Array(2).fill(['GET', '/api/v1/jobs/job-1', undefined, expect.any(AbortSignal)]),
  )
  expect(q.result).not.toHaveBeenCalled()
  polling.resolve(job(1))
  await done
  expect(post.mock.calls).toEqual(
    items.map(({ id }, i) => [
      '/api/v1/jobs',
      { kind: 'sha256', file_id: id, client_request_id: 'req-' + (i + 1) },
      expect.any(AbortSignal),
    ]),
  )
  expect(q.result.mock.calls).toEqual(items.map(({ id }) => [id, hash]))
  expect(q.state.value).toBe('completed')
  expect(q.busy.value).toBe(false)
  expect(q.matched.value).toBe(2)
  expect(JSON.stringify(q.job.value)).not.toContain(hash.toUpperCase())
})

it.each(['failed', 'cancelled', 'interrupted'] as const)(
  'stops on %s and retries only on a fresh confirmation',
  async (status) => {
    const q = render()
    post.mockResolvedValueOnce(job(1)).mockResolvedValueOnce(job(2, status))
    await q.run(items, true)
    expect(q.state.value).toBe(status)
    expect(q.currentId.value).toBe('read2')
    expect(q.matched.value).toBe(1)
    expect(q.result).toHaveBeenCalledTimes(1)
    await q.run(items.slice(1), false)
    expect(post).toHaveBeenCalledTimes(2)
    post.mockResolvedValueOnce({ ...job(2), id: 'retry' })
    await q.run(items.slice(1), true)
    expect(q.state.value).toBe('completed')
    expect(post).toHaveBeenCalledTimes(3)
    expect(q.result).toHaveBeenLastCalledWith('read2', hash)
  },
)

it('shows the actual digest and stops before the next file on mismatch', async () => {
  const q = render()
  const actual = '0'.repeat(64)
  post.mockResolvedValueOnce({ ...job(1), result: { sha256: actual } })
  await q.run(items, true)
  expect(q.state.value).toBe('mismatch')
  expect(q.matched.value).toBe(0)
  expect(q.result).toHaveBeenCalledExactlyOnceWith('read1', actual)
  expect(post).toHaveBeenCalledTimes(1)
})

it.each(
  [
    null,
    {},
    { ...job(1), id: '' },
    { ...job(1), id: '../other' },
    { ...job(1), input_file_id: 'other' },
    { ...job(1), kind: 'quickcheck' },
    { ...job(1), state: 'success' },
    { ...job(1), error_code: 'CONFLICT' },
    { ...job(1), params: { request: { kind: 'sha256', file_id: 'read1', client_request_id: 'wrong' } } },
    { ...job(1), result: null },
    { ...job(1), result: { sha256: hash.slice(1) } },
    { ...job(1), result: { sha256: 0 } },
    { ...job(1), result: { sha256: 'g'.repeat(64) } },
  ].map((reply, i) => ({ reply, i })),
)('fails closed on malformed job response #$i', async ({ reply }) => {
  const q = render()
  post.mockResolvedValueOnce(reply)
  await q.run(items, true)
  expect(q.state.value).toBe('uncertain')
  expect(post).toHaveBeenCalledTimes(1)
  expect(get).not.toHaveBeenCalled()
  expect(q.result).not.toHaveBeenCalled()
})

it('rejects a duplicate job id across two different inputs', async () => {
  const q = render()
  post.mockResolvedValueOnce(job(1)).mockResolvedValueOnce({ ...job(2), id: job(1).id })
  await q.run(items, true)
  expect(q.state.value).toBe('uncertain')
  expect(q.result).toHaveBeenCalledExactlyOnceWith('read1', hash)
})

it.each(['post', 'get', 'job', 'file', 'regression'] as const)(
  'requires an explicit reset after uncertain %s',
  async (problem) => {
    const q = render()
    if (problem === 'post') post.mockRejectedValueOnce(Error(secret))
    else {
      post.mockResolvedValueOnce(job(1, 'running'))
      if (problem === 'get') get.mockRejectedValueOnce(Error(secret))
      if (problem === 'job') get.mockResolvedValueOnce({ ...job(1), id: job(2).id })
      if (problem === 'file') get.mockResolvedValueOnce({ ...job(1), input_file_id: 'read2' })
      if (problem === 'regression') get.mockResolvedValueOnce(job(1, 'queued'))
    }
    const done = q.run(items, true)
    await vi.advanceTimersByTimeAsync(10000)
    await done
    expect(q.state.value).toBe('uncertain')
    expect(q.result).not.toHaveBeenCalled()
    await q.run(items, true)
    expect(post).toHaveBeenCalledTimes(1)
    q.reset()
    post.mockResolvedValueOnce(job(1))
    await q.run(items.slice(0, 1), true)
    expect(q.state.value).toBe('completed')
  },
)

it.each(['before', 'after'] as const)('stops on a changed snapshot %s the hash', async (at) => {
  const q = render()
  if (at === 'after') q.valid.mockResolvedValueOnce(true)
  q.valid.mockResolvedValueOnce(false)
  post.mockResolvedValueOnce(job(1))
  await q.run(items, true)
  expect(q.state.value).toBe('changed')
  expect(q.result).not.toHaveBeenCalled()
  expect(post).toHaveBeenCalledTimes(at === 'after' ? 1 : 0)
})

it.each(['before', 'after'] as const)('honours stop during the %s snapshot check', async (at) => {
  const q = render()
  const check = deferred<boolean>()
  if (at === 'after') q.valid.mockResolvedValueOnce(true)
  q.valid.mockReturnValueOnce(check.promise)
  post.mockResolvedValueOnce(job(1))
  const done = q.run(items, true)
  await flushPromises()
  q.stop()
  expect(q.state.value).toBe('stopping')
  check.resolve(true)
  await done
  expect(q.state.value).toBe('stopped')
  expect(post).toHaveBeenCalledTimes(at === 'after' ? 1 : 0)
  expect(q.result).toHaveBeenCalledTimes(at === 'after' ? 1 : 0)
})

it('finishes tracking the accepted job after stop without cancelling or submitting the next one', async () => {
  const q = render()
  post.mockResolvedValueOnce(job(1, 'queued'))
  get.mockResolvedValueOnce(job(1))
  const done = q.run(items, true)
  await flushPromises()
  q.stop()
  await vi.advanceTimersByTimeAsync(1900)
  await done
  expect(q.state.value).toBe('stopped')
  expect(q.matched.value).toBe(1)
  expect(post).toHaveBeenCalledTimes(1)
})

it.each(['before', 'after', 'post', 'get'] as const)(
  'times out a stalled %s without replay or further work',
  async (at) => {
    const q = render()
    const check = deferred<boolean>()
    const response = deferred<unknown>()
    if (at === 'after') q.valid.mockResolvedValueOnce(true)
    if (at === 'before' || at === 'after') q.valid.mockReturnValueOnce(check.promise)
    if (at === 'post') post.mockReturnValueOnce(response.promise)
    if (at === 'after') post.mockResolvedValueOnce(job(1))
    if (at === 'get') {
      post.mockResolvedValueOnce(job(1, 'running'))
      get.mockReturnValueOnce(response.promise)
    }
    const done = q.run(items, true)
    await vi.advanceTimersByTimeAsync(at === 'get' ? 31799 : 29999)
    expect(q.busy.value).toBe(true)
    const signal = q.valid.mock.calls[0][1]
    expect(signal.aborted).toBe(false)
    await vi.advanceTimersByTimeAsync(1)
    await done
    expect(signal.aborted).toBe(true)
    expect(q.state.value).toBe('uncertain')
    expect(q.busy.value).toBe(false)
    expect(vi.getTimerCount()).toBe(0)
    check.resolve(true)
    response.resolve(job(1))
    await q.run(items, true)
    await vi.advanceTimersByTimeAsync(60000)
    expect(post).toHaveBeenCalledTimes(at === 'before' ? 0 : 1)
    expect(get).toHaveBeenCalledTimes(at === 'get' ? 1 : 0)
    expect(q.result).not.toHaveBeenCalled()
    expect(q.state.value).toBe('uncertain')
  },
)

it('keeps tracking long hashes as long as individual polls complete', async () => {
  const q = render()
  post.mockResolvedValueOnce(job(1, 'queued'))
  for (let i = 0; i < 20; i++) get.mockResolvedValueOnce(job(1, 'running'))
  get.mockResolvedValueOnce(job(1))
  const done = q.run(items.slice(0, 1), true)
  await vi.advanceTimersByTimeAsync(40000)
  await done
  expect(q.state.value).toBe('completed')
  expect(q.matched.value).toBe(1)
  expect(post).toHaveBeenCalledTimes(1)
  expect(get).toHaveBeenCalledTimes(21)
  expect(vi.getTimerCount()).toBe(0)
})

it.each(['before', 'after', 'post', 'delay', 'get'] as const)(
  'discards a late %s after resetting and starting again',
  async (at) => {
    const q = render()
    const check = deferred<boolean>()
    const response = deferred<unknown>()
    if (at === 'after') q.valid.mockResolvedValueOnce(true)
    if (at === 'before' || at === 'after') q.valid.mockReturnValueOnce(check.promise)
    if (at === 'post') post.mockReturnValueOnce(response.promise)
    if (at === 'after') post.mockResolvedValueOnce(job(1))
    if (at === 'delay' || at === 'get') post.mockResolvedValueOnce(job(1, 'running'))
    if (at === 'get') get.mockReturnValueOnce(response.promise)
    const old = q.run(items, true)
    await vi.advanceTimersByTimeAsync(at === 'get' ? 1900 : 10)
    q.reset()
    expect(q.state.value).toBe('idle')
    expect(q.job.value).toBeNull()
    expect(q.currentId.value).toBeNull()
    expect(vi.getTimerCount()).toBe(0)
    post.mockResolvedValueOnce(job(2))
    await q.run(items.slice(1), true)
    check.resolve(true)
    response.resolve(job(1))
    await old
    expect(q.state.value).toBe('completed')
    expect(q.currentId.value).toBe('read2')
    expect(q.result).toHaveBeenCalledExactlyOnceWith('read2', hash)
    expect(post).toHaveBeenCalledTimes(at === 'before' ? 1 : 2)
    expect(get).toHaveBeenCalledTimes(at === 'get' ? 1 : 0)
  },
)

it.each(['deactivate', 'unmount'])(
  'aborts pending requests and ignores late replies on %s',
  async (action) => {
    const q = render()
    const response = deferred<unknown>()
    post.mockReturnValueOnce(response.promise)
    const done = q.run(items, true)
    await flushPromises()
    if (action === 'deactivate') q.visible.value = false
    else q.wrapper.unmount()
    await nextTick()
    expect(post.mock.calls[0][2]?.aborted).toBe(true)
    response.resolve(job(1))
    await done
    await q.run(items, true)
    expect(q.state.value).toBe('idle')
    expect(q.result).not.toHaveBeenCalled()
    expect(post).toHaveBeenCalledTimes(1)
  },
)
