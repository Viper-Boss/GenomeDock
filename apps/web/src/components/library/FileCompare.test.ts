// SPDX-License-Identifier: AGPL-3.0-only
import { createPinia } from 'pinia'
import { h, nextTick } from 'vue'
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import type { FileDetail, FileRecord, FileReferenceMatch, VersionEvidence } from '../../api/types'
import { i18n } from '../../i18n'
import { useApp } from '../../stores/app'
import { useLive } from '../../stores/live'
import FileCompare from './FileCompare.vue'
import { compareFiles, comparisonRows } from './fileCompare'

const mock = vi.hoisted(() => ({ request: vi.fn() }))
vi.mock('../../api/client', () => ({ request: mock.request, api: {} }))
const original = i18n.global.locale.value
enableAutoUnmount(afterEach)
beforeEach(() => {
  i18n.global.locale.value = 'en'
  vi.resetAllMocks()
})
afterEach(() => {
  vi.useRealTimers()
  i18n.global.locale.value = original
})

const hash = 'AB'.repeat(32)
const file = (id: string, fields: Partial<FileRecord> = {}) => ({
  id, format: 'fastq', display_name: 'same.fastq', exists: true, byte_size: 1024, mtime: '2026-12-01T00:00:00Z',
  path: '/private-folder/' + id, path_redacted: 'redacted-location', sha256: hash,
  quickcheck_status: 'not_run', header: { read_groups: [{ sample: 'sample-identifier' }] },
  ...fields,
}) as FileRecord
const detail = (id: string, fields: Partial<FileRecord> = {}, extra: Partial<FileDetail> = {}) =>
  ({ file: file(id, fields), matches: [], versions: [], index_candidates: [], ...extra } as FileDetail)
const exact: VersionEvidence = {
  release: 'GRCh38 · Broad assembly38 v0', source: 'dictionary-source', exact: true,
  matched: 10, total: 10, unknown: 0, conflicts: 0,
}
const match = (file_id: string, reference_id: string, verified: boolean) => ({
  file_id, reference_id, reference_name: 'hidden-reference',
  report: {
    status: 'exact', md5_verified: verified, matched_md5: verified ? 10 : 0,
    total: 10, missing: 0, conflicts: 0,
  },
}) as FileReferenceMatch

function start(ids: [string, string] = ['alpha', 'beta'], authenticated = true) {
  const pinia = createPinia()
  const app = useApp(pinia)
  app.auth = { mode: 'server', setup_required: false, authenticated }
  const live = useLive(pinia)
  const view = mount(FileCompare, {
    attachTo: document.body,
    props: { ids },
    global: { plugins: [pinia, i18n] },
    slots: {
      actions: ({ files }: { files: FileRecord[] }) =>
        h('span', { 'data-test': 'slot' }, files.map((f) => f.id).join('/')),
    },
  })
  const outcome = () => view.get('[data-test=compare-outcome]').attributes('data-status')
  return { app, live, view, outcome }
}

it.each([
  ['matching case-insensitive digests', { sha256: hash.toLowerCase() }, 'match'],
  ['different', { sha256: '2'.repeat(64) }, 'different'],
  ['missing', { sha256: null }, 'unknown'],
  ['truncated', { sha256: 'f'.repeat(63) }, 'unknown'],
  ['malformed', { sha256: 'x'.repeat(64) }, 'unknown'],
  ['different size', { byte_size: 1025, sha256: null }, 'different'],
  ['conflicting evidence', { byte_size: 1025 }, 'inconsistent'],
] as const)('distinguishes %s based on complete hashes and byte counts', (_, fields, outcome) => {
  const pair = compareFiles(detail('a'), detail('b', fields))
  expect(pair?.status).toBe(outcome)
  expect(JSON.stringify(pair)).not.toContain(hash)
  expect(JSON.stringify(pair)).not.toContain('private-folder')
})

it('does not infer reference evidence from linkage alone, a name, a partial match or an untrusted source', () => {
  const alignment = {
    format: 'bam', reference_id: 'ref', declared_depth: 30, computed_depth: 0,
    build_guess: { build: 'GRCh38', naming: null, components: [] },
  }
  const a = detail('a', alignment, {
    matches: [match('a', 'ref', true)], versions: [exact], index_candidates: ['/private/same.bai'],
  })
  const b = detail('b', { ...alignment, computed_depth: null }, {
    matches: [match('other', 'ref', true), match('b', 'ref', false)],
    versions: [{ ...exact, matched: 9, unknown: 1 }],
  })
  const rows = comparisonRows(compareFiles(a,b)!, true)
  const row = (key: string) => rows.find((item) => item.key === key)!
  expect(row('dictionary').relation).toBe('unknown')
  expect(row('dictionary').cells.map((c) => c.text)).toEqual([exact.release, 'Unconfirmed'])
  expect(row('reference').relation).toBe('unknown')
  expect(row('reference').cells[1].text).toContain('M5 unconfirmed')
  expect(row('declared').relation).toBe('same')
  expect(row('measured').relation).toBe('unknown')
  expect(row('measured').cells.map((c) => c.text)).toEqual(['0×', 'No result'])
  expect(row('index').relation).toBe('different')
  expect(row('check').relation).toBe('unknown')
  expect(JSON.stringify(rows)).not.toMatch(/hidden-reference|dictionary-source|private|\.bai/)
})

it('keeps numeric depth comparisons scoped to the same known coverage and sequence dictionary', () => {
  const bam = (id: string, depth: number, scope: string, length = 500) =>
    detail(id, {
      format: 'bam', computed_depth: depth, reference_id: id,
      stats_json: { coverage: { data: { scope, total_length: length } } },
    }, { versions: [exact], matches: [match(id, id, true)] })
  const a = bam('a', 2, 'all')
  const row = (b: FileDetail, key = 'measured') =>
    comparisonRows(compareFiles(a,b)!, true).find((r) => r.key === key)!
  expect(row(bam('b', 2, 'all')).relation).toBe('same')
  expect(row(bam('b', 4, 'all')).relation).toBe('different')
  expect(row(bam('b', 4.445678, 'all')).cells[1].text).toBe('4.446×')
  expect(row(bam('b', 2.00001, 'all')).cells[1].text).toBe('2.00001×')
  expect(row(bam('b', 2, 'primary_chromosomes')).relation).toBe('unknown')
  expect(row(bam('b', 2, 'all', 499)).relation).toBe('unknown')
  expect(row(bam('b', 2, 'all'), 'reference').relation).toBe('different')
  expect(row(bam('b', 2, 'all'), 'dictionary').relation).toBe('same')
})

it('distinguishes BGZF and ordinary gzip without suggesting an index for ordinary gzip', () => {
  const a = detail('a', { format: 'vcf_gz', bgzf: true, index_path: 'hidden.tbi' })
  const b = detail('b', { format: 'vcf_gz', bgzf: false }, { index_candidates: ['hidden.tbi'] })
  const rows = comparisonRows(compareFiles(a, b)!, true)
  expect(rows.find((row) => row.key === 'compression')?.relation).toBe('different')
  expect(rows.find((row) => row.key === 'index')?.cells.map((c) => c.text)).toEqual(['Detected', 'Not applicable'])
})

it('hides unsafe display names and excludes incomplete registration evidence', () => {
  for (const display_name of ['C:\\test.bam', '../other.bam', 'hello\u202etest', hash + '.bam']) {
    expect(compareFiles(detail('a', { display_name }), detail('b'))?.sides[0].name).toBe('')
  }
  for (const fields of [{ mtime: null }, { mtime: 'bad' }, { byte_size: -1 }, { byte_size: 2 ** 54 }]) {
    expect(compareFiles(detail('a', fields), detail('b'))).toBeNull()
  }
})

it('only requests both selected records, switches languages locally and reports details by ID', async () => {
  mock.request.mockResolvedValueOnce(detail('alpha')).mockResolvedValueOnce(detail('beta'))
  const { view, outcome } = start()
  await flushPromises()
  expect(outcome()).toBe('match')
  expect(mock.request.mock.calls.map((args) => args.slice(0, 3))).toEqual([
    ['GET', '/api/v1/files/alpha', undefined], ['GET', '/api/v1/files/beta', undefined],
  ])
  expect(view.get('[data-test=slot]').text()).toBe('alpha/beta')
  expect(view.html()).not.toContain(hash)
  expect(view.html()).not.toMatch(/private-folder|redacted-location|sample-identifier/)
  await view.get('[data-test=compare-differences]').trigger('click')
  expect(view.find('[data-test=compare-row-size]').exists()).toBe(false)
  expect(view.find('[data-test=compare-no-differences]').exists()).toBe(true)
  i18n.global.locale.value = 'zh-CN'
  await nextTick()
  expect(view.get('[data-test=compare-outcome]').text()).toContain('文件大小一致')
  await view.get('[data-test=compare-inspect-b]').trigger('click')
  expect(view.emitted('inspect')).toEqual([['beta']])
  await view.get('[data-test=compare-close]').trigger('click')
  expect(view.emitted('close')).toHaveLength(1)
  expect(mock.request).toHaveBeenCalledTimes(2)
})

it('shows equal rounded sizes with their exact byte counts, preserving extension warnings in the filter', async () => {
  mock.request.mockResolvedValueOnce(detail('alpha')).mockResolvedValueOnce(
    detail('beta', { byte_size: 1025, extension_mismatch: true, sha256: null }),
  )
  const { view, outcome } = start()
  await flushPromises()
  expect(outcome()).toBe('different')
  await view.get('[data-test=compare-differences]').trigger('click')
  const size = view.get('[data-test=compare-row-size]')
  expect(size.attributes('data-comparison')).toBe('different')
  expect(size.text()).toContain('1,024 B')
  expect(size.text()).toContain('1,025 B')
  expect(view.get('[data-test=compare-row-extension]').text()).toContain('Mismatch')
  expect(view.find('[data-test=compare-row-digest]').exists()).toBe(false)
})

it('never treats one missing digest as a content match, including for two files with the same name', async () => {
  mock.request.mockResolvedValueOnce(detail('alpha')).mockResolvedValueOnce(detail('beta', { sha256: null }))
  const { view, outcome } = start()
  await flushPromises()
  expect(outcome()).toBe('unknown')
  expect(view.get('[data-test=compare-row-size]').attributes('data-comparison')).toBe('same')
  expect(view.get('[data-test=compare-row-digest]').attributes('data-comparison')).toBe('unknown')
  await view.get('[data-test=compare-differences]').trigger('click')
  expect(view.get('[data-test=compare-no-differences]').text()).toContain('Unknown')
})

it('rejects expired records, unexpected response IDs, unauthorized reads and stale errors without a partial result', async () => {
  mock.request.mockResolvedValueOnce(detail('alpha')).mockResolvedValueOnce(detail('beta', { exists: false }))
    .mockResolvedValueOnce(detail('beta')).mockResolvedValueOnce(detail('alpha'))
    .mockRejectedValueOnce(new Error('private-path')).mockResolvedValueOnce(detail('beta'))
    .mockResolvedValueOnce(detail('alpha')).mockResolvedValueOnce(detail('beta'))
  const { view, outcome } = start()
  await flushPromises()
  expect(outcome()).toBe('unavailable')
  for (const status of ['error', 'error', 'match']) {
    expect(view.find('table').exists()).toBe(false)
    expect(view.find('[data-test=slot]').exists()).toBe(false)
    expect(view.html()).not.toMatch(/private-path|same\.fastq/)
    await view.get('[data-test=compare-refresh]').trigger('click')
    await flushPromises()
    expect(outcome()).toBe(status)
  }
})

it('ignores older responses after changing selection, aborts on unmount and rejects invalid IDs before sending', async () => {
  let finish!: (d: FileDetail) => void
  const waiting = new Promise<FileDetail>((resolve) => { finish = resolve })
  mock.request.mockResolvedValueOnce(detail('alpha')).mockReturnValueOnce(waiting)
    .mockResolvedValueOnce(detail('new')).mockResolvedValueOnce(detail('beta', { sha256: null }))
    .mockReturnValue(new Promise(() => {}))
  const { view, outcome } = start()
  const previous = mock.request.mock.calls[0][3]
  await view.setProps({ ids: ['new', 'beta'] })
  expect(previous.aborted).toBe(true)
  await flushPromises()
  expect(outcome()).toBe('unknown')
  finish(detail('beta'))
  await flushPromises()
  expect(outcome()).toBe('unknown')
  for (const invalid of ['beta', '..', 'constructor', 'file/a', 'name?secret', '']) {
    await view.setProps({ ids: [invalid, 'beta'] })
    await flushPromises()
    expect(outcome()).toBe('error')
  }
  expect(mock.request).toHaveBeenCalledTimes(4)
  await view.setProps({ ids: ['new', 'gamma'] })
  const current = mock.request.mock.calls[4][3]
  expect(current.aborted).toBe(false)
  view.unmount()
  expect(current.aborted).toBe(true)
})

it('drops snapshots on file or reference changes, loss of connection and sign-out', async () => {
  vi.useFakeTimers()
  mock.request.mockImplementation(async (_method: string, path: string) => detail(path.split('/').pop()!))
  const { app, live, view, outcome } = start()
  await flushPromises()
  expect(outcome()).toBe('match')
  const filter = view.get<HTMLButtonElement>('[data-test=compare-differences]')
  filter.element.focus()
  expect(document.activeElement).toBe(filter.element)
  live.filesTick++
  live.refsTick++
  await nextTick()
  expect(outcome()).toBe('loading')
  expect(document.activeElement).toBe(view.get('header').element)
  expect(view.find('[data-test=slot]').exists()).toBe(false)
  await vi.advanceTimersByTimeAsync(150)
  expect(outcome()).toBe('match')
  expect(mock.request).toHaveBeenCalledTimes(4)
  live.connected = false
  await nextTick()
  expect(outcome()).toBe('offline')
  expect(view.find('[data-test=slot]').exists()).toBe(false)
  live.connected = true
  await vi.advanceTimersByTimeAsync(150)
  expect(outcome()).toBe('match')
  app.auth = null
  await nextTick()
  expect(outcome()).toBe('offline')
  expect(view.html()).not.toContain('same.fastq')
  await vi.advanceTimersByTimeAsync(500)
  expect(mock.request).toHaveBeenCalledTimes(6)
})

it('keeps a failed recheck disputed even after the service returns the same old checksums', async () => {
  vi.useFakeTimers()
  mock.request.mockImplementation(async (_: string, path: string) => detail(path.split('/').pop()!))
  const { live, view, outcome } = start()
  await flushPromises()
  expect(outcome()).toBe('match')
  await view.setProps({ disputed: true })
  const checkWarning = () => {
    expect(outcome()).toBe('disputed')
    expect(view.get('[data-test=compare-outcome]').text()).toContain('Do not rely on earlier checksums')
    expect(view.get('[data-test=compare-row-digest]').attributes('data-comparison')).toBe('unknown')
    expect(view.get('[data-test=compare-row-digest]').text()).toContain('Needs recheck')
    expect(view.find('[data-test=slot]').exists()).toBe(true)
    expect(view.text()).not.toContain('Recorded SHA-256 and file size match')
  }
  checkWarning()
  await view.get('[data-test=compare-refresh]').trigger('click')
  await flushPromises()
  checkWarning()
  live.filesTick++
  await vi.advanceTimersByTimeAsync(150)
  checkWarning()
  i18n.global.locale.value = 'zh-CN'
  await nextTick()
  expect(view.text()).toContain('勿依赖旧摘要')
  await view.setProps({ disputed: false })
  expect(outcome()).toBe('match')
  expect(view.get('[data-test=compare-row-digest]').attributes('data-comparison')).toBe('same')
})

it.each(['alpha', 'beta'])('keeps a server-reported conflict on %s across reopen until verified again', async (id) => {
  let conflict = true
  mock.request.mockImplementation(async (_: string, path: string) => {
    const selected = path.split('/').pop()!
    return detail(selected, {}, { checksum_conflict: selected === id && conflict })
  })
  const first = start()
  await flushPromises()
  expect(first.outcome()).toBe('disputed')
  first.view.unmount()
  const { view, outcome } = start()
  await view.setProps({ disputed: false })
  await flushPromises()
  expect(outcome()).toBe('disputed')
  expect(view.get('[data-test=compare-row-digest]').attributes('data-comparison')).toBe('unknown')
  expect(view.get('[data-test=compare-row-digest]').text()).toContain('Needs recheck')
  expect(view.find('[data-test=slot]').exists()).toBe(true)
  conflict = false
  await view.get('[data-test=compare-refresh]').trigger('click')
  await flushPromises()
  expect(outcome()).toBe('match')
})

it('expires the pair without polling and allows a user to refresh explicitly', async () => {
  vi.useFakeTimers()
  mock.request.mockImplementation(async (_method: string, path: string) => detail(path.split('/').pop()!))
  const { outcome, view } = start()
  await flushPromises()
  expect(outcome()).toBe('match')
  await vi.advanceTimersByTimeAsync(300000)
  expect(outcome()).toBe('expired')
  expect(view.find('[data-test=slot]').exists()).toBe(false)
  expect(view.html()).not.toContain('same.fastq')
  expect(mock.request).toHaveBeenCalledTimes(2)
  await view.get('[data-test=compare-refresh]').trigger('click')
  await flushPromises()
  expect(outcome()).toBe('match')
  expect(mock.request).toHaveBeenCalledTimes(4)
})

it('does not start while signed out and times out stalled requests without trusting late data', async () => {
  vi.useFakeTimers()
  mock.request.mockReturnValue(new Promise(() => {}))
  const { app, view, outcome } = start(['alpha', 'beta'], false)
  expect(mock.request).not.toHaveBeenCalled()
  app.auth!.authenticated = true
  await vi.advanceTimersByTimeAsync(15500)
  expect(outcome()).toBe('error')
  expect(mock.request).toHaveBeenCalledTimes(2)
  expect(mock.request.mock.calls[0][3].aborted).toBe(true)
  expect(view.find('[data-test=slot]').exists()).toBe(false)
})
