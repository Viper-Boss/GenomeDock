// SPDX-License-Identifier: AGPL-3.0-only
import { createPinia } from 'pinia'
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { createMemoryHistory, createRouter } from 'vue-router'
import { i18n } from '../../i18n'
import DeliveryCheck from './DeliveryCheck.vue'
import type { FileRecord } from '../../api/types'

const mock = vi.hoisted(() => ({ request: vi.fn(), post: vi.fn() }))
vi.mock('../../api/client', () => ({ api: mock, request: mock.request, requestId: () => 'demo-request' }))
const original = i18n.global.locale.value
enableAutoUnmount(afterEach)
beforeEach(() => {
  i18n.global.locale.value = 'en'
  vi.resetAllMocks()
})
afterEach(() => {
  i18n.global.locale.value = original
})
const file = (id: string, format = 'fastq', values: Partial<FileRecord> = {}) =>
  ({
    id,
    format,
    path: '/private/sample-' + id + '.fq',
    display_name: 'private-sample.fq',
    exists: true,
    byte_size: 140,
    extension_mismatch: false,
    ...values,
  }) as FileRecord
const link = '.packing-link a'
async function inspect(files: FileRecord[]) {
  const router = createRouter({
    history: createMemoryHistory(),
    routes: [
      { path: '/personal', component: DeliveryCheck },
      { path: '/convert', component: { template: '<div/>' } },
    ],
  })
  await router.push('/personal')
  mock.request.mockImplementation(async (_: string, path: string) => {
    if (path.includes('files?')) return { items: files, total: files.length }
    if (path.endsWith('references')) return []
    const record = files.find((f) => path.endsWith('/' + encodeURIComponent(f.id)))
    return { file: record, index_candidates: [], matches: [] }
  })
  const view = mount(DeliveryCheck, { global: { plugins: [createPinia(), router, i18n] } })
  await flushPromises()
  expect(view.find(link).exists()).toBe(false)
  for (const box of view.findAll('.choice input')) await box.setValue(true)
  await view.get('.scope .primary').trigger('click')
  await flushPromises()
  return { view, router }
}
it('links each inspected FASTQ to packing by ID only, including gzip and duplicate names', async () => {
  const { view, router } = await inspect([file('a'), file('b', 'fastq_gz'), file('c', 'vcf')])
  const links = view.findAll(link)
  expect(links.map((a) => a.attributes('href'))).toEqual([
    '/convert?kind=reads_pack&file=a',
    '/convert?kind=reads_pack&file=b',
  ])
  expect(view.text()).toContain('Supplier checksum not verified')
  await links[1].trigger('click')
  await flushPromises()
  expect(router.currentRoute.value.fullPath).toBe('/convert?kind=reads_pack&file=b')
  expect(mock.post).not.toHaveBeenCalled()
})
it('does not suggest packing missing, empty, mislabeled or unidentifiable files', async () => {
  const { view } = await inspect([
    file('missing', 'fastq', { exists: false }),
    file('empty', 'fastq', { byte_size: 0 }),
    file('mismatch', 'fastq_gz', { extension_mismatch: true }),
    file('/private/sample.fq'),
  ])
  expect(view.findAll('article')).toHaveLength(4)
  expect(view.find(link).exists()).toBe(false)
  expect(mock.post).not.toHaveBeenCalled()
})
it('hides the shortcut while a supplied digest is invalid, unconfirmed or mismatched', async () => {
  const { view } = await inspect([file('a')])
  const digest = view.get('input.hash')
  await digest.setValue('bad')
  expect(view.find(link).exists()).toBe(false)
  await digest.setValue('a'.repeat(64))
  expect(view.find(link).exists()).toBe(false)
  mock.post.mockResolvedValue({
    id: 'checked',
    kind: 'sha256',
    input_file_id: 'a',
    state: 'completed',
    result: { sha256: 'b'.repeat(64) },
  })
  await view.get('article button').trigger('click')
  await flushPromises()
  expect(view.text()).toContain('Mismatch.')
  expect(view.find(link).exists()).toBe(false)
  await digest.setValue('b'.repeat(64))
  expect(view.find(link).exists()).toBe(true)
  expect(view.text()).toContain('Matches supplied digest')
  await digest.setValue('')
  await view.get('textarea').setValue('a'.repeat(64) + '  private-sample.fq')
  expect(view.find(link).exists()).toBe(false)
  expect(mock.post).toHaveBeenCalledOnce()
})

it('routes raw folders and reads separately without implicit files or posting, and hides shortcuts once a review starts', async () => {
  const { view, router } = await inspect([])
  const folder = view.get('[data-test=delivery-instrument]')
  const reads = view.get('[data-test=delivery-reads]')
  expect(folder.attributes('href')).toBe('/convert?kind=instrument_zip')
  expect(reads.attributes('href')).toBe('/convert?kind=reads_pack')
  expect(folder.text()).toContain('Optional reference fingerprint')
  expect(reads.text()).toContain('reference to create CRAM')
  await folder.trigger('click')
  await flushPromises()
  expect(router.currentRoute.value.fullPath).toBe('/convert?kind=instrument_zip')
  expect(mock.post).not.toHaveBeenCalled()
  const selected = await inspect([file('test')])
  expect(selected.view.find('[data-test=archive-options]').exists()).toBe(false)
  expect(mock.post).not.toHaveBeenCalled()
})
