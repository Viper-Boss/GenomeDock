// SPDX-License-Identifier: AGPL-3.0-only
import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { i18n } from '../i18n'
import type { Job } from '../api/types'
import ArchiveInspection from './ArchiveInspection.vue'

const api = vi.hoisted(() => ({ post: vi.fn() }))
vi.mock('../api/client', () => ({ api }))
const check = '#archive-inspect',
  close = '#archive-inspect-close',
  reveal = '#archive-show-location'
const result = '#archive-observation',
  error = '#archive-inspect-error'
const output = {
  directory: 'D:\\synthetic-private',
  output_name: 'synthetic-demo.zip',
  output_status: 'present',
  index_status: null,
}
const cram = { ...output, output_name: 'synthetic-demo.cram', index_status: 'unknown' }
const job = (kind: Job['kind'] = 'reads_zip', state: Job['state'] = 'failed', id = 'demo-1') =>
  ({ kind, state, id }) as Job
const render = (record = job()) =>
  mount(ArchiveInspection, {
    attachTo: document.body,
    props: { job: record },
    global: { plugins: [i18n] },
  })
const locale = i18n.global.locale.value
enableAutoUnmount(afterEach)
beforeEach(() => {
  vi.resetAllMocks()
  i18n.global.locale.value = 'zh-CN'
  api.post.mockResolvedValue(output)
})
afterEach(() => {
  i18n.global.locale.value = locale
  vi.restoreAllMocks()
})

it('excludes verification jobs, unrelated jobs, live or successful tasks and unsafe job IDs', () => {
  for (const j of [
    job('pack_verify'),
    job('index'),
    job('reads_zip', 'running'),
    job('reads_cram', 'completed'),
    job('instrument_zip', 'cancel_requested'),
    job('reads_zip', 'failed', '../test?name'),
  ]) {
    expect(render(j).find(check).exists()).toBe(false)
  }
  expect(api.post).not.toHaveBeenCalled()
})

it.each([
  ['reads_zip', 'failed'],
  ['instrument_zip', 'cancelled'],
  ['reads_cram', 'interrupted'],
] as const)(
  'reports the checked names for %s only after a click and reveals location separately',
  async (kind, state) => {
    const isCram = kind === 'reads_cram'
    const row = isCram ? cram : output
    api.post.mockResolvedValueOnce(row)
    const w = render(job(kind, state))
    expect(w.find(reveal).exists()).toBe(false)
    expect(api.post).not.toHaveBeenCalled()
    await w.get(check).trigger('click')
    await flushPromises()
    expect(api.post).toHaveBeenCalledExactlyOnceWith(
      '/api/v1/jobs/demo-1/archive-inspection',
      {},
      expect.any(AbortSignal),
    )
    expect(w.get('[data-file=output]').text()).toContain('有同名文件')
    expect(w.find('[data-file=index]').exists()).toBe(isCram)
    if (isCram) expect(w.get('[data-file=index]').text()).toContain('无法确定')
    expect(w.text()).toContain('不能据此判断归属或完整性')
    expect(w.text()).toContain('请勿仅凭名字删除')
    expect(w.html()).not.toContain('synthetic')
    await w.get(reveal).trigger('click')
    expect(w.text()).toContain(row.directory)
    expect(w.text()).toContain(row.output_name)
    if (isCram) expect(w.text()).toContain(row.output_name + '.crai')
    await w.get(reveal).trigger('click')
    expect(w.html()).not.toContain('synthetic')
    await w.get(reveal).trigger('click')
    await w.get(reveal).trigger('keydown', { key: 'Escape' })
    await flushPromises()
    expect(w.find(result).exists()).toBe(false)
    expect(w.html()).not.toContain('synthetic')
    expect(document.activeElement).toBe(w.get(check).element)
    expect(api.post).toHaveBeenCalledTimes(1)
  },
)

it('clears the previous result before rechecking, distinguishes absent and unknown, and resets on tab hide', async () => {
  i18n.global.locale.value = 'en'
  const w = render(job('reads_cram'))
  api.post.mockResolvedValueOnce(cram).mockResolvedValueOnce({ ...cram, output_status: 'absent' })
  await w.get(check).trigger('click')
  await flushPromises()
  await w.get(reveal).trigger('click')
  await w.get(check).trigger('click')
  await flushPromises()
  expect(w.html()).not.toContain('synthetic')
  expect(w.get('[data-status=absent]').text()).toContain('Not found at check time')
  expect(w.get('[data-status=unknown]').text()).toContain('Unknown')
  await w.get(reveal).trigger('click')
  vi.spyOn(document, 'hidden', 'get').mockReturnValue(true)
  document.dispatchEvent(new Event('visibilitychange'))
  await flushPromises()
  expect(w.find(result).exists()).toBe(false)
  expect(w.html()).not.toContain('synthetic')
  expect(api.post).toHaveBeenCalledTimes(2)
})

it.each([403, 404, 409, 500, 0])(
  'reports %s without exposing errors or treating access failures as absence',
  async (status) => {
    const w = render()
    api.post.mockRejectedValueOnce({ status, body: { detail: output.directory } })
    await w.get(check).trigger('click')
    await flushPromises()
    expect(w.find(result).exists()).toBe(false)
    expect(w.html()).not.toContain('synthetic')
    expect(w.get(error).text()).toContain(
      status === 403 ? '读取权限' : status === 404 || status === 409 ? '刷新' : '重试',
    )
  },
)

it('fails closed on invalid or ambiguous inspection responses', async () => {
  const w = render()
  for (const row of [
    null,
    {},
    { ...output, output_status: false },
    { ...output, index_status: 'present' },
    { ...output, output_name: '../synthetic.zip' },
    { ...output, directory: '/synthetic\n' },
    cram,
  ]) {
    api.post.mockResolvedValueOnce(row)
    await w.get(check).trigger('click')
    await flushPromises()
    expect(w.find(reveal).exists()).toBe(false)
    expect(w.find(error).exists()).toBe(true)
    expect(w.html()).not.toContain('synthetic')
  }
})

it.each(['close', 'switch', 'unmount'])(
  'suppresses duplicate requests and late responses after %s',
  async (action) => {
    const w = render()
    let done!: (value: unknown) => void
    api.post.mockReturnValueOnce(
      new Promise((resolve) => {
        done = resolve
      }),
    )
    await w.get(check).trigger('click')
    await w.get(check).trigger('click')
    expect(api.post).toHaveBeenCalledTimes(1)
    if (action === 'close') await w.get(close).trigger('click')
    else if (action === 'switch') await w.setProps({ job: job('instrument_zip', 'failed', 'other') })
    else w.unmount()
    expect(api.post.mock.calls[0][2].aborted).toBe(true)
    done(output)
    await flushPromises()
    if (action !== 'unmount') {
      expect(w.find(result).exists()).toBe(false)
      expect(w.find(error).exists()).toBe(false)
    }
  },
)
