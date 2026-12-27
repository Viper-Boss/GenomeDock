// SPDX-License-Identifier: AGPL-3.0-only
import { createPinia } from 'pinia'
import { flushPromises, mount } from '@vue/test-utils'
import { beforeEach, expect, it, vi } from 'vitest'
import { createI18n } from 'vue-i18n'
import { api, request } from '../../api/client'
import type { FileDetail, Job } from '../../api/types'
import DeliveryCheck from './DeliveryCheck.vue'
import { deliveryGaps, digestState, indexState, inspectJob, parseManifest, referenceState } from './delivery'

vi.mock('../../api/client', () => ({
  request: vi.fn(),
  api: { post: vi.fn() },
  requestId: () => 'synthetic',
}))
beforeEach(() => vi.resetAllMocks())
const digest = 'ab'.repeat(32)
const scope = { alignment: true, variants: true, paired: true }
function detail() {
  return {
    file: {
      id: 'test',
      path: '/private/alpha.bam',
      display_name: 'alpha.bam',
      format: 'bam',
      exists: true,
      byte_size: 80,
      header: { sequences: [{ name: 'chr1', length: 10, md5: '1'.repeat(32) }] },
      sha256: digest,
      quickcheck_status: 'passed',
      index_path: 'stale.bai',
    },
    index_candidates: [],
    matches: [
      {
        file_id: 'test',
        reference_id: 'ref',
        report: {
          status: 'exact',
          md5_verified: true,
          total: 1,
          matched_md5: 1,
          conflicts: 0,
          missing: 0,
          rows: [
            {
              name: 'chr1',
              length: 10,
              md5: '1'.repeat(32),
              reference_length: 10,
              reference_md5: '1'.repeat(32),
              kind: 'md5',
            },
          ],
        },
      },
    ],
  } as unknown as FileDetail
}
it('requires accessible files only for categories that were promised', () => {
  const bam = detail().file
  expect(deliveryGaps([{ ...bam, exists: false }], scope)).toMatchObject({
    alignment: true,
    noReads: true,
    variants: true,
  })
  expect(deliveryGaps([bam, { ...bam, format: 'bcf' }], { ...scope, paired: false })).toMatchObject({
    alignment: false,
    noReads: false,
    variants: false,
  })
})
it('never pairs different folders, chunks, lanes, duplicate ends or unlabelled FASTQ', () => {
  const reads = [
    'a/X_R1_001.fq.gz',
    'a/X_R2_002.fq.gz',
    'b/X_R2_001.fastq',
    'b/Y_R1_001.fastq',
    'x.fastq',
    't-R1.fq',
    't-R1.fq.gz',
    't-R2.fq',
    'C:\\a\\S.R1.fastq.gz',
    'C:\\a\\S.R2.fastq',
  ].map((path) => ({ format: 'fastq', path, exists: true }))
  expect(deliveryGaps(reads, scope)).toMatchObject({ paired: 1, incomplete: 4, ambiguous: 4 })
})
it('requires verified matches with every header sequence, and honors a bound reference', () => {
  const d = detail(),
    verified = new Set(['ref', 'ref2'])
  expect(referenceState(d, verified)).toBe('exact')
  expect(referenceState(d, new Set())).toBe('unknown')
  expect(referenceState(d, null)).toBe('unknown')
  d.matches[0].report.rows[0].reference_md5 = '2'.repeat(32)
  expect(referenceState(d, verified)).toBe('unknown')
  d.matches[0].report.rows[0].reference_md5 = '1'.repeat(32)
  d.matches[0].report.matched_md5 = 0
  expect(referenceState(d, verified)).toBe('unknown')
  d.matches[0].report.matched_md5 = 1
  d.matches.push({ ...d.matches[0], reference_id: 'ref2' })
  expect(referenceState(d, verified)).toBe('multiple')
  d.file.reference_id = 'ref'
  d.matches[0].report.status = 'mismatch'
  expect(referenceState(d, verified)).toBe('mismatch')
})
it('ignores cached indexes and flags ordinary gzip', () => {
  const d = detail()
  expect(indexState(d)).toBe('missing')
  d.index_candidates = ['alpha.bam.bai']
  expect(indexState(d)).toBe('candidate')
  d.file.format = 'vcf_gz'
  expect(indexState(d)).toBe('recompress')
  d.file.exists = false
  expect(indexState(d)).toBe('unknown')
})
it('rejects stale, failed and incomplete jobs, and preserves negative checks', () => {
  const j = {
    kind: 'quickcheck',
    input_file_id: 'test',
    state: 'completed',
    result: { passed: false },
  } as Job
  expect(inspectJob(j, 'test', 'quickcheck')).toBe(false)
  expect(inspectJob(j, 'other', 'quickcheck')).toBeNull()
  expect(inspectJob({ ...j, state: 'failed' }, 'test', 'quickcheck')).toBeNull()
  expect(inspectJob({ ...j, result: null }, 'test', 'quickcheck')).toBeNull()
  expect(inspectJob({ ...j, kind: 'sha256', result: { sha256: 'a' } }, 'test', 'sha256')).toBeNull()
})
it('compares only complete digests', () => {
  expect(digestState('', digest)).toBe('empty')
  expect(digestState(digest + ' filename', digest)).toBe('invalid')
  expect(digestState(digest, null)).toBe('pending')
  expect(digestState(digest, '0'.repeat(64))).toBe('mismatch')
  expect(digestState(' ' + digest.toUpperCase() + ' ', digest)).toBe('match')
})
it('fills exact names for sha256sum binary and text output, including spaces and Windows newlines', () => {
  const files = [
    { id: '1', display_name: 'alpha.bam' },
    { id: '2', display_name: '中文 VCF.vcf' },
  ]
  const parsed = parseManifest(
    digest + ' *alpha.bam\r\n\n' + digest.toUpperCase() + '  中文 VCF.vcf\r\n',
    files,
    new Set(['1', '2']),
  )
  expect(parsed.values).toEqual(
    new Map([
      ['1', digest],
      ['2', digest],
    ]),
  )
  expect(parsed.rejected).toBe(0)
})
it('rejects names that are ambiguous, unsafe, not selected, unavailable or already filled', () => {
  const files = [
    { id: '1', display_name: 'a' },
    { id: '2', display_name: 'a' },
    { id: '3', display_name: 'b' },
    { id: '4', display_name: 'c' },
  ]
  const lines = ['a', 'b', 'C', 'd', '../c', '.\\c', '/c', 'D:c', 'c\t', ' c', 'c '].map(
    (name) => digest + '  ' + name,
  )
  lines.push(digest + ' c', 'bad *c')
  const parsed = parseManifest(lines.join('\n'), files, new Set(['1', '3x', '4']))
  expect(parsed.values.size).toBe(0)
  expect(parsed.rejected).toBe(lines.length)
})
it('rejects all occurrences of conflicting or duplicate filenames', () => {
  for (const hash of [digest, 'f'.repeat(64), 'bad']) {
    const parsed = parseManifest(
      digest + '  alpha.bam\n' + hash + ' *alpha.bam',
      [detail().file],
      new Set(['test']),
    )
    expect(parsed.values.size).toBe(0)
    expect(parsed.rejected).toBe(2)
  }
})
it('checks only on request, never sends the manifest, clears it on deselection', async () => {
  const data = detail()
  vi.mocked(request)
    .mockResolvedValueOnce({ items: [data.file], total: 1 })
    .mockResolvedValueOnce([])
    .mockResolvedValueOnce(data)
    .mockResolvedValueOnce(data)
    .mockResolvedValueOnce(data)
  vi.mocked(api.post).mockResolvedValueOnce({
    id: 'checked',
    state: 'completed',
    kind: 'sha256',
    input_file_id: 'test',
    result: { sha256: digest },
  })
  const wrapper = mount(DeliveryCheck, {
    global: {
      plugins: [createPinia(), createI18n({ legacy: false, locale: 'en' })],
      stubs: { RouterLink: true },
    },
  })
  await flushPromises()
  const pick = wrapper.get('.choice input')
  await pick.setValue(true)
  expect(request).toHaveBeenCalledTimes(1)
  await wrapper.get('.primary').trigger('click')
  await flushPromises()
  expect(wrapper.text()).not.toContain('/private')
  expect(wrapper.text()).not.toContain(digest)
  expect(wrapper.text()).not.toContain('Quick check passed')
  expect(wrapper.get('details').attributes('open')).toBeUndefined()
  const list = wrapper.get('textarea')
  const hash = wrapper.get<HTMLInputElement>('.hash')
  await list.setValue(digest + '  alpha.bam\nbad')
  expect(wrapper.text()).toContain('Filled 1 · Lines skipped 1')
  expect(hash.element.value).toBe(digest)
  expect(hash.element.readOnly).toBe(true)
  await wrapper.get('details button').trigger('click')
  expect(hash.element.value).toBe('')
  expect(hash.element.readOnly).toBe(false)
  await wrapper.get('.hash').setValue(digest)
  await list.setValue('f'.repeat(64) + '  alpha.bam')
  expect(hash.element.value).toBe(digest)
  expect(wrapper.text()).toContain('Filled 0 · Lines skipped 1')
  expect(request).toHaveBeenCalledTimes(3)
  expect(wrapper.text()).toContain('File digest pending')
  expect(api.post).not.toHaveBeenCalled()
  await wrapper
    .findAll('button')
    .find((b) => b.text() === 'Calculate SHA-256')!
    .trigger('click')
  await flushPromises()
  expect(api.post).toHaveBeenCalledWith(
    '/api/v1/jobs',
    {
      kind: 'sha256',
      file_id: 'test',
      client_request_id: 'synthetic',
    },
    expect.any(AbortSignal),
  )
  expect(request).toHaveBeenCalledTimes(5)
  expect(wrapper.text()).toContain('Matches supplied digest')
  await pick.setValue(false)
  expect(wrapper.find('.hash').exists()).toBe(false)
  expect(wrapper.text()).not.toContain(digest)
  wrapper.unmount()
})

it('polls a quick check, reports failed content, then stops polling', async () => {
  const data = detail()
  const j = { id: 'job', kind: 'quickcheck', input_file_id: 'test' }
  vi.mocked(request)
    .mockResolvedValueOnce({ items: [data.file], total: 1 })
    .mockResolvedValueOnce([])
    .mockResolvedValueOnce(data)
    .mockResolvedValueOnce(data)
    .mockResolvedValueOnce({ ...j, state: 'completed', result: { passed: false } })
    .mockResolvedValueOnce(data)
  vi.mocked(api.post).mockResolvedValueOnce({ ...j, state: 'running' })
  const wrapper = mount(DeliveryCheck, {
    global: {
      plugins: [createPinia(), createI18n({ legacy: false, locale: 'en' })],
      stubs: { RouterLink: true, JobState: true, JobProgress: true },
    },
  })
  try {
    await flushPromises()
    await wrapper.get('.choice input').setValue(true)
    await wrapper.get('.primary').trigger('click')
    await flushPromises()
    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] })
    await wrapper
      .findAll('button')
      .find((b) => b.text() === 'Run quick check')!
      .trigger('click')
    await vi.advanceTimersByTimeAsync(2000)
    expect(wrapper.text()).toContain('Quick check failed')
    expect(request).toHaveBeenNthCalledWith(5, 'GET', '/api/v1/jobs/job', undefined, expect.any(AbortSignal))
    expect(request).toHaveBeenLastCalledWith('GET', '/api/v1/files/test', undefined, expect.any(AbortSignal))
    await vi.advanceTimersByTimeAsync(4000)
    expect(request).toHaveBeenCalledTimes(6)
  } finally {
    wrapper.unmount()
    vi.useRealTimers()
  }
})
