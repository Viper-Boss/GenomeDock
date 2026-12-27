// SPDX-License-Identifier: AGPL-3.0-only
import { afterEach, describe, expect, it, vi } from 'vitest'
import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { i18n } from '../i18n'
import type { Job } from '../api/types'
import ReadPackResult from './ReadPackResult.vue'

const mocks = vi.hoisted(() => ({ post: vi.fn(), push: vi.fn(), revealPath: vi.fn(), isTauri: vi.fn() }))
vi.mock('vue-router', () => ({ useRouter: () => ({ push: mocks.push }) }))
vi.mock('../utils/desktop', () => mocks)
vi.mock('../api/client', () => ({ api: { post: mocks.post }, requestId: vi.fn() }))
const lang = i18n.global.locale.value
enableAutoUnmount(afterEach)
afterEach(() => {
  i18n.global.locale.value = lang
  vi.clearAllMocks()
})

const make = (kind: Job['kind'], values: Record<string, unknown> = {}) => {
  const job = {
    kind,
    id: 'archive-id',
    state: 'completed',
    output_path: null,
    result: {
      input_bytes: 1024,
      bytes: 800,
      reads: 4,
      bases: 600,
      paired: true,
      files: [{ sha256: 'a'.repeat(64) }, { sha256: 'b'.repeat(64) }],
      sha256: 'f'.repeat(64),
      ...values,
    },
  } as Job
  return mount(ReadPackResult, { props: { job }, global: { plugins: [i18n] } })
}

describe('private archival result', () => {
  it('starts with no private path or full hashes in the document, even when collapsed', async () => {
    i18n.global.locale.value = 'en'
    const w = make('reads_zip')
    expect(w.text()).toContain('21.9% smaller')
    expect(w.text()).toContain('unencrypted')
    expect(w.html()).not.toContain('/private')
    expect(w.html()).not.toContain('f'.repeat(64))
    const detail = w.get('details')
    ;(detail.element as HTMLDetailsElement).open = true
    await detail.trigger('toggle')
    expect(w.get('[data-hash="output"]').text()).toContain('f'.repeat(64))
    expect(w.get('[data-hash="R2"]').text()).toContain('b'.repeat(64))
    expect(w.find('[data-hash="reference"]').exists()).toBe(false)
    ;(detail.element as HTMLDetailsElement).open = false
    await detail.trigger('toggle')
    expect(w.html()).not.toContain('f'.repeat(64))
    expect(mocks.post).not.toHaveBeenCalled()
    mocks.post.mockResolvedValueOnce({ path: '/private/synthetic.zip' })
    const button = w.get('#pack-show-path')
    await button.trigger('click')
    await flushPromises()
    expect(mocks.post).toHaveBeenCalledWith(
      '/api/v1/jobs/archive-id/archive-path',
      {},
      expect.any(AbortSignal),
    )
    expect(w.text()).toContain('/private/')
    await button.trigger('click')
    expect(w.text()).not.toContain('/private/')
  })
  it('includes the index size, avoids claiming compression gains and reports a failed catalog entry', async () => {
    i18n.global.locale.value = 'zh-CN'
    const w = make('reads_cram', {
      index_bytes: 480,
      index_sha256: 'c'.repeat(64),
      mapped_reads: 3,
      reference: { assembly: null, bases: 1024, sequence_count: 2, sha256: 'd'.repeat(64) },
    })
    expect(w.text()).toContain('增加 25.0%')
    expect(w.text()).toContain('自动登记失败')
    expect(w.text()).toContain('参考版本未确认')
    expect(w.find('#reference-export').exists()).toBe(true)
    expect(w.html()).not.toContain('d'.repeat(64))
    expect(w.text()).toContain('3 / 4')
    const summary = w.get('details')
    ;(summary.element as HTMLDetailsElement).open = true
    await summary.trigger('toggle')
    expect(w.get('[data-hash="index"]').text()).toContain('c'.repeat(64))
    expect(w.get('[data-hash="reference"]').text()).toContain('d'.repeat(64))
  })
  it('shows the CRAM link and warns when the catalog needs rebinding', async () => {
    i18n.global.locale.value = 'en'
    const w = make('reads_cram', { output_file_id: 'safeID', reference_bound: false, mapped_reads: 1 })
    expect(w.text()).toContain('Select this reference again')
    await w.get('button.primary').trigger('click')
    expect(mocks.push).toHaveBeenCalledWith({ path: '/files', query: { open: 'safeID' } })
  })
  it('summarizes instrument files without inventing read counts or a compression ratio for zero-byte input', () => {
    i18n.global.locale.value = 'en'
    const w = make('instrument_zip', {
      files: undefined,
      file_count: 2,
      skipped: 3,
      formats: { pod5: 1, bcl: 1 },
      input_bytes: 0,
    })
    expect(w.text()).toContain('POD5 × 1')
    expect(w.text()).toContain('Skipped entries')
    expect(w.text()).toContain('manifest.json')
    expect(w.text()).not.toMatch(/Infinity|NaN|reads|FASTQ|paired|%/i)
  })
})
