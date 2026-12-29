// SPDX-License-Identifier: AGPL-3.0-only
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { createPinia } from 'pinia'
import { nextTick } from 'vue'
import { i18n } from '../i18n'
import GenomeBrowser from './GenomeBrowser.vue'
import type { FileRecord } from '../api/types'
import { coverageBed } from './personal/coverageGaps'
import { cleanLabel, locus, markerTrack, pageCount, parseBed, sequenceLimits, windowAt } from './browserMarks'

const api = vi.hoisted(() => ({ get: vi.fn(), post: vi.fn() }))
vi.mock('../api/client', () => ({ api, errorText: () => 'unavailable', requestId: () => 'request' }))
const locale = i18n.global.locale.value
enableAutoUnmount(afterEach)
beforeEach(() => {
  vi.resetAllMocks()
  i18n.global.locale.value = 'en'
})
afterEach(() => {
  vi.restoreAllMocks()
  i18n.global.locale.value = locale
})

const seqs = [{ name: 'chr1', length: 100000 }, { name: 'chr2', length: 40900 }]
const limits = sequenceLimits(seqs)
const long = { chrom: 'chr2', start: 401, end: 40900, label: 'hidden' }
const bed = 'chr1\t0\t1\tprivate-label\nchr2\t400\t40900\thidden\n'
it('converts header-matched BED3/4 positions once and pages without overlap', () => {
  expect(parseBed('\uFEFF# local\r\nchr1\t0\t1\r\nchr2\t400\t40900\thidden\r\n', limits, [])).toEqual({
    rows: [{ chrom: 'chr1', start: 1, end: 1, label: '' }, long],
  })
  expect(pageCount(long)).toBe(3)
  expect([0, 1, 2].map(i => locus(windowAt(long, i)!))).toEqual(['chr2:401-20400', 'chr2:20401-40400', 'chr2:40401-40900'])
  for (const i of [NaN, Infinity, 1.5, 3, -1]) expect(windowAt(long, i)).toBeUndefined()
  const huge = { ...long, start: 1, end: 0xffffffff }
  expect(pageCount(huge)).toBe(214749)
  expect(windowAt(huge, pageCount(huge) - 1)?.end).toBe(huge.end)
})

it('round-trips first and last coverage gaps on a single-base BED boundary', () => {
  const exported = coverageBed({
    chrom: 'chr1', start: 9, end: 11, threshold: 10, depths: [0, 12, 0], length: 3,
    min_depth: 0, max_depth: 12, mean_depth: 4, low_bases: 2, zero_bases: 2, gap_count: 2, longest_gap: 1,
    gaps: [9, 11].map(position => ({ start: position, end: position, length: 1, zero_bases: 1, min_depth: 0, mean_depth: 0 })),
  }, true)
  expect(parseBed(exported!, limits, [])).toEqual({ rows: [
    { chrom: 'chr1', start: 9, end: 9, label: '' }, { chrom: 'chr1', start: 11, end: 11, label: '' },
  ] })
})

it('rejects unresolved aliases, bad or partial BED, bounds, repeats and large inputs atomically', () => {
  for (const bad of ['1\t0\t1', 'all\t0\t1', 'chr1 0 1', 'chr1\t1\t1', 'chr1\t-1\t2',
    'chr2\t0\t40901', 'chr1\t2.1\t3', 'chr1\t1e1\t100', 'chr1\t1\t2\tname\t0', 'chr1\t0\t1',
    'chr1\t1\t2\t<mark>', 'chr1\t1\t2\t' + 'a'.repeat(81), 'https://local/bed']) {
    const result = parseBed(bed + bad, limits, [])
    expect(result).toMatchObject({ line: 3 })
    expect(result).not.toHaveProperty('rows')
    expect(JSON.stringify(result)).not.toContain('hidden')
  }
  expect(parseBed(bed, limits, [long])).toMatchObject({ problem: 'repeat', line: 2 })
  expect(parseBed(bed, sequenceLimits([...seqs, seqs[0]]), [])).toMatchObject({ problem: 'region' })
  expect(parseBed('#comment\n\n', limits, [])).toMatchObject({ problem: 'empty' })
  expect(parseBed('文'.repeat(30000), limits, [])).toMatchObject({ problem: 'size' })
  const entries = Array.from({ length: 129 }, (_, i) => 'chr1\t' + i + '\t' + (i + 1))
  expect(parseBed(entries.join('\n'), limits, [])).toMatchObject({ problem: 'count', line: 129 })
  expect(cleanLabel('\u202Ename')).toBeUndefined()
})

it('clips features at both ends and shares only numbered overlaps with the sandbox', () => {
  const marks = [long, { ...long, start: 1, end: 99 }, { ...long, start: 1, end: 100 },
    { ...long, start: 200, end: 201 }, { ...long, start: 120, end: 125, chrom: 'chr1' }]
  expect(markerTrack(marks, { chrom: 'chr2', start: 100, end: 200 })).toEqual([
    { chr: 'chr2', start: 99, end: 100, name: '#3' },
    { chr: 'chr2', start: 199, end: 200, name: '#4' },
  ])
})

const file = { id: 'file', display_name: 'demo', header: { sequences: seqs }, exists: true } as FileRecord
async function render() {
  api.get.mockImplementation(async (url: string) => url.includes('gencode') ? null : [])
  api.post.mockImplementation(async (_url: string, region) => ({
    locus: locus(region), genes: null, variants: null, reads: 0, fasta: '', bam: '', assembly: null,
  }))
  const w = mount(GenomeBrowser, { attachTo: document.body,
    props: { file, reference: 'r', initial: 'chr1', vcfs: [] },
    global: { plugins: [createPinia(), i18n], stubs: { RouterLink: true } },
  })
  await flushPromises()
  const button = (name: string) => w.get('[data-test="mark-' + name + '"]')
  async function preview() {
    await w.get('textarea').setValue(bed)
    await button('check').trigger('click')
    expect(button('accept').attributes('disabled')).toBeDefined()
    await w.get('.bed input[type=checkbox]').setValue(true)
  }
  function send(data: string, source = (w.get('iframe').element as HTMLIFrameElement).contentWindow) {
    window.dispatchEvent(new MessageEvent('message', { data, source, origin: 'null' }))
  }
  return { w, button, preview, send }
}

it('never reads all marked intervals or transmits private text, and clears marks on reference changes', async () => {
  const { w, button, preview, send } = await render()
  await preview()
  await w.get('textarea').setValue(bed + 'oops')
  expect(w.find('[data-test=mark-accept]').exists()).toBe(false)
  await preview()
  await button('accept').trigger('click')
  await w.get('.marks select').setValue(locus(long))
  await w.get('.marks .page-no').setValue(4)
  expect(button('open').attributes('disabled')).toBeDefined()
  await w.get('.marks .page-no').setValue(3)
  expect(w.text()).toContain('chr2:40401-40900')
  expect(api.post).not.toHaveBeenCalled()
  await button('open').trigger('click')
  await flushPromises()
  expect(api.post).toHaveBeenCalledExactlyOnceWith('/api/v1/files/file/window', {
    chrom: 'chr2', start: 40401, end: 40900, reference_id: 'r', vcf_id: null, gene_index: null,
  })
  const frame = (w.get('iframe').element as HTMLIFrameElement).contentWindow!
  const message = vi.spyOn(frame, 'postMessage').mockImplementation(() => {})
  send('gd:ready')
  expect(message.mock.calls[0][0]).toMatchObject({ marks: [{ chr: 'chr2', start: 40400, end: 40900, name: '#2' }] })
  expect(JSON.stringify(message.mock.calls)).not.toMatch(/private-label|hidden/)
  send('gd:painted')
  await nextTick()
  expect(button('summary').text()).toContain('1 / 2')
  await w.get('.marks input.input').setValue('local-alias')
  await button('current').trigger('click')
  await flushPromises()
  expect(api.post).toHaveBeenCalledTimes(1)
  expect(w.get('.marks').text()).toContain('local-alias')
  expect((w.get('iframe').element as HTMLIFrameElement).contentWindow).not.toBe(frame)
  send('gd:painted', frame)
  await nextTick()
  expect(w.find('[data-test=mark-summary]').exists()).toBe(false)
  send('gd:painted')
  await nextTick()
  expect(button('summary').text()).toContain('2 / 3')
  await w.setProps({ reference: 'other' })
  expect(w.find('iframe').exists()).toBe(false)
  expect(w.text()).not.toMatch(/private-label|hidden|local-alias/)
})

it('drops mismatched responses, invalid window spans and delayed file previews from an old context', async () => {
  const { w, button } = await render()
  await w.findAll('.fields input')[1].setValue(20001)
  expect(w.get('.fields button').attributes('disabled')).toBeDefined()
  await w.findAll('.fields input')[1].setValue(20000)
  api.post.mockResolvedValueOnce({ locus: 'chr1:1-20001' })
  await w.get('.fields button').trigger('click')
  await flushPromises()
  expect(w.find('iframe').exists()).toBe(false)
  expect(button('current').attributes('disabled')).toBeDefined()
  expect(w.text()).toContain('Track rendering failed')
  const input = w.get('.bed input[type=file]')
  let finish!: (data: ArrayBuffer) => void
  const bytes = new Promise<ArrayBuffer>(resolve => { finish = resolve })
  Object.defineProperty(input.element, 'files', { value: [{ size: 52, arrayBuffer: () => bytes }] })
  await input.trigger('change')
  await w.setProps({ file: { ...file, id: 'other' } })
  finish(new TextEncoder().encode(bed).buffer)
  await flushPromises()
  expect(w.find('[data-test=mark-accept]').exists()).toBe(false)
  expect((w.get('textarea').element as HTMLTextAreaElement).value).toBe('')
  expect(w.text()).not.toContain('private-label')
})

it('rejects oversized paste without retaining a previously confirmed preview', async () => {
  const { w, preview } = await render()
  await preview()
  const field = w.get('textarea')
  const event = new Event('paste', { cancelable: true, bubbles: true })
  Object.defineProperty(event, 'clipboardData', { value: { getData: () => bed + 'x'.repeat(65536) } })
  field.element.dispatchEvent(event)
  await nextTick()
  expect(event.defaultPrevented).toBe(true)
  expect((field.element as HTMLTextAreaElement).value).toBe('')
  expect(w.find('[data-test=mark-accept]').exists()).toBe(false)
  expect(w.get('.bed [role=alert]').text()).toContain('64 KiB')
  expect(api.post).not.toHaveBeenCalled()
})

it('allows IGV pixel rounding only on the right edge and rejects wrong bases, sequences and extra loci', async () => {
  // Exercise the same classic bootstrap packaged into the network-denied frame.
  let listener!: (e: MessageEvent) => Promise<void>
  vi.spyOn(window, 'addEventListener').mockImplementation((type, callback) => {
    if (type === 'message') listener = callback as unknown as typeof listener
  })
  vi.spyOn(document, 'addEventListener').mockImplementation(() => {})
  const posted = vi.spyOn(window, 'postMessage').mockImplementation(() => {})
  const currentLoci = vi.fn()
  const createBrowser = vi.fn().mockResolvedValue({ search: vi.fn(), currentLoci })
  vi.stubGlobal('igv', { createBrowser })
  try {
    const path = './igvFrame.js'
    await import(path)
    expect(posted).toHaveBeenCalledWith('gd:ready', '*')
    const data = { type: 'gd:window', locus: 'chr1:1-120', marks: [{ chr: 'chr1', start: 1, end: 4, name: '#1' }] }
    for (const actual of ['chr1:1-120', 'chr1:1-120.00000000000001', 'chr1:1-119.99999999999999']) {
      currentLoci.mockReturnValue(actual)
      await listener(new MessageEvent('message', { data, source: window }))
      expect(posted).toHaveBeenLastCalledWith('gd:painted', '*')
    }
    expect(createBrowser.mock.calls[0][1].tracks[1]).toMatchObject({ type: 'annotation', features: data.marks })
    for (const actual of ['chr1:1-121', 'chr1:1-120.00001', 'chr1:2-120.0', 'chr2:1-120', ['chr1:1-120']]) {
      currentLoci.mockReturnValue(actual)
      await listener(new MessageEvent('message', { data, source: window }))
      expect(posted).toHaveBeenLastCalledWith('gd:error', '*')
    }
  } finally {
    vi.unstubAllGlobals()
  }
})
