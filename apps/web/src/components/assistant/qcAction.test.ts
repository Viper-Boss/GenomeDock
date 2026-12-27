// SPDX-License-Identifier: AGPL-3.0-only
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { createPinia } from 'pinia'
import { i18n } from '../../i18n'
import { useApp } from '../../stores/app'
import { useLive } from '../../stores/live'
import QcAction from './QcAction.vue'

const api = vi.hoisted(() => ({ get: vi.fn(), post: vi.fn(), preview: vi.fn(), submit: vi.fn() }))
vi.mock('../../api/client', () => ({ api }))
const wf = '/api/v1/workflows'
const pick = '[data-test=assistant-qc-file]'
const ref = '[data-test=assistant-qc-reference]'
const confirm = '[data-test=assistant-qc-confirm]'
const start = '[data-test=assistant-qc-start]'
const note = '[data-test=assistant-qc-error]'
const paths = '[data-test=assistant-qc-paths]'
const initial = { fileIds: ['a'], referenceId: 'r1' }
const file = (id: string, format: string) => ({
  id,
  format,
  display_name: 'Demo.' + format,
  path: '/private/' + id,
  exists: true,
  byte_size: 1500,
  mtime: 'first',
  sort_order: 'coordinate',
  reference_id: null,
})
const files = [
  file('a', 'bam'),
  file('b', 'cram'),
  file('c', 'bam'),
  file('x', 'vcf'),
  { ...file('d', 'bam'), exists: false },
  { ...file('e', 'bam'), sort_order: 'queryname' },
]
const references = ['r1', 'r2', 'r3'].map((id) => ({
  id,
  name: 'Demo FASTA',
  validation_status: id === 'r3' ? 'pending' : 'verified',
  fasta_path: '/private/' + id,
  seq_count: 1,
  total_length: 100,
  total_bytes: 124,
}))
const steps = ['quickcheck', 'index', 'flagstat', 'stats', 'coverage']
const plan = {
  reference_id: 'r1',
  input_bytes: 1500,
  bytes: 200,
  checkpoint_bytes: 0,
  available: 1000,
  steps,
}
const receipt = {
  id: 'new',
  template_id: 'genome_qc',
  input_file_id: 'a',
  state: 'pending',
  steps: steps.map((tool_id, step_index) => ({
    workflow_id: 'new',
    step_index,
    tool_id,
    state: 'pending',
    params: step_index < 2 ? {} : { reference_id: 'r1' },
  })),
}
function deferred<T>() {
  let resolve!: (result: T) => void
  const promise = new Promise<T>((accept) => {
    resolve = accept
  })
  return { promise, resolve }
}
function render(props: { fileIds?: string[]; referenceId?: string; active?: boolean } = {}) {
  const pinia = createPinia()
  useApp(pinia).auth = { mode: 'server', authenticated: true, setup_required: false }
  const wrapper = mount(QcAction, {
    props: { active: true, ...props },
    global: { plugins: [pinia, i18n] },
  })
  return { wrapper, live: useLive(pinia), app: useApp(pinia) }
}
const original = i18n.global.locale.value
enableAutoUnmount(afterEach)
beforeEach(() => {
  vi.resetAllMocks()
  i18n.global.locale.value = 'en'
  api.get.mockImplementation(async (url: string) => {
    if (url === '/api/v1/references') return references
    if (url === wf) return []
    if (url.startsWith('/api/v1/files/')) return { file: files.find((f) => url.endsWith('/' + f.id)) }
    throw Error()
  })
  api.post.mockImplementation(async (url: string, body: { format: string }, signal: AbortSignal) => {
    if (url === '/api/v1/files/search') {
      const items = files.filter((f) => f.format === body.format)
      return { items, total: items.length }
    }
    if (url === wf + '/genome/preview') return api.preview(body, signal)
    if (url === wf) return api.submit(body, signal)
    throw Error()
  })
  api.preview.mockImplementation(async (body) => ({ ...plan, reference_id: body.reference_id }))
  api.submit.mockResolvedValue(receipt)
})
afterEach(() => {
  i18n.global.locale.value = original
})

it('requires a specific source, matching reference and a separate confirmation before starting once', async () => {
  const { wrapper: w } = render()
  await flushPromises()
  expect(w.get(pick).text()).not.toMatch(/Demo.vcf|#d/)
  expect(w.get(ref).text()).not.toContain('#r3')
  expect(w.get(ref).attributes('disabled')).toBeDefined()
  expect(api.preview).not.toHaveBeenCalled()
  await w.get(pick).setValue('a')
  await w.get(ref).setValue('r1')
  await flushPromises()
  expect(w.text()).toContain('M5 match')
  expect(w.text()).toContain('200 B')
  expect(w.html()).not.toContain('/private/')
  await w.get(paths).trigger('click')
  expect(w.text()).toContain('/private/a')
  expect(w.text()).toContain('/private/r1')
  expect(w.emitted('context')?.slice(-1)[0]).toEqual([['a'], 'r1'])
  expect(w.get(start).attributes('disabled')).toBeDefined()
  expect(api.submit).not.toHaveBeenCalled()
  await w.get(confirm).setValue(true)
  await Promise.all([w.get(start).trigger('click'), w.get(start).trigger('click')])
  await flushPromises()
  const body = {
    template_id: 'genome_qc',
    file_id: 'a',
    reference_id: 'r1',
    target_reference_id: null,
    confirm_realign: false,
    resumable: false,
  }
  expect(api.preview).toHaveBeenCalledTimes(2)
  expect(api.preview.mock.calls[1][0]).toEqual(body)
  expect(api.submit).toHaveBeenCalledTimes(1)
  expect(api.submit.mock.calls[0][0]).toEqual(body)
  expect(w.emitted('submitted')).toEqual([['new']])
  expect(w.get(start).attributes('disabled')).toBeDefined()
})

it('keeps running QC, unavailable, ambiguous and unsorted inputs out of the workflow', async () => {
  const { wrapper: w } = render({ fileIds: ['a', 'b'], referenceId: 'r1' })
  await flushPromises()
  expect(w.get(note).text()).toContain('single')
  await w.get(pick).setValue('e')
  expect(w.get(note).text()).toContain('coordinate')
  expect(w.get(ref).attributes('disabled')).toBeDefined()
  await w.get(pick).setValue('b')
  api.get
    .mockResolvedValueOnce({ file: files[1] })
    .mockResolvedValueOnce(references)
    .mockResolvedValueOnce([{ template_id: 'genome_qc', input_file_id: 'b', state: 'running' }])
  await w.get(ref).setValue('r1')
  await flushPromises()
  expect(w.get(note).text()).toContain('running')
  expect(api.preview).not.toHaveBeenCalled()
  expect(w.get(confirm).attributes('disabled')).toBeDefined()
})

it('previews the initial file and reference snapshot together without auto-confirming or navigating', async () => {
  const library = deferred<typeof references>()
  api.get.mockReturnValueOnce(library.promise)
  const { wrapper: w } = render(initial)
  await w.setProps({ fileIds: ['b'], referenceId: 'r2' })
  expect(w.get(pick).attributes('disabled')).toBeDefined()
  library.resolve(references)
  await flushPromises()
  expect((w.get(pick).element as HTMLSelectElement).value).toBe('a')
  expect((w.get(ref).element as HTMLSelectElement).value).toBe('r1')
  expect(api.preview).toHaveBeenCalledTimes(1)
  expect(api.preview.mock.calls[0][0]).toMatchObject({ file_id: 'a', reference_id: 'r1' })
  expect(w.emitted('context')?.slice(-1)[0]).toEqual([['a'], 'r1'])
  expect((w.get(confirm).element as HTMLInputElement).checked).toBe(false)
  expect(w.get(start).attributes('disabled')).toBeDefined()
  expect(api.submit).not.toHaveBeenCalled()
  await w.get(confirm).setValue(true)
  await w.get(start).trigger('click')
  await flushPromises()
  expect(w.emitted('submitted')).toEqual([['new']])
})

it('does not use missing references or fall back to a different file on startup', async () => {
  const { wrapper: w } = render({ fileIds: ['d'], referenceId: 'r1' })
  await flushPromises()
  expect((w.get(pick).element as HTMLSelectElement).value).toBe('')
  expect(w.get(note).text()).toContain('changed')
  const { wrapper: other } = render({ fileIds: ['a'], referenceId: 'r3' })
  await flushPromises()
  expect((other.get(ref).element as HTMLSelectElement).value).toBe('')
  expect(other.get(note).text()).toContain('changed')
  expect(api.preview).not.toHaveBeenCalled()
  expect(api.submit).not.toHaveBeenCalled()
})

it.each([
  { available: null },
  { available: 199 },
  { available: -1 },
  { bytes: 0 },
  { bytes: Number.NaN },
  { steps: ['quickcheck', 'realign', 'flagstat', 'stats', 'coverage'] },
  { steps: ['quickcheck'] },
  { reference_id: 'r2' },
  { input_bytes: 1499 },
  { checkpoint_bytes: 123 },
])('rejects insufficient or uncertain space and mismatched plans %o', async (bad) => {
  api.preview.mockResolvedValueOnce({ ...plan, ...bad })
  const { wrapper: w } = render(initial)
  await flushPromises()
  expect(w.find(note).exists()).toBe(true)
  expect(w.get(confirm).attributes('disabled')).toBeDefined()
  expect(api.submit).not.toHaveBeenCalled()
})

it('shows a safe mismatch message, allows another choice and hides previous private paths', async () => {
  i18n.global.locale.value = 'zh-CN'
  api.preview.mockRejectedValueOnce({ body: { code: 'REFERENCE_MISMATCH', detail: '/private/error' } })
  const { wrapper: w } = render(initial)
  await flushPromises()
  expect(w.get(note).text()).toContain('未精确匹配')
  expect(w.html()).not.toContain('/private/')
  await w.get(paths).trigger('click')
  api.preview.mockResolvedValueOnce({
    ...plan,
    reference_id: 'r2',
    steps: steps.filter((id) => id !== 'index'),
    bytes: 0,
    available: null,
  })
  await w.get(ref).setValue('r2')
  await flushPromises()
  expect(w.text()).toContain('现有索引')
  expect(w.text()).toContain('未知')
  expect(w.html()).not.toContain('/private/')
  expect(w.get(confirm).attributes('disabled')).toBeUndefined()
  expect(api.submit).not.toHaveBeenCalled()
})

it('drops a stale preview, resets confirmation on switching and retires a former session', async () => {
  const late = deferred<typeof plan>()
  api.preview.mockReturnValueOnce(late.promise)
  const { wrapper: w, app } = render(initial)
  await flushPromises()
  await w.get(pick).setValue('b')
  await w.get(ref).setValue('r2')
  await flushPromises()
  await w.get(confirm).setValue(true)
  expect(w.get(start).attributes('disabled')).toBeUndefined()
  late.resolve(plan)
  await flushPromises()
  expect(w.emitted('context')?.slice(-1)[0]).toEqual([['b'], 'r2'])
  expect(api.preview.mock.calls[0][1].aborted).toBe(true)
  await w.get(ref).setValue('r1')
  await flushPromises()
  expect(w.get(start).attributes('disabled')).toBeDefined()
  app.auth = null
  app.auth = { mode: 'server', setup_required: false, authenticated: true }
  await flushPromises()
  expect(w.find(start).exists()).toBe(false)
  expect(api.submit).not.toHaveBeenCalled()
})

it('keeps one busy interval through the final preview and receipt, not the initial preview', async () => {
  const { wrapper: w } = render(initial)
  await flushPromises()
  expect(w.emitted('busy')).toBeUndefined()
  const preflight = deferred<typeof plan>()
  const job = deferred<typeof receipt>()
  api.preview.mockReturnValueOnce(preflight.promise)
  api.submit.mockReturnValueOnce(job.promise)
  await w.get(confirm).setValue(true)
  await w.get(start).trigger('click')
  await flushPromises()
  expect(w.emitted('busy')).toEqual([[true]])
  expect(api.submit).not.toHaveBeenCalled()
  preflight.resolve(plan)
  await flushPromises()
  expect(api.submit).toHaveBeenCalledOnce()
  expect(w.emitted('busy')).toEqual([[true]])
  job.resolve(receipt)
  await flushPromises()
  expect(w.emitted('busy')).toEqual([[true], [false]])
  expect(w.emitted('submitted')).toEqual([['new']])
})

it.each(['file', 'reference', 'index', 'event', 'leave'])(
  'stops before submission when %s changes during final checks',
  async (change) => {
    const { wrapper: w, live } = render(initial)
    await flushPromises()
    await w.get(confirm).setValue(true)
    const detail = deferred<{ file: (typeof files)[number] }>()
    api.get.mockReturnValueOnce(detail.promise)
    if (change === 'reference') api.get.mockResolvedValueOnce([{ ...references[0], fasta_path: '/another' }])
    if (change === 'index') api.preview.mockResolvedValueOnce({ ...plan, bytes: 222 })
    await w.get(start).trigger('click')
    expect(w.emitted('busy')).toEqual([[true]])
    if (change === 'event') live.refsTick++
    if (change === 'leave') await w.setProps({ active: false })
    detail.resolve({ file: { ...files[0], mtime: change === 'file' ? 'changed' : 'first' } })
    await flushPromises()
    expect(w.emitted('busy')).toEqual([[true], [false]])
    expect(api.submit).not.toHaveBeenCalled()
    expect(w.emitted('submitted')).toBeUndefined()
    if (change !== 'leave') expect(w.get(start).attributes('disabled')).toBeDefined()
  },
)

it.each(['lost', 'wrongFile', 'wrongReference', 'wrongStep'])(
  'never resends a workflow after an ambiguous receipt (%s)',
  async (scenario) => {
    if (scenario === 'lost') api.submit.mockRejectedValueOnce(Error('/private/error'))
    else if (scenario === 'wrongFile') api.submit.mockResolvedValueOnce({ ...receipt, input_file_id: 'b' })
    else
      api.submit.mockResolvedValueOnce({
        ...receipt,
        steps: receipt.steps.map((s, i) =>
          i !== 2
            ? s
            : {
                ...s,
                ...(scenario === 'wrongReference'
                  ? { params: { reference_id: 'r2' } }
                  : { tool_id: 'realign' }),
              },
        ),
      })
    const { wrapper: w, live } = render(initial)
    await flushPromises()
    await w.get(confirm).setValue(true)
    await w.get(start).trigger('click')
    await flushPromises()
    live.filesTick++
    await flushPromises()
    expect(w.get(note).text()).toContain('unconfirmed')
    expect(w.emitted('busy')).toEqual([[true], [false]])
    expect(w.html()).not.toContain('/private/')
    expect(w.emitted('submitted')).toBeUndefined()
    expect(w.get(start).attributes('disabled')).toBeDefined()
    await w.get(start).trigger('click')
    expect(api.submit).toHaveBeenCalledTimes(1)
  },
)

it('does not attach a delayed workflow receipt to a new conversation', async () => {
  const late = deferred<typeof receipt>()
  api.submit.mockReturnValueOnce(late.promise)
  const { wrapper: w } = render(initial)
  await flushPromises()
  await w.get(confirm).setValue(true)
  await w.get(start).trigger('click')
  await flushPromises()
  expect(api.submit).toHaveBeenCalledTimes(1)
  await w.setProps({ active: false })
  await w.setProps({ active: true })
  expect(api.submit.mock.calls[0][1].aborted).toBe(true)
  late.resolve(receipt)
  await flushPromises()
  expect(w.emitted('submitted')).toBeUndefined()
  expect(w.find(start).exists()).toBe(false)
})
