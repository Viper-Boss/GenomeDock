// SPDX-License-Identifier: AGPL-3.0-only
import { afterEach, beforeEach, expect, it } from 'vitest'
import { enableAutoUnmount, mount, RouterLinkStub } from '@vue/test-utils'
import type { Job } from '../api/types'
import { i18n } from '../i18n'
import ExtractedCheckResult from './ExtractedCheckResult.vue'

const locale = i18n.global.locale.value
enableAutoUnmount(afterEach)
beforeEach(() => {
  i18n.global.locale.value = 'zh-CN'
})
afterEach(() => {
  i18n.global.locale.value = locale
})
const params = { recovered: true, source_job_id: 'job-1', source_kind: 'reads_zip' }
const result = { ...params, verified: true, files: 2, bytes: 1024, skipped: 0 }
const task = { id: 'job-2', kind: 'pack_verify', state: 'completed', params, result } as Job
const instrument = {
  ...task,
  params: { ...params, source_kind: 'instrument_zip' },
  result: { ...result, source_kind: 'instrument_zip', files: 3, bytes: 0, skipped: 4, source_skipped: 5 },
}
const render = (job = task) =>
  mount(ExtractedCheckResult, {
    props: { job },
    global: { plugins: [i18n], stubs: { RouterLink: RouterLinkStub } },
  })
const panel = '#extract-result'

it('reports only expected FASTQ files and uses the saved job ID for navigation', () => {
  const w = render({ ...task, result: { ...result, directory: '/private/secret', sha256: 'a'.repeat(64) } })
  expect(w.get(panel).attributes('data-code')).toBe('match')
  expect(w.text()).toContain('1.0 KiB')
  expect(w.text()).toContain('其他内容未检查')
  expect(w.text()).toContain('不能证明备份独立')
  expect(w.text()).not.toContain('跳过项')
  expect(w.html()).not.toContain('private')
  expect(w.html()).not.toContain('a'.repeat(64))
  expect(w.getComponent(RouterLinkStub).props('to')).toEqual({ path: '/jobs', query: { id: 'job-1' } })
})

it('renders zero-byte instrument records and explains the meaning of skipped entries', () => {
  i18n.global.locale.value = 'en'
  const w = render(instrument)
  expect(w.get(panel).attributes('data-code')).toBe('match')
  expect(w.text()).toContain('0 B')
  expect(w.text()).toContain('Skipped at packing 5')
  expect(w.text()).toContain('Skipped in this folder 4')
  expect(w.text()).toContain('A skipped folder counts once')
  expect(w.text()).toContain('cannot confirm recovery')
})

it('never treats malformed, inconsistent or incomplete results as successful', () => {
  for (const patch of [
    { verified: 1 },
    { recovered: false },
    { portable: true },
    { source_kind: 'reads_cram' },
    { source_job_id: 'changed' },
    { bytes: 0 },
    { files: 3 },
    { files: -1 },
    { files: 1.5 },
    { skipped: 1 },
    { skipped: null },
    { bytes: Number.MAX_SAFE_INTEGER + 1 },
  ]) {
    const w = render({ ...task, result: { ...result, ...patch } })
    expect(w.get(panel).attributes('data-code')).toBe('unverified')
    expect(w.text()).not.toContain('1.0 KiB')
  }
  for (const patch of [
    { bytes: -1 },
    { bytes: 9 * 1024 ** 4 },
    { skipped: -1 },
    { files: 40001 },
    { skipped: 100001 },
    { source_skipped: -1 },
    { source_skipped: null },
    { source_skipped: 100000 },
  ]) {
    const w = render({ ...instrument, result: { ...instrument.result, ...patch } })
    expect(w.get(panel).attributes('data-code')).toBe('unverified')
  }
})

it('hides the panel on unrelated tasks or active checks and refuses unsafe source links', () => {
  for (const job of [
    { ...task, state: 'running' },
    { ...task, kind: 'reads_zip' },
    { ...task, params: { portable: true } },
  ] as Job[])
    expect(render(job).find(panel).exists()).toBe(false)
  for (const id of ['job-2', 'other?name', '/private', '']) {
    const w = render({ ...task, params: { ...params, source_job_id: id } })
    expect(w.find('#extract-source').exists()).toBe(false)
    expect(w.get(panel).attributes('data-code')).toBe('unverified')
  }
})

it('distinguishes explicit checksum mismatch from cancellation, interruption and other errors', () => {
  const failed = render({ ...task, state: 'failed', error_code: 'CHECKSUM_FAILED', result: null })
  expect(failed.get(panel).attributes('data-code')).toBe('mismatch')
  expect(failed.find('#extract-source').exists()).toBe(true)
  for (const state of ['cancelled', 'interrupted', 'failed', 'completed'] as const) {
    const w = render({ ...task, state, error_code: 'PATH_FORBIDDEN' })
    expect(w.get(panel).attributes('data-code')).toBe('unverified')
  }
})

it('labels a portable receipt with the actual source and rejects mixed verification records', async () => {
  const via = { ...params, from_receipt: true }
  const done = { ...result, from_receipt: true }
  const w = render({ ...task, params: via, result: done })
  expect(w.get(panel).attributes('data-code')).toBe('match')
  expect(w.get('[data-test=receipt-scope]').text()).toContain('未重读 ZIP')
  expect(w.get('#extract-source').text()).toContain('此前的 ZIP 核验')
  expect(w.text()).not.toContain('原归档任务')
  for (const pair of [
    { params, result: done },
    { params: via, result },
    { params: via, result: { ...done, from_receipt: 1 } },
    { params: { ...params, from_receipt: false }, result },
  ]) {
    await w.setProps({ job: { ...task, ...pair } })
    expect(w.get(panel).attributes('data-code')).toBe('unverified')
    expect(w.find('[data-test=receipt-scope]').exists()).toBe(false)
  }
})
