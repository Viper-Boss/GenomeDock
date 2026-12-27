// SPDX-License-Identifier: AGPL-3.0-only
import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { i18n } from '../i18n'
import type { Job } from '../api/types'
import VerifyPack from './VerifyPack.vue'
import PathPicker from './PathPicker.vue'

const mocks = vi.hoisted(() => ({ post: vi.fn(), push: vi.fn(), id: vi.fn() }))
vi.mock('../api/client', () => ({ api: mocks, requestId: mocks.id }))
vi.mock('vue-router', () => ({ useRouter: () => ({ push: mocks.push }) }))
const toggle = '#verify-pack-toggle',
  start = '#verify-pack-start',
  copy = '#verify-pack-copy',
  pick = '#verify-pack-pick'
const initial = i18n.global.locale.value
const sha = 'a'.repeat(64),
  index = 'b'.repeat(64)
const job = (kind: Job['kind'] = 'reads_zip') =>
  ({
    kind,
    id: 'source',
    state: 'completed',
    result: { sha256: sha, index_sha256: kind === 'reads_cram' ? index : undefined },
    output_path: '/private/original.zip',
  }) as Job
const render = (source: Job = job()) =>
  mount(VerifyPack, { props: { job: source }, global: { plugins: [i18n], stubs: { PathPicker: true } } })
type Wrapper = ReturnType<typeof render>
async function select(w: Wrapper, paths: string[]) {
  await w.get(pick).trigger('click')
  const dialog = w.getComponent(PathPicker)
  expect(dialog.props('multiple')).toBe(false)
  expect(dialog.props('filterExt')).toEqual([w.props('job').kind === 'reads_cram' ? 'cram' : 'zip'])
  dialog.vm.$emit('pick', paths)
  dialog.vm.$emit('close')
  await flushPromises()
}
enableAutoUnmount(afterEach)
beforeEach(() => {
  vi.resetAllMocks()
  mocks.id.mockReturnValue('key')
  mocks.post.mockResolvedValue({ id: 'next' })
  i18n.global.locale.value = 'en'
})
afterEach(() => {
  i18n.global.locale.value = initial
})

it('hides non-packs, inactive outputs and jobs with incomplete checksums', async () => {
  const w = render(job('index'))
  for (const source of [
    job('index'),
    { ...job(), state: 'failed' as const },
    { ...job('reads_cram'), result: { sha256: sha } },
    { ...job(), result: { sha256: 'short' } },
  ]) {
    await w.setProps({ job: source })
    expect(w.find(toggle).exists()).toBe(false)
  }
  expect(mocks.post).not.toHaveBeenCalled()
})
it('returns focus to the chooser after the picker and to the disclosure on Escape', async () => {
  const w = mount(VerifyPack, {
    attachTo: document.body,
    props: { job: job() },
    global: { plugins: [i18n], stubs: { PathPicker: true } },
  })
  await w.get(toggle).trigger('click')
  await w.get(copy).setValue()
  await select(w, ['/private/hidden.ZIP'])
  expect(document.activeElement).toBe(w.get(pick).element)
  await w.get(pick).trigger('keydown', { key: 'Escape' })
  expect(document.activeElement).toBe(w.get(toggle).element)
  expect(w.get(toggle).attributes('aria-expanded')).toBe('false')
  expect(mocks.post).not.toHaveBeenCalled()
})
it.each(['instrument_zip', 'reads_zip', 'reads_cram'] as const)(
  'verifies original %s only after the explicit click',
  async (kind) => {
    const w = render(job(kind))
    expect(w.get(toggle).attributes('aria-expanded')).toBe('false')
    expect(w.find(start).exists()).toBe(false)
    await w.get(toggle).trigger('click')
    expect(w.get(toggle).attributes('aria-expanded')).toBe('true')
    expect(w.text()).toContain('SHA-256')
    if (kind === 'reads_cram') expect(w.text()).toContain('sample.cram.crai')
    expect(w.html()).not.toContain('/private')
    expect(w.html()).not.toContain(sha)
    expect(mocks.post).not.toHaveBeenCalled()
    await w.get(start).trigger('click')
    await flushPromises()
    expect(mocks.post).toHaveBeenCalledExactlyOnceWith('/api/v1/jobs', {
      kind: 'pack_verify',
      verification: { source_job_id: 'source', copy_path: null },
      client_request_id: 'key',
    })
    expect(mocks.push).toHaveBeenCalledExactlyOnceWith('/jobs?id=next')
  },
)
it('requires a single authorized local file and clears the old selection on cancellation or collapse', async () => {
  const w = render()
  await w.get(toggle).trigger('click')
  await w.get(copy).setValue()
  for (const paths of [
    ['/a.zip', '/b.zip'],
    ['relative.zip'],
    ['/output.cram'],
    ['/folder/../b.zip'],
    ['//host/a.zip'],
    ['/a.zip\n'],
  ]) {
    await select(w, paths)
    expect(w.get('[role=alert]').text()).toContain('one authorized')
    expect(w.get<HTMLButtonElement>(start).element.disabled).toBe(true)
  }
  await select(w, ['/hidden/sample.zip'])
  expect(w.get<HTMLButtonElement>(start).element.disabled).toBe(false)
  await select(w, [])
  expect(w.get<HTMLButtonElement>(start).element.disabled).toBe(true)
  await select(w, ['/hidden/sample.zip'])
  await w.get(toggle).trigger('click')
  await w.get(toggle).trigger('click')
  expect(w.get<HTMLInputElement>('#verify-pack-original').element.checked).toBe(true)
  await w.get(copy).setValue()
  expect(w.get<HTMLButtonElement>(start).element.disabled).toBe(true)
  expect(mocks.post).not.toHaveBeenCalled()
})
it('passes the exact CRAM path privately once, locks the form and ignores a stale response after switching jobs', async () => {
  i18n.global.locale.value = 'zh-CN'
  const w = render(job('reads_cram'))
  await w.get(toggle).trigger('click')
  await w.get(copy).setValue()
  await select(w, ['D:\\secret\\copy.CRAM.crai'])
  expect(w.get<HTMLButtonElement>(start).element.disabled).toBe(true)
  const path = 'D:\\secret\\copy.CRAM'
  await select(w, [path])
  expect(w.text()).toContain('已选择 1 个文件')
  expect(w.html()).not.toContain('secret')
  let finish!: (value: { id: string }) => void
  mocks.post.mockReturnValue(
    new Promise((resolve) => {
      finish = resolve
    }),
  )
  await w.get(start).trigger('click')
  await w.get(start).trigger('click')
  await w.setProps({ job: job('reads_cram') })
  expect(w.get<HTMLButtonElement>(toggle).element.disabled).toBe(true)
  expect(w.get<HTMLButtonElement>(pick).element.disabled).toBe(true)
  expect(mocks.post).toHaveBeenCalledExactlyOnceWith('/api/v1/jobs', {
    kind: 'pack_verify',
    verification: { source_job_id: 'source', copy_path: path },
    client_request_id: 'key',
  })
  await w.setProps({ job: { ...job('reads_cram'), id: 'other' } })
  finish({ id: 'late' })
  await flushPromises()
  expect(w.find(start).exists()).toBe(false)
  expect(mocks.push).not.toHaveBeenCalled()
})
it.each([
  [403, 'Access denied'],
  [404, 'missing'],
  [409, 'byte count'],
  [500, 'not confirmed'],
] as const)('shows a safe %s error and no backend paths', async (status, text) => {
  const w = render()
  await w.get(toggle).trigger('click')
  mocks.post.mockRejectedValueOnce({ status, body: { message_en: '/secret/original.zip', detail: sha } })
  await w.get(start).trigger('click')
  await flushPromises()
  expect(w.get('[role=alert]').text()).toContain(text)
  expect(w.html()).not.toContain('secret')
  expect(w.html()).not.toContain(sha)
  expect(w.get<HTMLButtonElement>(start).element.disabled).toBe(false)
  expect(mocks.push).not.toHaveBeenCalled()
  await w.get(start).trigger('click')
  await flushPromises()
  expect(mocks.id).toHaveBeenCalledTimes(1)
  expect(mocks.push).toHaveBeenCalledOnce()
})

it('explains hard links without exposing the selected path and lets the user switch to the original', async () => {
  const w = render(job('reads_cram'))
  await w.get(toggle).trigger('click')
  await w.get(copy).setValue()
  await select(w, ['/private/hidden.cram'])
  mocks.post.mockRejectedValueOnce({
    status: 400,
    body: { code: 'SAME_FILE', detail: '/private/hidden.cram.crai' },
  })
  await w.get(start).trigger('click')
  await flushPromises()
  expect(w.get('[role=alert]').text()).toContain('separate copy')
  expect(w.html()).not.toContain('/private/')
  expect(mocks.push).not.toHaveBeenCalled()
  await w.get('input[value="original"]').setValue()
  expect(w.find('[role=alert]').exists()).toBe(false)
  await w.get(start).trigger('click')
  await flushPromises()
  expect(mocks.post.mock.calls.slice(-1)[0]?.[1].verification.copy_path).toBeNull()
})
