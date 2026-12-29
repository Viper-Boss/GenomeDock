// SPDX-License-Identifier: AGPL-3.0-only
import { beforeEach, expect, it, vi } from 'vitest'
import { mount, flushPromises } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import { api, request } from '../../api/client'
import CoverageGaps from './CoverageGaps.vue'
import { bounds, consistent, coverageBed, safeContig, strip, type Scan } from './coverageGaps'

vi.mock('../../api/client', () => ({ api: { post: vi.fn() }, request: vi.fn() }))
beforeEach(() => vi.resetAllMocks())
const data: Scan = {
  chrom: 'chr2',
  start: 1,
  end: 6,
  threshold: 10,
  length: 6,
  depths: [8, 0, 10, 35, 10, 2],
  max_depth: 35,
  min_depth: 0,
  mean_depth: 65 / 6,
  low_bases: 3,
  zero_bases: 1,
  gap_count: 2,
  longest_gap: 2,
  gaps: [
    { start: 1, end: 2, min_depth: 0, mean_depth: 4, length: 2, zero_bases: 1 },
    { start: 6, end: 6, min_depth: 2, mean_depth: 2, length: 1, zero_bases: 0 },
  ],
}
it('accepts inclusive integer bounds and enforces limits on sequence, span and depth', () => {
  expect(bounds('1', '20000', '1000', 20000)).toBeDefined()
  expect(bounds('42', '42', '1', 42)).toBeDefined()
  for (const [a, b, t] of [
    ['1', '20001', '10'],
    ['8', '7', '10'],
    ['1', '1', '0'],
    ['1', '1', '1001'],
    ['1', '1', '3e2'],
    ['0', '1', '10'],
    ['40000', '40001', '10'],
  ]) {
    expect(bounds(a, b, t, 40000)).toBeUndefined()
  }
  expect(bounds('4294967296', '4294967296', '1', 5e9)).toBeUndefined()
  expect(safeContig('GL-0001.2_3')).toBe(true)
  for (const c of ['ALL', '-a', 'chr2:10', 'chr2/path', '*', '1'.repeat(101)])
    expect(safeContig(c)).toBe(false)
})
it('rejects incomplete or mismatched output instead of inferring zero-depth sites', () => {
  expect(consistent(data, data)).toBe(true)
  for (const bad of [
    { chrom: 'chr1' },
    { threshold: 11 },
    { length: 5 },
    { max_depth: 34 },
    { min_depth: 1 },
    { mean_depth: 10.83 },
    { mean_depth: NaN },
    { mean_depth: Infinity },
    { gaps: [{ ...data.gaps[0], mean_depth: 0 }, data.gaps[1]] },
    { gaps: [data.gaps[0], { ...data.gaps[1], mean_depth: NaN }] },
    { depths: [] },
    { depths: [8, -1, 10, 35, 10, 2] },
    { depths: [8, 0, 10, 35, 10, 2.4] },
    { depths: [8, 0, 9, 35, 10, 2] },
    { gaps: [data.gaps[0], data.gaps[0]] },
    { gap_count: 0 },
    { low_bases: 1 },
    { zero_bases: 3 },
    { longest_gap: 3 },
  ]) {
    expect(consistent({ ...data, ...bad }, data)).toBe(false)
  }
})
it('allows true empty and all-zero intervals', () => {
  const single = {
    ...data,
    start: 6,
    length: 1,
    depths: [10],
    min_depth: 10,
    max_depth: 10,
    mean_depth: 10,
    gaps: [],
    gap_count: 0,
    low_bases: 0,
    zero_bases: 0,
    longest_gap: 0,
  }
  expect(consistent(single, single)).toBe(true)
  expect(coverageBed(single, false)).toBeUndefined()
  const zero = {
    ...single,
    depths: [0],
    min_depth: 0,
    max_depth: 0,
    mean_depth: 0,
    gaps: [{ start: 6, end: 6, length: 1, min_depth: 0, mean_depth: 0, zero_bases: 1 }],
    low_bases: 1,
    zero_bases: 1,
    longest_gap: 1,
    gap_count: 1,
  }
  expect(consistent(zero, zero)).toBe(true)
})
it('emits BED3 with exact half-open coordinates and no arbitrary names or metadata', () => {
  expect(coverageBed(data, false)).toBe('chr2\t0\t2\nchr2\t5\t6\n')
  expect(coverageBed(data, true)).toBe('chr2\t0\t2\n')
  for (const chrom of ['chr2\nchr3', 'chr2\t999', '../sample', 'C:\\sample', '*'])
    expect(coverageBed({ ...data, chrom }, false)).toBeUndefined()
  expect(coverageBed({ ...data, max_depth: 100 }, false)).toBeUndefined()
})
it('includes every matching page and uses whole runs, including positions above zero', () => {
  const gaps = Array.from({ length: 12 }, (_, i) => ({ ...data.gaps[0], start: 1 + 3 * i, end: 2 + 3 * i }))
  const multi = {
    ...data,
    end: 36,
    length: 36,
    depths: gaps.flatMap(() => [8, 0, 10]),
    max_depth: 10,
    mean_depth: 6,
    gaps,
    gap_count: 12,
    zero_bases: 12,
    low_bases: 24,
  }
  const lines = coverageBed(multi, true)?.trim().split('\n')
  expect(lines).toHaveLength(12)
  expect(lines?.[11]).toBe('chr2\t33\t35')
})
it('retains a single zero in a high-depth 20kb interval, including the final base', () => {
  const depths = Array(20000).fill(100)
  depths[19999] = 0
  const bars = strip({ ...data, start: 200, depths }, 200, 20199)
  expect(bars[bars.length - 1]).toMatchObject({ min: 0, at: 20199, to: 20199 })
  expect(bars.reduce((n, b) => n + b.to - b.from + 1, 0)).toBe(20000)
  expect(strip(data, 6, 6)).toEqual([{ from: 6, to: 6, min: 2, at: 6 }])
})

const catalog = {
  files: ['f', 'g'].map((id) => ({
    id,
    display_name: 'synthetic.bam',
    byte_size: 123,
    created_at: '2026-01-01T00:00:00Z',
    reference_id: null,
  })),
  references: ['ref', 'another'].map((id) => ({ id, name: 'R', created_at: '2026-01-01T00:00:00Z' })),
}
const one = { sample_scope: 'single', sequences: [{ name: 'chr2', length: 6 }] }
async function mountPanel() {
  const wrapper = mount(CoverageGaps, {
    global: { plugins: [createI18n({ legacy: false, locale: 'en' })], stubs: { RouterLink: true } },
  })
  await flushPromises()
  return wrapper
}
async function setup() {
  vi.mocked(request).mockResolvedValueOnce(catalog).mockResolvedValueOnce(one)
  const wrapper = await mountPanel()
  const [align, ref, chr] = wrapper.findAll('select')
  await align.setValue('f')
  await flushPromises()
  await ref.setValue('ref')
  await chr.setValue('chr2')
  expect(api.post).not.toHaveBeenCalled()
  await wrapper.get('form').trigger('submit')
  await flushPromises()
  return wrapper
}
it('loads only the selected contigs, distinguishes namesakes and blocks known multi-sample data', async () => {
  vi.mocked(request)
    .mockResolvedValueOnce(catalog)
    .mockResolvedValueOnce({ ...one, sample_scope: 'multiple' })
  const wrapper = await mountPanel()
  expect(request).toHaveBeenCalledTimes(1)
  expect(request).toHaveBeenCalledWith(
    'GET',
    '/api/v1/genome/coverage-options',
    undefined,
    expect.any(AbortSignal),
  )
  const [align, ref, chr] = wrapper.findAll('select')
  for (const menu of [align, ref]) {
    const choices = menu.findAll('option')
    expect(choices[1].text()).not.toEqual(choices[2].text())
  }
  await align.setValue('g')
  await flushPromises()
  expect(request).toHaveBeenCalledWith(
    'GET',
    '/api/v1/files/g/coverage-contigs',
    undefined,
    expect.any(AbortSignal),
  )
  expect(wrapper.text()).toContain('Multiple sample labels')
  expect(chr.text()).not.toContain('chr2')
  expect(wrapper.get('[type=submit]').attributes('disabled')).toBeDefined()
  await wrapper.get('form').trigger('submit')
  expect(api.post).not.toHaveBeenCalled()
  wrapper.unmount()
})
it('rejects a late contig response and discloses unknown scope in the panel and BED confirmation', async () => {
  let finish!: (value: typeof one) => void
  vi.mocked(request)
    .mockResolvedValueOnce(catalog)
    .mockReturnValueOnce(
      new Promise((resolve) => {
        finish = resolve
      }),
    )
    .mockResolvedValueOnce({ ...one, sample_scope: 'unknown' })
    .mockRejectedValueOnce(new Error('private-file-name'))
  vi.mocked(api.post).mockResolvedValueOnce(data)
  const wrapper = await mountPanel()
  const [align, ref, chr] = wrapper.findAll('select')
  await align.setValue('f')
  const signal = vi.mocked(request).mock.calls[1][3]
  await align.setValue('g')
  expect(signal?.aborted).toBe(true)
  finish({ ...one, sample_scope: 'multiple' })
  await flushPromises()
  expect(wrapper.text()).toContain('may combine multiple samples')
  await ref.setValue('ref')
  await chr.setValue('chr2')
  await wrapper.get('form').trigger('submit')
  await flushPromises()
  await wrapper.get('#bed-export').trigger('click')
  expect(wrapper.get('#bed-warning').text()).toContain('may combine multiple samples')
  await align.setValue('f')
  await flushPromises()
  expect(wrapper.find('#bed-confirm').exists()).toBe(false)
  expect(wrapper.find('.chart').exists()).toBe(false)
  expect(wrapper.text()).not.toContain('private-file-name')
  expect(wrapper.text()).toContain('Cannot read the alignment')
  wrapper.unmount()
})
it('reads on request, zooms and inspects exact positions locally, clears after input edits', async () => {
  vi.mocked(api.post).mockResolvedValueOnce(data)
  const wrapper = await setup()
  expect(api.post).toHaveBeenCalledWith(
    '/api/v1/files/f/coverage-gaps',
    { reference_id: 'ref', chrom: 'chr2', start: 1, end: 6, threshold: 10 },
    expect.any(AbortSignal),
  )
  expect(wrapper.findAll('.run')).toHaveLength(2)
  await wrapper.get('.run').trigger('click')
  expect(wrapper.findAll('.plot button')).toHaveLength(2)
  expect(wrapper.get('.cursor').text()).toContain('chr2:2 · 0×')
  await wrapper.get('input[type=range]').setValue(1)
  expect(wrapper.get('.cursor').text()).toContain('chr2:1 · 8×')
  await wrapper.get('input[type=checkbox]').setValue(true)
  expect(wrapper.findAll('.run')).toHaveLength(1)
  expect(api.post).toHaveBeenCalledTimes(1)
  await wrapper.get('.coords input').setValue('2')
  expect(wrapper.find('.chart').exists()).toBe(false)
  wrapper.unmount()
})
it('revokes BED consent after cancellation, filter changes and coordinate edits', async () => {
  vi.mocked(api.post).mockResolvedValueOnce(data)
  const wrapper = await setup()
  expect(wrapper.find('#bed-confirm').exists()).toBe(false)
  await wrapper.get('#bed-export').trigger('click')
  await wrapper.get('#bed-cancel').trigger('click')
  expect(wrapper.find('#bed-confirm').exists()).toBe(false)
  await wrapper.get('#bed-export').trigger('click')
  await wrapper.get('input[type=checkbox]').setValue(true)
  expect(wrapper.find('#bed-confirm').exists()).toBe(false)
  await wrapper.get('#bed-export').trigger('click')
  await wrapper.get('.coords input').setValue('2')
  expect(wrapper.find('#bed-confirm').exists()).toBe(false)
  wrapper.unmount()
})
it('only saves an explicitly confirmed BED file and never uses filenames or coordinates in the download name', async () => {
  vi.mocked(api.post).mockResolvedValueOnce(data)
  const wrapper = await setup()
  const create = vi.fn((_blob: Blob) => 'blob:local')
  const click = vi.spyOn(HTMLAnchorElement.prototype, 'click').mockImplementation(() => {})
  vi.useFakeTimers()
  vi.stubGlobal('URL', { createObjectURL: create, revokeObjectURL: vi.fn() })
  try {
    await wrapper.get('.run').trigger('click')
    await wrapper.get('#bed-export').trigger('click')
    expect(wrapper.get('#bed-warning').text()).toContain('2 runs')
    expect(wrapper.get('#bed-warning').text()).toContain('10×')
    expect(create).not.toHaveBeenCalled()
    await wrapper.get('#bed-confirm').trigger('click')
    expect(create).toHaveBeenCalledOnce()
    expect(create.mock.calls[0][0].size).toBe('chr2\t0\t2\nchr2\t5\t6\n'.length)
    expect((click.mock.contexts[0] as HTMLAnchorElement).download).toBe('GenomeDock-Coverage.bed')
    expect(wrapper.find('#bed-confirm').exists()).toBe(false)
    expect(api.post).toHaveBeenCalledTimes(1)
    vi.advanceTimersByTime(1100)
    expect(URL.revokeObjectURL).toHaveBeenCalledWith('blob:local')
  } finally {
    click.mockRestore()
    vi.unstubAllGlobals()
    vi.useRealTimers()
    wrapper.unmount()
  }
})
it('disables BED export if the current filter leaves no rows', async () => {
  vi.mocked(api.post).mockResolvedValueOnce({
    ...data,
    depths: [8, 2, 10, 35, 10, 2],
    min_depth: 2,
    zero_bases: 0,
    mean_depth: 67 / 6,
    gaps: [{ ...data.gaps[0], min_depth: 2, mean_depth: 5, zero_bases: 0 }, data.gaps[1]],
  })
  const wrapper = await setup()
  await wrapper.get('input[type=checkbox]').setValue(true)
  expect(wrapper.get('#bed-export').attributes('disabled')).toBeDefined()
  expect(wrapper.find('#bed-confirm').exists()).toBe(false)
  wrapper.unmount()
})
it('aborts pending scans and ignores stale responses even if cancellation races completion', async () => {
  let done!: (value: Scan) => void
  vi.mocked(api.post).mockReturnValueOnce(
    new Promise((resolve) => {
      done = resolve
    }),
  )
  const wrapper = await setup()
  const signal = vi.mocked(api.post).mock.calls[0][2]
  await wrapper.get('.coords input').setValue('2')
  expect(signal?.aborted).toBe(true)
  done(data)
  await flushPromises()
  expect(wrapper.find('.chart').exists()).toBe(false)
  expect(wrapper.find('[role=alert]').exists()).toBe(false)
  wrapper.unmount()
})
it('keeps raw tool errors and paths off screen, and rejects short depth responses', async () => {
  vi.mocked(api.post)
    .mockRejectedValueOnce(new Error('hidden/path'))
    .mockResolvedValueOnce({ ...data, depths: [8] })
  const wrapper = await setup()
  expect(wrapper.text()).not.toContain('hidden/path')
  expect(wrapper.get('[role=alert]').text()).toContain('Read failed')
  await wrapper.get('form').trigger('submit')
  await flushPromises()
  expect(wrapper.get('[role=alert]').text()).toContain('incomplete')
  expect(wrapper.find('.chart').exists()).toBe(false)
  wrapper.unmount()
})

it.each([
  ['FORMAT_UNSUPPORTED', 'Multiple sample labels'],
  ['PATH_FORBIDDEN', 'allowed directory'],
  ['INDEX_REQUIRED', 'Create an index'],
  ['CONFLICT', 'verify the index'],
  ['ENGINE_NOT_FOUND', 'samtools'],
  ['REFERENCE_MISMATCH', 'MD5'],
])('gives local recovery guidance for %s without exposing paths', async (code, label) => {
  vi.mocked(api.post).mockRejectedValueOnce({ body: { code, detail: 'private-file-name' } })
  const wrapper = await setup()
  expect(wrapper.get('[role=alert]').text()).toContain(label)
  expect(wrapper.text()).not.toContain('private-file-name')
  wrapper.unmount()
})
