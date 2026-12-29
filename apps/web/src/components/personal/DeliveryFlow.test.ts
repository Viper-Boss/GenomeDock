// SPDX-License-Identifier: AGPL-3.0-only
import { createPinia } from 'pinia'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { createMemoryHistory, createRouter } from 'vue-router'
import { createI18n } from 'vue-i18n'
import type { FileRecord } from '../../api/types'
import { useLive } from '../../stores/live'
import DeliveryCheck from './DeliveryCheck.vue'
import { isDeliveryPair, verifiedMates } from './delivery'
import { MANIFEST_MAX_BYTES, MANIFEST_MAX_LINES } from './deliveryManifest'

const mock = vi.hoisted(() => ({ request: vi.fn(), post: vi.fn() }))
vi.mock('../../api/client', () => ({
  request: mock.request,
  api: mock,
  requestId: () => 'synthetic-request',
}))
enableAutoUnmount(afterEach)
beforeEach(() => vi.resetAllMocks())
const a = 'b1'.repeat(32),
  b = 'c2'.repeat(32)
function file(id: string, name: string, overrides: Partial<FileRecord> = {}) {
  return {
    id,
    display_name: name,
    path: '/synthetic/private/' + name,
    format: 'fastq',
    exists: true,
    byte_size: 150,
    mtime: '2026-01-01T00:00:00Z',
    created_at: '2026-01-02T00:00:00Z',
    sha256: a,
    ...overrides,
  } as FileRecord
}
const one = file('a', 'Demo_R1_001.fq')
const two = file('b', 'Demo_R2_001.fq.gz', { format: 'fastq_gz' })
const list = [a + '  ' + one.display_name, b + ' *' + two.display_name].join('\n')
const done = (fileId: string, digest: string) => ({
  id: 'job-' + fileId,
  state: 'completed',
  input_file_id: fileId,
  kind: 'sha256',
  result: { sha256: digest },
  params: { request: { kind: 'sha256', file_id: fileId, client_request_id: 'synthetic-request' } },
})
const by = (name: string) => '[data-test=delivery-' + name + ']'
async function inspect(files: FileRecord[] = [two, one], unreadable = '') {
  const router = createRouter({
    history: createMemoryHistory(),
    routes: [
      { path: '/personal', component: DeliveryCheck },
      ...['/convert', '/files', '/references', '/jobs'].map((path) => ({
        path,
        component: { template: '<div/>' },
      })),
    ],
  })
  await router.push('/personal')
  mock.request.mockImplementation(async (_: string, url: string) => {
    if (url.includes('files?')) return { items: files, total: files.length }
    if (url.endsWith('references')) return []
    const record = files.find((f) => url.endsWith('/' + f.id))
    if (!record || record.id === unreadable) throw new Error('private error')
    return { file: { ...record }, matches: [], index_candidates: [] }
  })
  mock.post.mockImplementation(async (_, body) => done(body.file_id, body.file_id === 'a' ? a : b))
  const view = mount(DeliveryCheck, {
    attachTo: document.body,
    global: {
      plugins: [createPinia(), router, createI18n({ legacy: false, locale: 'en' })],
      stubs: { JobState: true, JobProgress: true },
    },
  })
  await flushPromises()
  for (const box of view.findAll('.choice input').reverse()) await box.setValue(true)
  await view.get('.scope .primary').trigger('click')
  await flushPromises()
  const input = view.get<HTMLInputElement>(by('manifest-file'))
  const upload = async (text: string | Promise<ArrayBuffer>, size?: number) => {
    const bytes = new TextEncoder().encode(typeof text === 'string' ? text : '')
    const fixture = {
      name: 'private-sums.txt',
      size: size ?? bytes.byteLength,
      arrayBuffer: () => (typeof text === 'string' ? Promise.resolve(bytes.buffer) : text),
    }
    Object.defineProperty(input.element, 'files', { value: [fixture], configurable: true })
    await input.trigger('change')
    await flushPromises()
  }
  const start = async () => {
    await view.get(by('review')).trigger('click')
    expect(view.get<HTMLInputElement>(by('confirm')).element.checked).toBe(false)
    await view.get(by('confirm')).setValue(true)
    await view.get(by('start')).trigger('click')
    await flushPromises()
  }
  return { view, upload, start }
}
it('retains only locally scoped entries and dismisses a late file read without restoring old values', async () => {
  const { view, upload } = await inspect()
  await upload(list + '\n' + b + '  ../private/hidden-path\n')
  expect(view.find('textarea').exists()).toBe(false)
  expect(view.html()).not.toMatch(/hidden-path|private-sums|synthetic\/private/)
  expect(view.get(by('issue')).attributes('data-reason')).toBe('unsafe')
  expect(view.get(by('summary')).attributes('data-ready')).toBe('2')
  let finish!: (data: ArrayBuffer) => void
  await upload(
    new Promise((resolve) => {
      finish = resolve
    }),
    list.length,
  )
  expect(view.get<HTMLInputElement>('.choice input').element.disabled).toBe(true)
  await view.get(by('manifest-clear')).trigger('click')
  finish(new TextEncoder().encode(list).buffer)
  await flushPromises()
  expect(view.get(by('summary')).attributes('data-ready')).toBe('0')
  expect(view.get<HTMLTextAreaElement>('textarea').element.value).toBe('')
  expect(mock.post).not.toHaveBeenCalled()
})
it('never retains the prior manifest or enables packing after a rejected replacement', async () => {
  const { view, upload } = await inspect()
  await upload(list)
  await upload(list, MANIFEST_MAX_BYTES + 1)
  expect(view.text()).toContain('No entries applied')
  expect(view.find(by('review')).exists()).toBe(false)
  expect(view.find('.packing-link a').exists()).toBe(false)
  await view.get('textarea').setValue(list + '\n' + 'z'.repeat(MANIFEST_MAX_BYTES))
  expect(view.get<HTMLTextAreaElement>('textarea').element.value).toBe('')
  expect(view.find('.packing-link a').exists()).toBe(false)
  await view.get(by('manifest-clear')).trigger('click')
  expect(view.get(by('summary')).attributes('data-ready')).toBe('0')
  expect(view.findAll('.packing-link a')).toHaveLength(2)
})
it('exposes paths on demand only for duplicate names, with distinct ordinals and no unprompted requests', async () => {
  const { view, upload } = await inspect([
    one,
    file('b', one.display_name, { path: '/alternate/' + one.display_name }),
  ])
  const paths = view.findAll(by('path'))
  expect(paths).toHaveLength(2)
  expect(view.text()).not.toContain('/alternate/')
  const count = mock.request.mock.calls.length
  await paths[1].trigger('click')
  expect(view.text()).toContain('/alternate/')
  await paths[0].trigger('click')
  expect(view.text()).not.toContain('/alternate/')
  expect(view.text()).toContain(one.path)
  await paths[0].trigger('click')
  await upload(list)
  expect(view.text()).not.toContain(one.path)
  expect(view.get(by('issue')).attributes('data-reason')).toBe('ambiguous')
  expect(view.find('.packing-link a').exists()).toBe(false)
  expect(mock.request).toHaveBeenCalledTimes(count)
  expect(mock.post).not.toHaveBeenCalled()
})
it('paginates anonymous issues and includes missing details in the total without submitting them', async () => {
  const { view, upload, start } = await inspect([one, two], 'b')
  await upload(list + '\n' + Array(13).fill('ignored-private').join('\n'))
  expect(view.get(by('summary')).attributes()).toMatchObject({ 'data-ready': '1', 'data-total': '2' })
  expect(view.get(by('issue')).attributes('data-reason')).toBe('unavailable')
  expect(view.get(by('missed')).text()).toContain(two.display_name)
  expect(view.get(by('missed')).text()).not.toContain(two.path)
  expect(view.findAll(by('issue'))).toHaveLength(8)
  expect(view.html()).not.toMatch(/ignored-private|private error/)
  await view.get('[aria-label="Next issues"]').trigger('click')
  expect(view.findAll(by('issue'))).toHaveLength(6)
  await start()
  expect(mock.post).toHaveBeenCalledOnce()
  expect(mock.post.mock.calls[0][1].file_id).toBe(one.id)
  expect(view.get(by('summary')).attributes('data-matched')).toBe('1')
  expect(view.text()).not.toContain('Files matched at the time of these checks')
})
it('restores keyboard focus on Escape and snapshots the locked selection only on confirmation', async () => {
  const { view, upload, start } = await inspect()
  await upload(list)
  await view.get(by('review')).trigger('click')
  expect(document.activeElement).toBe(view.get(by('confirm')).element)
  expect(view.get<HTMLButtonElement>(by('start')).element.disabled).toBe(true)
  expect(view.get<HTMLInputElement>(by('manifest-file')).element.disabled).toBe(true)
  expect(view.get<HTMLButtonElement>(by('manifest-clear')).element.disabled).toBe(true)
  expect(
    view.findAll<HTMLInputElement>('input[type=checkbox]:not([data-test])').every((c) => c.element.disabled),
  ).toBe(true)
  await view.get(by('confirm')).setValue(true)
  await view.get(by('confirm')).trigger('keydown', { key: 'Escape' })
  expect(document.activeElement).toBe(view.get(by('review')).element)
  expect(mock.post).not.toHaveBeenCalled()
  await start()
  expect(mock.post.mock.calls.map((row) => row[1].file_id)).toEqual(['b', 'a'])
  expect(view.get(by('summary')).attributes('data-matched')).toBe('2')
  expect(view.findAll(by('job')).map((el) => el.attributes('href'))).toEqual([
    '/jobs?id=job-b',
    '/jobs?id=job-a',
  ])
  expect(view.get(by('pack-pair')).attributes('href')).toBe('/convert?kind=reads_pack&file=a&mate=b')
  await upload(list.replace(b, a))
  expect(view.find(by('pack-pair')).exists()).toBe(false)
  expect(view.get(by('summary')).attributes('data-mismatch')).toBe('1')
  expect(mock.post).toHaveBeenCalledTimes(2)
})
it('preserves the manual entry but blocks a conflicting manifest from claiming a match or offering a pair', async () => {
  const { view, upload, start } = await inspect([one, two])
  await view.get('.hash').setValue(a.toUpperCase())
  await upload(list.replace(a, b))
  expect(view.get(by('issue')).attributes('data-reason')).toBe('manual_conflict')
  expect(view.get<HTMLInputElement>('.hash').element.value).toBe(a.toUpperCase())
  expect(view.get(by('summary')).attributes('data-ready')).toBe('1')
  await start()
  expect(view.get(by('summary')).attributes('data-matched')).toBe('1')
  expect(view.find(by('pack-pair')).exists()).toBe(false)
  expect(view.get('article').find('.packing-link a').exists()).toBe(false)
  expect(view.findAll('article')[1].get('.packing-link a').attributes('href')).toBe(
    '/convert?kind=reads_pack&file=b',
  )
  await upload(list)
  expect(view.find(by('issues')).exists()).toBe(false)
  expect(view.get('.tally').text()).toContain('Filled 1 · Lines skipped 0')
  expect(view.get(by('summary')).attributes('data-ready')).toBe('1')
  await start()
  expect(view.find(by('pack-pair')).exists()).toBe(true)
})
it.each(['id', 'mtime', 'byte_size', 'path', 'format', 'created_at', 'display_name', 'exists'])(
  'rejects a changed %s after computation and never unlocks a stale match',
  async (key) => {
    const { view, upload, start } = await inspect([one, two])
    await upload(list)
    mock.request
      .mockResolvedValueOnce({ file: one })
      .mockResolvedValueOnce({ file: { ...one, [key]: key === 'exists' ? false : 'replaced' } })
    await start()
    expect(mock.post).toHaveBeenCalledOnce()
    expect(view.get(by('state')).attributes('data-status')).toBe('error')
    expect(view.find('article code').exists()).toBe(false)
    expect(view.find(by('job')).exists()).toBe(false)
    expect(view.get(by('summary')).attributes('data-matched')).toBe('0')
    expect(view.get(by('summary')).attributes('data-ready')).toBe('1')
    expect(view.find(by('stale')).exists()).toBe(true)
    await view.get(by('manifest-clear')).trigger('click')
    expect(view.get('article').find('.packing-link a').exists()).toBe(false)
  },
)
it.each([true, false])(
  'requires an explicit release after an unidentifiable response, batch=%s',
  async (batch) => {
    const { view, upload, start } = await inspect([one])
    await upload(list)
    mock.post.mockResolvedValueOnce({ ...done('a', a), id: undefined })
    if (batch) await start()
    else {
      await view.get('article button').trigger('click')
      await flushPromises()
    }
    expect(view.get<HTMLInputElement>('.choice input').element.disabled).toBe(true)
    expect(view.find('article code').exists()).toBe(false)
    expect(
      view.find(by('review')).exists() && !view.get<HTMLButtonElement>(by('review')).element.disabled,
    ).toBe(false)
    await view.get(by(batch ? 'unlock' : 'single-unlock')).trigger('click')
    expect(mock.post).toHaveBeenCalledOnce()
    expect(view.get<HTMLButtonElement>(by('review')).element.disabled).toBe(false)
  },
)
it('previews and submits at most 24 at a time and requires a fresh opt-in for the remainder', async () => {
  const files = Array.from({ length: 25 }, (_, i) => file('demo' + i, 'Synthetic' + i + '.fq'))
  const { view, upload, start } = await inspect(files)
  await upload(files.map((f) => b + '  ' + f.display_name).join('\n'))
  await view.get(by('review')).trigger('click')
  expect(view.findAll('ol li')).toHaveLength(24)
  await view.get(by('confirm')).setValue(true)
  await view.get(by('start')).trigger('click')
  await flushPromises()
  expect(view.get(by('summary')).attributes()).toMatchObject({ 'data-ready': '1', 'data-matched': '24' })
  expect(mock.post).toHaveBeenCalledTimes(24)
  await start()
  expect(mock.post).toHaveBeenCalledTimes(25)
  expect(view.get(by('summary')).attributes('data-matched')).toBe('25')
})
it('only links a unique R1 then R2 with distinct matching checksums', () => {
  const hashes = new Map([
    ['a', a],
    ['b', b],
  ])
  expect(verifiedMates([two, one], hashes).get('a')).toBe(two)
  expect(isDeliveryPair(two, one)).toBe(false)
  for (const changed of [
    { path: '/synthetic/private/Demo_R2_002.fq' },
    { path: '/other/Demo_R2_001.fq.gz' },
    { path: '/synthetic/private/Other_R2_001.fq' },
    { exists: false },
    { byte_size: 0 },
    { format: 'bam' },
    { extension_mismatch: true },
    { id: one.id },
  ])
    expect(isDeliveryPair(one, { ...two, ...changed } as FileRecord)).toBe(false)
  expect(verifiedMates([one, two], new Map([['a', a]])).size).toBe(0)
  expect(
    verifiedMates(
      [one, two],
      new Map([
        ['a', a],
        ['b', a.toUpperCase()],
      ]),
    ).size,
  ).toBe(0)
  expect(verifiedMates([one, two, { ...two, id: 'other', exists: false }], hashes).size).toBe(0)
})

it('only offers the unchecked single-read shortcut when there is no manifest', async () => {
  const { view, upload, start } = await inspect([one, two])
  await upload(a + '  ' + one.display_name)
  expect(view.findAll('.packing-link a')).toHaveLength(0)
  await start()
  expect(view.findAll('.packing-link a')).toHaveLength(1)
  expect(view.get('.packing-link a').attributes('href')).toBe('/convert?kind=reads_pack&file=a')
  await view.get(by('manifest-clear')).trigger('click')
  expect(view.findAll('.packing-link a')).toHaveLength(2)
})
it.each([true, false])('blocks stale packing after a definite conflict, batch=%s', async (batch) => {
  const { view, upload, start } = await inspect([one, two])
  await upload(list)
  if (batch) {
    mock.post.mockResolvedValueOnce({
      ...done('a', a),
      state: 'failed',
      error_code: 'CONFLICT',
      error_message: 'private error',
    })
    await start()
    expect(mock.post).toHaveBeenCalledOnce()
  } else {
    await start()
    expect(view.find(by('pack-pair')).exists()).toBe(true)
    mock.post.mockRejectedValueOnce({ status: 409, body: { code: 'CONFLICT', message_en: 'private error' } })
    await view.get('article button').trigger('click')
    await flushPromises()
  }
  expect(view.find(by('pack-pair')).exists()).toBe(false)
  expect(view.get(by('stale')).text()).toContain('Check the original')
  expect(view.html()).not.toContain('private error')
  expect(view.get('article').find('.packing-link a').exists()).toBe(false)
  await view.get(by('manifest-clear')).trigger('click')
  expect(view.get('article').find('.packing-link a').exists()).toBe(false)
  await view.get('.scope .primary').trigger('click')
  await flushPromises()
  expect(view.find(by('stale')).exists()).toBe(false)
  expect(view.findAll('.packing-link a')).toHaveLength(2)
})

it('drops the previous single error and task link during an explicit batch review', async () => {
  const { view, upload, start } = await inspect([one])
  mock.post.mockResolvedValueOnce({ ...done('a', a), id: 'failedTask', state: 'failed', result: null })
  await view.get('article button').trigger('click')
  await flushPromises()
  expect(view.text()).toContain('No usable result')
  expect(view.find('a[href="/jobs?id=failedTask"]').exists()).toBe(true)
  await upload(a + '  ' + one.display_name)
  await start()
  expect(view.text()).not.toContain('No usable result')
  expect(view.find('a[href="/jobs?id=failedTask"]').exists()).toBe(false)
  expect(view.get(by('summary')).attributes('data-matched')).toBe('1')
})
it('coalesces file changes, suspends links offline and retires just the removed source', async () => {
  const records = [{ ...one }, { ...two, sha256: b }]
  const { view, upload, start } = await inspect(records)
  await upload(list)
  await start()
  expect(view.find(by('pack-pair')).exists()).toBe(true)
  const live = useLive()
  const calls = mock.request.mock.calls.length
  vi.useFakeTimers()
  try {
    live.filesTick++
    live.filesTick++
    await vi.advanceTimersByTimeAsync(0)
    expect(view.find(by('pack-pair')).exists()).toBe(false)
    await vi.advanceTimersByTimeAsync(155)
    expect(mock.request.mock.calls).toHaveLength(calls + 2)
    expect(view.find(by('pack-pair')).exists()).toBe(true)
    live.connected = false
    await vi.advanceTimersByTimeAsync(0)
    expect(view.find(by('pack-pair')).exists()).toBe(false)
    records.pop()
    live.connected = true
    live.filesTick++
    await vi.advanceTimersByTimeAsync(155)
    expect(view.find(by('pack-pair')).exists()).toBe(false)
    expect(view.findAll(by('stale'))).toHaveLength(1)
    expect(view.get(by('summary')).attributes('data-matched')).toBe('1')
    expect(view.findAll(by('job'))).toHaveLength(1)
    expect(mock.post).toHaveBeenCalledTimes(2)
  } finally {
    vi.useRealTimers()
  }
})

describe('private delivery report', () => {
  const preview = by('report-preview')
  const create = vi.fn(() => 'blob:delivery')
  const revoke = vi.fn()
  const save = vi.fn()
  beforeEach(() => {
    vi.stubGlobal(
      'URL',
      class extends URL {
        static createObjectURL = create
        static revokeObjectURL = revoke
      },
    )
    vi.spyOn(HTMLAnchorElement.prototype, 'click').mockImplementation(function (this: HTMLAnchorElement) {
      save(this.download, this.href)
    })
  })
  afterEach(() => {
    vi.useRealTimers()
    vi.restoreAllMocks()
    vi.unstubAllGlobals()
  })
  function available(view: Awaited<ReturnType<typeof inspect>>['view']) {
    const button = view.find<HTMLButtonElement>(by('report'))
    return button.exists() && !button.element.disabled
  }
  async function measured() {
    const { view, upload, start } = await inspect([one, { ...two, sha256: b }, file('c', 'Other.fq')])
    await upload(list)
    expect(available(view)).toBe(false)
    await start()
    expect(available(view)).toBe(true)
    mock.post.mockClear()
    mock.request.mockClear()
    return view
  }
  function holdRegistration() {
    let finish!: (value: { file: FileRecord }) => void
    const late = new Promise<{ file: FileRecord }>((resolve) => {
      finish = resolve
    })
    mock.request.mockReturnValueOnce(late)
    return () => finish({ file: { ...one } })
  }

  type ReviewView = Awaited<ReturnType<typeof inspect>>['view']
  const filter = (state: string) => by('report-filter-' + state)
  const visibleNumbers = (view: ReviewView) =>
    view
      .get(preview)
      .findAll(by('report-jump'))
      .map((row) => Number(row.attributes('data-number')))

  async function downloadedNumbers() {
    const html = await new Promise<string>((resolve, reject) => {
      const reader = new FileReader()
      reader.onload = () => resolve(String(reader.result))
      reader.onerror = () => reject(reader.error)
      reader.readAsText(vi.mocked(URL.createObjectURL).mock.calls[0][0] as Blob)
    })
    expect(html).not.toMatch(/Demo_R|Other\.fq|Private\d+|synthetic\/private|job-[ab]|[a-f0-9]{64}/i)
    const report = new DOMParser().parseFromString(html, 'text/html')
    return Array.from(report.querySelectorAll('tbody th'), (el) => el.textContent)
  }

  async function roundTrip(view: ReviewView, button: HTMLButtonElement, number: number) {
    expect(button.dataset.number).toBe(String(number))
    button.focus()
    button.click()
    await flushPromises()
    const card = view.get('#delivery-file-' + number)
    expect(document.activeElement).toBe(card.element)
    expect(view.findAll(by('return'))).toHaveLength(1)
    await card.get(by('return')).trigger('click')
    await flushPromises()
    expect(document.activeElement).toBe(button)
  }

  const changes = (view: ReviewView) =>
    view
      .findAll(by('compare-row'))
      .map((row) => [
        Number(row.attributes('data-number')),
        row.attributes('data-before'),
        row.attributes('data-after'),
      ])

  it('compares reordered lists by file, prioritizes lost matches and counts only newly verified files', async () => {
    const same = file('id-stable', 'Stable.fq', { sha256: b })
    const fixed = file('id-fixed', 'Corrected.fq', { sha256: b })
    const { view, upload, start } = await inspect([one, { ...two, sha256: b }, same, fixed])
    view.get<HTMLDetailsElement>('details.manifest').element.open = true
    const unchanged = b + '  ' + same.display_name
    const wrong = a + '  ' + fixed.display_name
    const [first, second] = list.split('\n')
    await upload([unchanged, second, 'bad-canary', wrong, a + '  ../unsafe-canary'].join('\n'))
    await start()
    expect(mock.post.mock.calls.map(([, body]) => body.file_id)).toEqual([two.id, same.id, fixed.id])
    mock.request.mockClear()
    const store = vi.spyOn(Storage.prototype, 'setItem')
    await view.get(by('compare-start')).trigger('click')
    // #1 has a cached hash only. #2 disappears. #3 still matches. #4 now matches its measurement.
    await upload([b + '  ' + fixed.display_name, '', first, unchanged].join('\n'))
    expect(changes(view)).toEqual([
      [2, 'match', 'review'],
      [1, 'review', 'pending'],
    ])
    expect(view.get(by('compare-open')).get('span').text()).toBe('2')
    expect(view.get(by('compare-resolved')).get('span').text()).toBe('1')
    expect(view.get(by('compare-issues')).text().match(/\d+/g)).toEqual(['2', '0'])
    expect(view.get(by('compare-lost')).text()).toContain('1')
    const privateData =
      /Demo_R|Stable\.fq|Corrected\.fq|canary|private-sums|synthetic\/private|job-|id-(?:stable|fixed)|[a-f0-9]{64}/i
    expect(view.get(by('comparison')).html()).not.toMatch(privateData)
    await roundTrip(view, view.get<HTMLButtonElement>(by('compare-jump')).element, 2)
    await view.get(by('compare-resolved')).trigger('click')
    expect(changes(view)).toEqual([[4, 'mismatch', 'match']])
    expect(view.get(by('comparison')).html()).not.toMatch(privateData)
    await roundTrip(view, view.get<HTMLButtonElement>(by('compare-jump')).element, 4)
    expect(changes(view)).toEqual([[4, 'mismatch', 'match']])
    await view.get(by('compare-end')).trigger('click')
    expect(view.find(by('comparison')).exists()).toBe(false)
    expect(view.get(by('summary')).attributes('data-matched')).toBe('2')
    expect(mock.request).not.toHaveBeenCalled()
    expect(mock.post).toHaveBeenCalledTimes(3)
    expect(store).not.toHaveBeenCalled()
    expect(create).not.toHaveBeenCalled()
  })

  it('keeps both ambiguous files open and never lets a manual conflict inherit a prior match', async () => {
    const { view, upload, start } = await inspect([one, two, file('copy', two.display_name)])
    const manual = view.get<HTMLInputElement>('#delivery-file-1 .hash')
    await manual.setValue(a)
    await upload(list)
    await start()
    expect(mock.post).toHaveBeenCalledOnce()
    mock.request.mockClear()
    await view.get(by('compare-start')).trigger('click')
    await upload(list.replace(a, b))
    expect(changes(view)).toEqual([
      [1, 'match', 'review'],
      [2, 'review', 'review'],
      [3, 'review', 'review'],
    ])
    // The matching manual entry was not an issue. A single ambiguous line counts only once.
    expect(view.get(by('compare-issues')).text().match(/\d+/g)).toEqual(['1', '2'])
    expect(manual.element.value).toBe(a)
    await manual.setValue(b)
    expect(changes(view)[0]).toEqual([1, 'match', 'mismatch'])
    expect(view.get(by('compare-resolved')).get('span').text()).toBe('0')
    expect(mock.request).not.toHaveBeenCalled()
    expect(mock.post).toHaveBeenCalledOnce()
  })

  it('keeps a manual-only match open until the list also agrees with the measured value', async () => {
    const { view, upload } = await inspect([one, two])
    await view.get('#delivery-file-1 .hash').setValue(a)
    await upload(list.replace(a, b))
    await view.get('#delivery-file-1 button').trigger('click')
    await flushPromises()
    mock.request.mockClear()
    await view.get(by('compare-start')).trigger('click')
    await upload(b + '  ' + two.display_name)
    expect(changes(view)).toContainEqual([1, 'review', 'match'])
    expect(view.get(by('comparison')).text()).toContain('Manual match only')
    expect(view.get(by('compare-resolved')).get('span').text()).toBe('0')
    await upload(list)
    expect(view.get(by('compare-resolved')).get('span').text()).toBe('1')
    await view.get(by('compare-resolved')).trigger('click')
    expect(changes(view)).toEqual([[1, 'review', 'match']])
    expect(mock.post).toHaveBeenCalledOnce()
    expect(mock.request).not.toHaveBeenCalled()
  })

  it('hides old results while reading, after discarding a late replacement and after a rejected list', async () => {
    const { view, upload } = await inspect([one, two])
    await upload(list)
    mock.request.mockClear()
    await view.get(by('compare-start')).trigger('click')
    expect(changes(view)).toEqual([
      [1, 'pending', 'pending'],
      [2, 'pending', 'pending'],
    ])
    let finish!: (data: ArrayBuffer) => void
    const late = new Promise<ArrayBuffer>((resolve) => {
      finish = resolve
    })
    await upload(late, list.length)
    expect(changes(view)).toEqual([])
    await view.get(by('manifest-clear')).trigger('click')
    finish(new TextEncoder().encode(list).buffer)
    await flushPromises()
    expect(changes(view)).toEqual([])
    await upload(list, MANIFEST_MAX_BYTES + 1)
    expect(changes(view)).toEqual([])
    await upload(a + '  ' + one.display_name)
    expect(changes(view)).toContainEqual([2, 'pending', 'review'])
    expect(view.get(by('compare-resolved')).get('span').text()).toBe('0')
    expect(mock.request).not.toHaveBeenCalled()
    expect(mock.post).not.toHaveBeenCalled()
  })

  it('shows a changed registration first after reconnecting and never reuses the stale measurement', async () => {
    const records = [file('other', 'Private-other.fq'), { ...one }]
    const { view, upload, start } = await inspect(records)
    await upload(a + '  ' + one.display_name)
    await start()
    mock.request.mockClear()
    const live = useLive()
    view.get<HTMLDetailsElement>('details.manifest').element.open = true
    await view.get(by('compare-start')).trigger('click')
    expect(changes(view)).toEqual([[1, 'review', 'review']])
    await view.get(by('compare-stable')).trigger('click')
    expect(changes(view)).toEqual([[2, 'match', 'match']])
    view.get<HTMLButtonElement>(by('compare-jump')).element.focus()
    vi.useFakeTimers()
    live.connected = false
    await vi.advanceTimersByTimeAsync(0)
    expect(changes(view)).toEqual([])
    expect(document.activeElement).toBe(view.get(by('comparison')).element)
    expect(mock.request).not.toHaveBeenCalled()
    const finish = holdRegistration()
    live.connected = true
    await vi.advanceTimersByTimeAsync(160)
    expect(mock.request.mock.calls[0].slice(0, 2)).toEqual(['GET', '/api/v1/files/a'])
    expect(changes(view)).toEqual([])
    expect(view.find(by('compare-start')).exists()).toBe(false)
    finish()
    await vi.advanceTimersByTimeAsync(0)
    expect(view.get(by('compare-stable')).get('span').text()).toBe('1')
    live.filesTick++
    records.pop()
    await vi.advanceTimersByTimeAsync(160)
    expect(changes(view)).toEqual([
      [2, 'match', 'review'],
      [1, 'review', 'review'],
    ])
    expect(view.get(by('compare-row')).text()).toContain('File unavailable')
    expect(view.get(by('compare-lost')).text()).toContain('1')
    expect(mock.post).toHaveBeenCalledOnce()
    expect(mock.request).toHaveBeenCalledTimes(2)
  })

  it('preserves the snapshot across a batch and reports swapped mismatches even with unchanged totals', async () => {
    const { view, upload, start } = await inspect([one, { ...two, sha256: b }])
    await upload(list.replace(b, a))
    await view.get(by('compare-start')).trigger('click')
    await view.get(by('review')).trigger('click')
    expect(changes(view)).toEqual([])
    await view.get(by('back')).trigger('click')
    await start()
    expect(changes(view)).toEqual([[2, 'pending', 'mismatch']])
    await view.get(by('compare-resolved')).trigger('click')
    expect(changes(view)).toEqual([[1, 'pending', 'match']])
    await view.get(by('compare-end')).trigger('click')
    mock.request.mockClear()
    await view.get(by('compare-start')).trigger('click')
    await upload(list.replace(a, b).split('\n').reverse().join('\n'))
    expect(changes(view)).toEqual([[1, 'match', 'mismatch']])
    expect(view.get(by('compare-issues')).text().match(/\d+/g)).toEqual(['0', '0'])
    await view.get(by('compare-resolved')).trigger('click')
    expect(changes(view)).toEqual([[2, 'mismatch', 'match']])
    expect(mock.request).not.toHaveBeenCalled()
    expect(mock.post).toHaveBeenCalledTimes(2)
  })

  it('requires list support for both a previous and a current match, including a manual fallback', async () => {
    const { view, upload, start } = await inspect([one, { ...two, sha256: b }])
    const onlySecond = list.split('\n')[1]
    await view.get('#delivery-file-1 .hash').setValue(a)
    await upload(list)
    await start()
    await view.get(by('compare-start')).trigger('click')
    await upload(onlySecond)
    expect(changes(view)).toEqual([[1, 'match', 'match']])
    expect(view.get(by('compare-row')).text()).toContain('Manual match only')
    expect(view.get(by('compare-lost')).text()).toContain('1')
    await view.get(by('compare-end')).trigger('click')
    await view.get(by('compare-start')).trigger('click')
    await upload(list)
    expect(changes(view)).toEqual([[1, 'match', 'match']])
    expect(view.get(by('compare-resolved')).attributes('aria-pressed')).toBe('true')
    expect(view.get(by('compare-stable')).get('span').text()).toBe('1')
    expect(view.find(by('compare-lost')).exists()).toBe(false)
    expect(mock.post).toHaveBeenCalledTimes(2)
  })

  it.each(['selection', 'recheck'])('drops the baseline and its return target on %s', async (cause) => {
    const { view, upload } = await inspect([one, two])
    await upload(list)
    await view.get(by('compare-start')).trigger('click')
    await view.get(by('compare-jump')).trigger('click')
    expect(view.find(by('return')).exists()).toBe(true)
    if (cause === 'selection') {
      await view.get('.choice input').setValue(false)
      expect(view.find(by('comparison')).exists()).toBe(false)
      await view.get('.choice input').setValue(true)
    }
    await view.get('.scope .primary').trigger('click')
    await flushPromises()
    await view.get('textarea').setValue(list)
    expect(view.find(by('comparison')).exists()).toBe(false)
    expect(view.find(by('return')).exists()).toBe(false)
    expect(view.find(by('compare-start')).exists()).toBe(true)
    expect(mock.post).not.toHaveBeenCalled()
  })

  it('filters only the numbered preview and returns to the same row, including unavailable details', async () => {
    const pending = file('pending-file', 'Private-pending.fq')
    const missing = file('missing-file', 'Private-missing.fq')
    const { view, upload, start } = await inspect([one, { ...two, sha256: b }, pending, missing], missing.id)
    // Physical lines 1, 3, 4, 5 map to file numbers 4, 3, 1, 2. The mismatch stops before #3.
    await upload(
      [a + '  ' + missing.display_name, '', b + '  ' + pending.display_name, list.replace(b, a)].join('\n'),
    )
    await start()
    expect(mock.post).toHaveBeenCalledTimes(2)
    mock.request.mockClear()
    await view.get(by('report')).trigger('click')
    expect(view.get(filter('all')).attributes('aria-pressed')).toBe('true')
    expect(visibleNumbers(view)).toEqual([1, 2, 3, 4])
    const groups = { match: 1, mismatch: 2, pending: 3, review: 4 }
    for (const [state, number] of Object.entries(groups)) {
      await view.get(filter(state)).trigger('click')
      expect(view.get(filter('all')).attributes('aria-pressed')).toBe('false')
      expect(visibleNumbers(view)).toEqual([number])
      const button = view.get<HTMLButtonElement>(by('report-jump')).element
      await roundTrip(view, button, number)
      expect(view.get(filter(state)).attributes('aria-pressed')).toBe('true')
      expect(visibleNumbers(view)).toEqual([number])
      expect(view.get(preview).html()).not.toMatch(
        /Demo_R|Private-(?:pending|missing)|synthetic\/private|private error|job-[ab]|[a-f0-9]{64}/i,
      )
    }
    expect(view.get(by('summary')).attributes()).toMatchObject({
      'data-matched': '1',
      'data-mismatch': '1',
      'data-ready': '1',
    })
    await view.get(by('report-jump')).trigger('keydown', { key: 'Escape' })
    await flushPromises()
    expect(document.activeElement).toBe(view.get(by('report')).element)
    await view.get(by('report')).trigger('click')
    expect(view.get(filter('all')).attributes('aria-pressed')).toBe('true')
    expect(visibleNumbers(view)).toEqual([1, 2, 3, 4])
    await view.get(by('report-jump')).trigger('click')
    await flushPromises()
    expect(view.find(by('return')).exists()).toBe(true)
    await view.get(by('manifest-clear')).trigger('click')
    await flushPromises()
    expect(view.find(by('return')).exists()).toBe(false)
    expect(view.find(preview).exists()).toBe(false)
    expect(mock.request).not.toHaveBeenCalled()
    expect(mock.post).toHaveBeenCalledTimes(2)
    expect(create).not.toHaveBeenCalled()
  })

  it('keeps the entire selection and rechecks both measurements when exporting a filtered list', async () => {
    const view = await measured()
    await view.get(by('report')).trigger('click')
    for (const key of ['pending', 'mismatch']) {
      const button = view.get<HTMLButtonElement>(filter(key))
      expect(button.element.disabled).toBe(true)
      expect(button.attributes('aria-pressed')).toBe('false')
    }
    await view.get(filter('review')).trigger('click')
    expect(visibleNumbers(view)).toEqual([3])
    expect(mock.request).not.toHaveBeenCalled()
    expect(save).not.toHaveBeenCalled()
    vi.useFakeTimers()
    await view.get(by('report-confirm')).trigger('click')
    await vi.advanceTimersByTimeAsync(1100)
    vi.useRealTimers()
    expect(mock.request.mock.calls.map(([method, url]) => [method, url])).toEqual([
      ['GET', '/api/v1/files/a'],
      ['GET', '/api/v1/files/b'],
    ])
    expect(mock.post).not.toHaveBeenCalled()
    expect(save.mock.calls).toEqual([['GenomeDock-Delivery.html', 'blob:delivery']])
    expect(await downloadedNumbers()).toEqual(['#1', '#2', '#3'])
  })

  it('pages long previews without changing numbers, the queue or the downloaded selection', async () => {
    const files = [one, ...Array.from({ length: 17 }, (_, i) => file('item' + i, 'Private' + i + '.fq'))]
    const { view, upload } = await inspect(files)
    await upload(a + '  ' + one.display_name)
    await view.get('article button').trigger('click')
    await flushPromises()
    mock.request.mockClear()
    mock.post.mockClear()
    await view.get(by('report')).trigger('click')
    const next = () => view.get<HTMLButtonElement>(by('report-next'))
    expect(visibleNumbers(view)).toEqual([1, 2, 3, 4, 5, 6, 7, 8])
    await next().trigger('click')
    await flushPromises()
    expect(document.activeElement).toBe(view.get(by('report-jump')).element)
    expect(visibleNumbers(view)[0]).toBe(9)
    await view.get(filter('review')).trigger('click')
    expect(visibleNumbers(view)[0]).toBe(2)
    await next().trigger('click')
    await next().trigger('click')
    expect(next().element.disabled).toBe(true)
    expect(visibleNumbers(view)).toEqual([18])
    await roundTrip(view, view.get<HTMLButtonElement>(by('report-jump')).element, 18)
    expect(visibleNumbers(view)).toEqual([18])
    expect(view.get(by('report-scope')).text()).toContain('1 of 18')
    await view.get(by('report-prev')).trigger('click')
    expect(visibleNumbers(view)[0]).toBe(10)
    expect(mock.request).not.toHaveBeenCalled()
    expect(mock.post).not.toHaveBeenCalled()
    await view.get(by('report-confirm')).trigger('click')
    await flushPromises()
    expect(mock.request).toHaveBeenCalledOnce()
    expect(mock.request.mock.calls[0][1]).toBe('/api/v1/files/a')
    expect(save).toHaveBeenCalledOnce()
    expect(await downloadedNumbers()).toEqual(files.map((_, i) => '#' + (i + 1)))
    expect(mock.post).not.toHaveBeenCalled()
    await view.get(by('report')).trigger('click')
    expect(visibleNumbers(view)[0]).toBe(1)
  })

  it('returns to the exact issue line even when several problems point to one file', async () => {
    const manual = file('manual', 'Manual.fq')
    const invalid = file('invalid', 'Invalid.fq')
    const { view, upload } = await inspect([one, two, manual, invalid])
    view.get<HTMLDetailsElement>('details.manifest').element.open = true
    await view.get('#delivery-file-3 .hash').setValue(a)
    mock.request.mockClear()
    const lines = [
      '',
      'not-a-digest  ' + invalid.display_name,
      b + '  ' + manual.display_name,
      b + '  ' + two.display_name,
      a + '  ' + two.display_name,
      a + '  ' + one.display_name,
      a + '  ' + one.display_name,
    ]
    await upload(lines.join('\n'))
    const issues = view.findAll(by('issue'))
    expect(issues.map((row) => row.attributes('data-reason'))).toEqual([
      'invalid',
      'manual_conflict',
      'conflict',
      'conflict',
      'duplicate',
      'duplicate',
    ])
    for (const [i, number] of [4, 3, 2, 2, 1, 1].entries()) {
      const row = issues[i]
      expect(row.text()).toContain('Line ' + (i + 2))
      expect(row.html()).not.toMatch(/Demo_R|\.fq|not-a-digest|synthetic\/private|[a-f0-9]{64}/i)
      await roundTrip(view, row.get<HTMLButtonElement>(by('issue-jump')).element, number)
    }
    await issues[0].get(by('issue-jump')).trigger('click')
    await flushPromises()
    expect(view.find(by('return')).exists()).toBe(true)
    await upload(list)
    expect(view.find(by('return')).exists()).toBe(false)
    expect(view.get<HTMLInputElement>('#delivery-file-3 .hash').element.value).toBe(a)
    expect(mock.request).not.toHaveBeenCalled()
    expect(mock.post).not.toHaveBeenCalled()
  })

  it('returns to a conflict on the second page, preserving physical line numbers across blank lines', async () => {
    const { view, upload } = await inspect([one, two])
    view.get<HTMLDetailsElement>('details.manifest').element.open = true
    const first = a + '  ' + one.display_name
    const second = b + '  ' + two.display_name
    await upload(
      [first, '', ...Array(7).fill('private-bad'), '', second, '', 'bad', second.replace(b, a)].join('\n'),
    )
    mock.request.mockClear()
    expect(view.findAll(by('issue'))[7].text()).toContain('Line 11')
    await view.get('[aria-label="Next issues"]').trigger('click')
    const issue = view.findAll(by('issue'))[1]
    expect(issue.text()).toContain('Line 14')
    await roundTrip(view, issue.get<HTMLButtonElement>(by('issue-jump')).element, 2)
    expect(view.get('#delivery-file-2 ' + by('source')).text()).toContain('Line 11, 14')
    expect(view.findAll(by('issue'))[1].text()).toContain('Line 14')
    await issue.get(by('issue-jump')).trigger('click')
    await view.get('[aria-label="Previous issues"]').trigger('click')
    expect(view.find(by('return')).exists()).toBe(false)
    expect(mock.request).not.toHaveBeenCalled()
    expect(mock.post).not.toHaveBeenCalled()
  })

  const currentIssue = by('issue') + '[aria-current="true"]'
  const issueLines = (view: ReviewView) =>
    view.findAll(by('issue')).map((row) => Number(row.attributes('data-line')))
  async function findIssue(view: ReviewView, line: number | string, via: 'enter' | 'click' = 'enter') {
    const input = view.get<HTMLInputElement>(by('issue-line'))
    await input.setValue(String(line))
    if (via === 'click') await view.get(by('issue-find')).trigger('click')
    else await input.trigger('keydown', { key: 'Enter' })
    await flushPromises()
  }

  it('locates physical lines beyond the nonblank limit and keeps the filtered page on a miss', async () => {
    const { view, upload } = await inspect([one])
    view.get<HTMLDetailsElement>('details.manifest').element.open = true
    // Whitespace counts toward source numbering, but not the manifest's nonblank limit.
    const head = [a + '  ' + one.display_name, ' \t', b + '  ../canary']
    await upload([...head, ...Array(MANIFEST_MAX_LINES - 2).fill('bad')].join('\r\n'))
    mock.request.mockClear()
    const reason = view.get<HTMLSelectElement>(by('issue-reason'))
    await reason.setValue('invalid')
    await findIssue(view, '0004097')
    const last = view.get(currentIssue)
    expect(last.attributes('data-line')).toBe('4097')
    expect(last.attributes('tabindex')).toBe('-1')
    expect(document.activeElement).toBe(last.element)
    expect(last.find(by('issue-jump')).exists()).toBe(false)
    const tail = [4092, 4093, 4094, 4095, 4096, 4097]
    expect(issueLines(view)).toEqual(tail)
    const messages: string[] = []
    for (const line of [1, 2, 4098, 0, '4.1', '4e3', '4canary', '00000004']) {
      await findIssue(view, line)
      expect(reason.element.value).toBe('invalid')
      expect(issueLines(view)).toEqual(tail)
      expect(view.find(currentIssue).exists()).toBe(false)
      const notice = view.get(by('issue-notice')).text()
      expect(notice).not.toBe('')
      expect(notice).not.toMatch(/canary|Demo_R|private-sums|[a-f0-9]{64}/i)
      messages.push(notice)
    }
    expect(messages[0]).not.toBe(messages[1])
    expect(mock.request).not.toHaveBeenCalled()
    expect(mock.post).not.toHaveBeenCalled()
  })

  it('counts issue reasons, finds lines across filters and resets the view without changing the report', async () => {
    const { view, upload, start } = await inspect([one, two])
    view.get<HTMLDetailsElement>('details.manifest').element.open = true
    // Conflict lines 2 and 12 point to file #2 on different pages of the full list.
    const conflict = a + '  ' + two.display_name
    await upload([list, '', ...Array(8).fill('canary'), conflict, b + '  ../canary'].join('\n'))
    await start()
    await view.get(by('report')).trigger('click')
    const summary = view.get(preview).text()
    mock.request.mockClear()
    const reason = view.get<HTMLSelectElement>(by('issue-reason'))
    const counts = Object.fromEntries(
      Array.from(reason.element.options, (option) => [option.value, Number(option.text.match(/\d+/)?.[0])]),
    )
    expect(counts).toEqual({ all: 11, conflict: 2, invalid: 8, unsafe: 1 })
    await findIssue(view, 12, 'click')
    expect(issueLines(view)).toEqual([11, 12, 13])
    const link = view.get(currentIssue).get<HTMLButtonElement>(by('issue-jump'))
    await roundTrip(view, link.element, 2)
    await link.trigger('click')
    expect(view.find(by('return')).exists()).toBe(true)
    await reason.setValue('conflict')
    expect(view.find(by('return')).exists()).toBe(false)
    expect(view.find(currentIssue).exists()).toBe(false)
    expect(view.get<HTMLInputElement>(by('issue-line')).element.value).toBe('')
    expect(issueLines(view)).toEqual([2, 12])
    await findIssue(view, 12)
    expect(reason.element.value).toBe('conflict')
    expect(issueLines(view)).toEqual([2, 12])
    expect(view.get(currentIssue).attributes('data-line')).toBe('12')
    await findIssue(view, 13)
    expect(reason.element.value).toBe('all')
    expect(issueLines(view)).toEqual([11, 12, 13])
    expect(view.get(currentIssue).attributes('data-reason')).toBe('unsafe')
    expect(view.get(currentIssue).find(by('issue-jump')).exists()).toBe(false)
    expect(view.get('details.manifest').html()).not.toMatch(/Demo_R|canary|private-sums|[a-f0-9]{64}/i)
    await reason.setValue('unsafe')
    await findIssue(view, 13)
    await view.get(by('issue-reset')).trigger('click')
    expect(reason.element.value).toBe('all')
    expect(issueLines(view)).toEqual([2, 4, 5, 6, 7, 8, 9, 10])
    expect(view.find(currentIssue).exists()).toBe(false)
    expect(view.get<HTMLInputElement>(by('issue-line')).element.value).toBe('')
    expect(view.get(preview).text()).toBe(summary)
    expect(view.get(by('summary')).attributes('data-matched')).toBe('1')
    expect(mock.request).not.toHaveBeenCalled()
    expect(mock.post).toHaveBeenCalledOnce()
    expect(create).not.toHaveBeenCalled()
  })

  it('retires a corrected manual conflict and excludes matching manual values from the issue counts', async () => {
    const { view, upload } = await inspect([one, two])
    view.get<HTMLDetailsElement>('details.manifest').element.open = true
    const manual = view.get<HTMLInputElement>('#delivery-file-1 .hash')
    await manual.setValue(b)
    await upload([list, 'invalid', b + '  ../canary'].join('\n'))
    mock.request.mockClear()
    await view.get(by('issue-reason')).setValue('manual_conflict')
    await findIssue(view, 1)
    expect(issueLines(view)).toEqual([1])
    await view.get(currentIssue).get(by('issue-jump')).trigger('click')
    await manual.setValue(a.toUpperCase())
    const reason = view.get<HTMLSelectElement>(by('issue-reason')).element
    expect(reason.value).toBe('all')
    expect(Array.from(reason.options, (option) => option.value).sort()).toEqual(['all', 'invalid', 'unsafe'])
    expect(issueLines(view)).toEqual([3, 4])
    expect(view.get('.tally').text()).toContain('Filled 1 · Lines skipped 2')
    expect(view.find(by('return')).exists()).toBe(false)
    expect(view.find(currentIssue).exists()).toBe(false)
    expect(view.get<HTMLInputElement>(by('issue-line')).element.value).toBe('')
    expect(view.get(by('summary')).attributes('data-ready')).toBe('2')
    expect(manual.element.value).toBe(a.toUpperCase())
    expect(mock.request).not.toHaveBeenCalled()
    expect(mock.post).not.toHaveBeenCalled()
  })

  it('reaches the last possible physical line without clipping or treating it as a file number', async () => {
    const { view, upload } = await inspect([one])
    view.get<HTMLDetailsElement>('details.manifest').element.open = true
    await upload('\n'.repeat(MANIFEST_MAX_BYTES - 1) + '!')
    mock.request.mockClear()
    await findIssue(view, MANIFEST_MAX_BYTES)
    const last = view.get(currentIssue)
    expect(last.attributes('data-line')).toBe('1048576')
    expect(last.find(by('issue-jump')).exists()).toBe(false)
    await last.trigger('keydown', { key: 'Escape' })
    const input = view.get<HTMLInputElement>(by('issue-line'))
    expect(document.activeElement).toBe(input.element)
    expect(input.element.value).toBe('')
    expect(view.find(currentIssue).exists()).toBe(false)
    expect(mock.request).not.toHaveBeenCalled()
    expect(mock.post).not.toHaveBeenCalled()
  })

  it('discards page, filter and focus targets when replacement issues reuse the same line numbers', async () => {
    const { view, upload } = await inspect([one, two])
    view.get<HTMLDetailsElement>('details.manifest').element.open = true
    const content = (name: string) => [...Array(8).fill('bad'), 'bad  ' + name, a + '  ../canary'].join('\n')
    await upload(content(one.display_name))
    mock.request.mockClear()
    await view.get(by('issue-reason')).setValue('invalid')
    await findIssue(view, 9)
    expect(issueLines(view)).toEqual([9])
    const button = view.get(currentIssue).get(by('issue-jump'))
    expect(button.attributes('data-number')).toBe('1')
    await button.trigger('click')
    await upload(content(two.display_name))
    expect(view.get<HTMLSelectElement>(by('issue-reason')).element.value).toBe('all')
    expect(view.get<HTMLInputElement>(by('issue-line')).element.value).toBe('')
    expect(view.find(by('return')).exists()).toBe(false)
    expect(view.find(currentIssue).exists()).toBe(false)
    expect(issueLines(view)).toEqual([1, 2, 3, 4, 5, 6, 7, 8])
    await findIssue(view, 9)
    expect(view.get(currentIssue).get(by('issue-jump')).attributes('data-number')).toBe('2')
    expect(mock.request).not.toHaveBeenCalled()
    expect(mock.post).not.toHaveBeenCalled()
  })

  it('never assigns the lines of an unsafe or ambiguous conflict to a file in the detail view', async () => {
    const { view, upload, start } = await inspect([
      one,
      two,
      file('copy', two.display_name),
      file('unsafe', 'private:canary.fq'),
    ])
    await upload([list, a + '  ' + two.display_name, b + '  private:canary.fq'].join('\n'))
    expect(view.find(by('issue-jump')).exists()).toBe(false)
    const source = (n: number) => view.get('#delivery-file-' + n + ' ' + by('source')).text()
    expect(source(1)).toContain('Line 1')
    for (const n of [2, 3]) {
      expect(source(n)).toContain('Check separately')
      expect(source(n)).not.toContain('Line')
    }
    expect(source(4)).not.toContain('Line')
    await start()
    await view.get(by('report')).trigger('click')
    await view.get(filter('review')).trigger('click')
    expect(visibleNumbers(view)).toEqual([2, 3, 4])
    expect(view.get(preview).get('ul').text()).not.toMatch(/Line |canary|Demo_R/)
    expect(view.get(preview).get('details').text()).toContain('Lines 2, 3')
    expect(mock.post).toHaveBeenCalledOnce()
  })

  it('keeps keyboard focus on the file when an update invalidates the return destination', async () => {
    const view = await measured()
    const live = useLive()
    await view.get(by('report')).trigger('click')
    await view.get(by('report-jump')).trigger('click')
    await flushPromises()
    const back = view.get<HTMLButtonElement>(by('return')).element
    back.focus()
    expect(document.activeElement).toBe(back)
    vi.useFakeTimers()
    live.filesTick++
    await vi.advanceTimersByTimeAsync(0)
    expect(view.find(by('return')).exists()).toBe(false)
    expect(view.find(preview).exists()).toBe(false)
    expect(document.activeElement).toBe(view.get('#delivery-file-1').element)
    expect(mock.request).not.toHaveBeenCalled()
    expect(save).not.toHaveBeenCalled()
  })

  it('never guesses a destination for ambiguous, unsafe or unmapped manifest lines', async () => {
    const { view, upload } = await inspect([
      one,
      file('other', one.display_name, { path: '/alternate/' + one.display_name }),
      file('unsafe', 'private:canary.fq'),
    ])
    mock.request.mockClear()
    const lines = [
      a + '  ' + one.display_name,
      b + '  private:canary.fq',
      b + '  ../' + one.display_name,
      b + '  Unselected.fq',
      'unknown-line',
    ]
    await upload(lines.join('\n'))
    const rows = view.findAll(by('issue'))
    expect(rows.map((row) => row.attributes('data-reason'))).toEqual([
      'ambiguous',
      'unsafe',
      'unsafe',
      'unselected',
      'invalid',
    ])
    expect(view.find(by('issue-jump')).exists()).toBe(false)
    for (const row of rows)
      expect(row.html()).not.toMatch(/Demo_R|canary|Unselected\.fq|unknown-line|[a-f0-9]{64}/i)
    expect(mock.request).not.toHaveBeenCalled()
    expect(mock.post).not.toHaveBeenCalled()
  })

  it('does not export cached digests, quick checks or a measurement blocked by conflicting entries', async () => {
    const bam = file('q', 'Local.bam', { format: 'bam' })
    const { view, upload } = await inspect([bam])
    const entry = a + '  ' + bam.display_name
    await upload(entry)
    expect(available(view)).toBe(false)
    mock.post.mockResolvedValueOnce({
      ...done('q', a),
      kind: 'quickcheck',
      params: { request: { kind: 'quickcheck', file_id: 'q', client_request_id: 'synthetic-request' } },
      result: { passed: true },
    })
    await view.get('article button').trigger('click')
    await flushPromises()
    expect(view.text()).toContain('Quick check passed')
    expect(available(view)).toBe(false)
    await upload(entry + '\n' + b + '  ' + bam.display_name)
    await view.findAll('article button')[1].trigger('click')
    await flushPromises()
    expect(mock.post.mock.calls.map(([, body]) => body.kind)).toEqual(['quickcheck', 'sha256'])
    expect(view.get(by('issue')).attributes('data-reason')).toBe('conflict')
    expect(available(view)).toBe(false)
    expect(create).not.toHaveBeenCalled()
  })

  it('allows a mismatch by itself and never rechecks or saves on preview, Escape or cancel', async () => {
    const { view, upload, start } = await inspect([one])
    await upload(b + '  ' + one.display_name)
    await start()
    expect(view.get(by('summary')).attributes('data-mismatch')).toBe('1')
    expect(available(view)).toBe(true)
    mock.request.mockClear()
    await view.get(by('report')).trigger('click')
    expect(view.get(preview).html()).not.toMatch(/Demo_R1|synthetic\/private|private-sums|job-a/)
    expect(view.get(preview).html()).not.toContain(a)
    expect(view.get(preview).html()).not.toContain(b)
    await view.get(by('report-confirm')).trigger('keydown', { key: 'Escape' })
    expect(view.find(preview).exists()).toBe(false)
    await view.get(by('report')).trigger('click')
    await view.get(by('report-cancel')).trigger('click')
    expect(view.find(preview).exists()).toBe(false)
    expect(mock.request).not.toHaveBeenCalled()
    expect(mock.post).toHaveBeenCalledOnce()
    expect(create).not.toHaveBeenCalled()
    expect(save).not.toHaveBeenCalled()
  })

  it('suspends an exportable review while the batch confirmation is open', async () => {
    const { view, upload } = await inspect([one, { ...two, sha256: b }])
    await upload(list)
    await view.get('article button').trigger('click')
    await flushPromises()
    expect(available(view)).toBe(true)
    await view.get(by('review')).trigger('click')
    expect(available(view)).toBe(false)
    await view.get(by('confirm')).trigger('keydown', { key: 'Escape' })
    expect(available(view)).toBe(true)
    expect(mock.post).toHaveBeenCalledOnce()
  })

  it('rechecks measured matches and mismatches in sequence and downloads once after confirmation', async () => {
    const { view, upload, start } = await inspect([one, { ...two, sha256: b }, file('c', 'Other.fq')])
    await upload(list.replace(b, a))
    await start()
    expect(view.get(by('summary')).attributes()).toMatchObject({ 'data-matched': '1', 'data-mismatch': '1' })
    mock.post.mockClear()
    mock.request.mockClear()
    const finish = holdRegistration()
    await view.get(by('report')).trigger('click')
    expect(mock.request).not.toHaveBeenCalled()
    const confirm = view.get(by('report-confirm'))
    await Promise.all([confirm.trigger('click'), confirm.trigger('click')])
    await flushPromises()
    expect(mock.request).toHaveBeenCalledOnce()
    expect(create).not.toHaveBeenCalled()
    vi.useFakeTimers()
    finish()
    await vi.advanceTimersByTimeAsync(0)
    expect(mock.request.mock.calls.map(([method, url]) => [method, url])).toEqual([
      ['GET', '/api/v1/files/a'],
      ['GET', '/api/v1/files/b'],
    ])
    expect(mock.post).not.toHaveBeenCalled()
    expect(create).toHaveBeenCalledOnce()
    expect(save.mock.calls).toEqual([['GenomeDock-Delivery.html', 'blob:delivery']])
    expect(view.find(preview).exists()).toBe(false)
    await vi.advanceTimersByTimeAsync(1100)
    expect(revoke).toHaveBeenCalledWith('blob:delivery')
  })

  it.each(['mtime', 'sha256', 'missing hash', 'wrong file', 'unreadable'])(
    'marks only the invalid row stale and withholds the entire report on %s',
    async (change) => {
      const view = await measured()
      mock.request.mockResolvedValueOnce({ file: one })
      if (change === 'unreadable') mock.request.mockRejectedValueOnce(new Error('private error'))
      else {
        const changed = { ...two, sha256: b } as Partial<FileRecord>
        if (change === 'mtime') changed.mtime = '2026-02-01T00:00:00Z'
        if (change === 'sha256') changed.sha256 = a
        if (change === 'missing hash') delete changed.sha256
        if (change === 'wrong file') changed.id = one.id
        mock.request.mockResolvedValueOnce({ file: changed })
      }
      await view.get(by('report')).trigger('click')
      await view.get(by('report-confirm')).trigger('click')
      await flushPromises()
      expect(mock.request).toHaveBeenCalledTimes(2)
      expect(mock.post).not.toHaveBeenCalled()
      expect(view.get(by('summary')).attributes('data-matched')).toBe('1')
      expect(view.findAll(by('stale'))).toHaveLength(1)
      expect(view.get('#delivery-file-2').find(by('stale')).exists()).toBe(true)
      expect(view.get(by('report-stopped')).text()).toContain('Could not verify')
      expect(view.find(by('state')).exists()).toBe(false)
      expect(view.html()).not.toContain('private error')
      expect(create).not.toHaveBeenCalled()
      expect(save).not.toHaveBeenCalled()
    },
  )

  it('keeps a focused explanation even when the only measured registration times out', async () => {
    const { view, upload, start } = await inspect([one])
    await upload(a + '  ' + one.display_name)
    await start()
    await view.get(by('report')).trigger('click')
    await flushPromises()
    vi.useFakeTimers()
    const finish = holdRegistration()
    await view.get(by('report-confirm')).trigger('click')
    const signal = mock.request.mock.calls[mock.request.mock.calls.length - 1][3] as AbortSignal
    await vi.advanceTimersByTimeAsync(15001)
    expect(signal.aborted).toBe(true)
    finish()
    await vi.advanceTimersByTimeAsync(0)
    const note = view.get(by('report-stopped'))
    expect(note.text()).toContain('Export stopped')
    expect(document.activeElement).toBe(note.element)
    expect(available(view)).toBe(false)
    expect(view.get(by('summary')).attributes('data-matched')).toBe('0')
    expect(save).not.toHaveBeenCalled()
  })

  it('does not steal focus or a comparison return link when a slow export finishes', async () => {
    const view = await measured()
    view.get<HTMLDetailsElement>('details.manifest').element.open = true
    await view.get(by('compare-start')).trigger('click')
    await view.get(by('report')).trigger('click')
    await flushPromises()
    const finish = holdRegistration()
    await view.get(by('report-confirm')).trigger('click')
    const jump = view.get<HTMLButtonElement>(by('compare-jump'))
    expect(jump.attributes('data-number')).toBe('3')
    await jump.trigger('click')
    await flushPromises()
    const card = view.get('#delivery-file-3')
    expect(document.activeElement).toBe(card.element)
    finish()
    await flushPromises()
    expect(save).toHaveBeenCalledOnce()
    expect(document.activeElement).toBe(card.element)
    await card.get(by('return')).trigger('click')
    await flushPromises()
    expect(document.activeElement).toBe(jump.element)
    expect(mock.request).toHaveBeenCalledTimes(2)
    expect(mock.post).not.toHaveBeenCalled()
  })

  it('retains keyboard cancellation during a slow GET and restores focus without invalidating results', async () => {
    const view = await measured()
    const finish = holdRegistration()
    await view.get(by('report')).trigger('click')
    const confirm = view.get<HTMLButtonElement>(by('report-confirm'))
    confirm.element.focus()
    await confirm.trigger('click')
    expect(document.activeElement).toBe(view.get(by('report-cancel')).element)
    document.activeElement!.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }))
    await flushPromises()
    expect(mock.request.mock.calls[0][3].aborted).toBe(true)
    expect(document.activeElement).toBe(view.get(by('report')).element)
    finish()
    await flushPromises()
    expect(view.find(by('report-stopped')).exists()).toBe(false)
    expect(view.get(by('summary')).attributes('data-matched')).toBe('2')
    expect(save).not.toHaveBeenCalled()
  })

  it('does not invalidate a matching hash for a separate quick check change', async () => {
    const bam = file('a', 'Local.bam', { format: 'bam' })
    const { view, upload, start } = await inspect([bam])
    await upload(a + '  ' + bam.display_name)
    mock.post.mockResolvedValueOnce({
      ...done('a', a),
      kind: 'quickcheck',
      params: { request: { kind: 'quickcheck', file_id: 'a', client_request_id: 'synthetic-request' } },
      result: { passed: true },
    })
    await view.get('article button').trigger('click')
    await flushPromises()
    expect(view.text()).toContain('Quick check passed')
    await start()
    mock.request.mockResolvedValueOnce({ file: { ...bam, quickcheck_status: 'failed' } })
    await view.get(by('report')).trigger('click')
    expect(view.get(preview).text()).not.toContain('Quick check passed')
    await view.get(by('report-confirm')).trigger('click')
    await flushPromises()
    expect(save).toHaveBeenCalledOnce()
    expect(view.get(by('summary')).attributes('data-matched')).toBe('1')
  })

  it('previews rejected lines without names and keeps measurements after a blocked browser download', async () => {
    const { view, upload, start } = await inspect([one])
    await upload(a + '  ' + one.display_name + '\n\n' + b + '  ../private-canary')
    await start()
    await view.get(by('report')).trigger('click')
    const details = view.get(preview).get('details')
    expect(details.text()).toContain('Lines 3')
    expect(details.html()).not.toContain('private-canary')
    create.mockImplementationOnce(() => {
      throw new Error('private browser error')
    })
    await view.get(by('report-confirm')).trigger('click')
    await flushPromises()
    expect(view.text()).toContain('Could not start')
    expect(view.text()).not.toContain('private browser error')
    expect(available(view)).toBe(true)
    expect(save).not.toHaveBeenCalled()
  })

  it.each(['cancel', 'manifest', 'selection', 'offline', 'files changed', 'unmount'])(
    'discards a late registration after %s without fetching another file',
    async (cause) => {
      const view = await measured()
      const live = useLive()
      const finish = holdRegistration()
      await view.get(by('report')).trigger('click')
      await view.get(by('report-confirm')).trigger('click')
      await flushPromises()
      expect(mock.request).toHaveBeenCalledOnce()
      vi.useFakeTimers()
      if (cause === 'cancel') await view.get(by('report-cancel')).trigger('click')
      if (cause === 'manifest') await view.get(by('manifest-clear')).trigger('click')
      if (cause === 'selection') await view.get('.choice input').setValue(false)
      if (cause === 'offline') live.connected = false
      if (cause === 'files changed') live.filesTick++
      if (cause === 'unmount') view.unmount()
      await vi.advanceTimersByTimeAsync(0)
      if (cause !== 'unmount') expect(view.find(preview).exists()).toBe(false)
      if (cause === 'files changed' || cause === 'offline') expect(available(view)).toBe(false)
      finish()
      await vi.advanceTimersByTimeAsync(0)
      expect(mock.request).toHaveBeenCalledOnce()
      expect(mock.post).not.toHaveBeenCalled()
      expect(create).not.toHaveBeenCalled()
      expect(save).not.toHaveBeenCalled()
    },
  )
})
