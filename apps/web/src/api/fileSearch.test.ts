// SPDX-License-Identifier: AGPL-3.0-only
import { beforeEach, expect, it, vi } from 'vitest'
import { createPinia } from 'pinia'
import { mount, flushPromises } from '@vue/test-utils'
import { i18n } from '../i18n'
import { useApp } from '../stores/app'
import PathPicker from '../components/PathPicker.vue'
import FilesView from '../views/FilesView.vue'
import ConvertView from '../views/ConvertView.vue'
import ToolsView from '../views/ToolsView.vue'
import VcfView from '../views/VcfWorkbenchView.vue'

const mocks = vi.hoisted(() => ({ get: vi.fn(), post: vi.fn() }))
vi.mock('./client', () => ({ api: mocks, errorText: String, requestId: () => 'request' }))
vi.mock('vue-router', () => ({
  useRoute: () => ({ query: { tab: 'builtin' } }),
  useRouter: () => ({ replace: vi.fn(), push: vi.fn() }),
}))
const term = 'sample-name?研究 & #/private.vcf'
const empty = { items: [], total: 0 }
function options() {
  return {
    global: {
      plugins: [createPinia(), i18n],
      stubs: {
        RouterLink: true,
        ClinvarBatch: true,
        VcfTransform: true,
        ToolRunnerModal: true,
        ResearchSpace: true,
      },
    },
  }
}
beforeEach(() => {
  vi.resetAllMocks()
  mocks.get.mockImplementation(async (path: string) => (path.includes('/files?') ? empty : []))
  mocks.post.mockResolvedValue(empty)
})

it.each([
  [ConvertView, 1],
  [ToolsView, 1],
  [VcfView, 2],
] as const)('searches via POST without leaking terms in URLs or error details %#', async (panel, count) => {
  const wrapper = mount(panel as typeof ConvertView, options())
  try {
    await flushPromises()
    const input = wrapper.get('form input')
    await input.setValue(term)
    mocks.post.mockRejectedValue(new Error(term))
    await wrapper.get('form').trigger('submit')
    await flushPromises()
    expect(mocks.post).toHaveBeenCalledTimes(count)
    for (const [url, body] of mocks.post.mock.calls) {
      expect(url).toBe('/api/v1/files/search')
      expect(body).toMatchObject({ search: term, page_size: 200 })
    }
    if (count === 2) expect(mocks.post.mock.calls.map(([, body]) => body.format)).toEqual(['vcf', 'vcf_gz'])
    expect(
      mocks.get.mock.calls.every(([url]) => !url.includes('search=') && !url.includes('sample-name')),
    ).toBe(true)
    expect(useApp().toasts.length).toBe(1)
    expect(useApp().toasts[0].text).not.toContain(term)
  } finally {
    wrapper.unmount()
  }
})

it('invalidates older file results during debounce and preserves numeric pagination and filters', async () => {
  vi.useFakeTimers()
  const w = mount(FilesView, options())
  try {
    await flushPromises()
    const input = w.get('input[type=search]')
    const [format, reference, sort] = w.findAll('select')
    await format.setValue('bam')
    await reference.setValue('matched')
    await sort.setValue('size')
    let finish!: (r: unknown) => void
    mocks.post.mockReturnValueOnce(
      new Promise((resolve) => {
        finish = resolve
      }),
    )
    await input.setValue(term)
    await vi.advanceTimersByTimeAsync(260)
    const [url, body, signal] = mocks.post.mock.calls[mocks.post.mock.calls.length - 1]
    expect(url).toBe('/api/v1/files/search')
    expect(body).toEqual({
      search: term,
      page: 1,
      page_size: 50,
      sort: 'size',
      format: 'bam',
      reference: 'matched',
    })
    await input.setValue('different')
    expect(signal.aborted).toBe(true)
    finish({
      items: [{ display_name: 'expired', format: 'bam', computed_depth: null, declared_depth: null }],
      total: 1,
    })
    await flushPromises()
    expect(w.text()).not.toContain('expired')
    mocks.post.mockRejectedValueOnce(new Error(term))
    await vi.advanceTimersByTimeAsync(260)
    expect(w.get('[role=alert]').text()).not.toContain(term)
    expect(mocks.get).not.toHaveBeenCalled()
  } finally {
    w.unmount()
    vi.useRealTimers()
  }
})

it('keeps directory paths in the POST body and prevents late discovery responses from overriding navigation', async () => {
  const dir = '/volume/敏感路径?private'
  const roots = { path: null, entries: [{ name: 'folder', is_dir: true, path: dir }] }
  mocks.post.mockResolvedValueOnce(roots).mockResolvedValueOnce({ path: dir, entries: [], parent: null })
  const w = mount(PathPicker, options())
  try {
    await flushPromises()
    await w.get('.entry').trigger('keydown.enter')
    await flushPromises()
    expect(mocks.post).toHaveBeenCalledWith('/api/v1/fs/browse', { path: dir }, expect.any(AbortSignal))
    let done!: (items: unknown[]) => void
    mocks.post
      .mockReturnValueOnce(
        new Promise((resolve) => {
          done = resolve
        }),
      )
      .mockResolvedValueOnce(roots)
    const buttons = w.findAll('.mb button')
    await buttons[1].trigger('click')
    await buttons[0].trigger('click')
    expect(mocks.post.mock.calls[2][2].aborted).toBe(true)
    done([{ path: 'late.vcf', name: 'late.vcf' }])
    await flushPromises()
    expect(w.text()).not.toContain('late.vcf')
    mocks.post.mockRejectedValueOnce(new Error(dir))
    await w.get('.entry').trigger('click')
    await flushPromises()
    expect(w.get('[role=alert]').text()).not.toContain(dir)
    expect(mocks.get).not.toHaveBeenCalled()
    for (const [url] of mocks.post.mock.calls) expect(url).toMatch(/^\/api\/v1\/fs\/(browse|discover)$/)
  } finally {
    w.unmount()
  }
})

it.each(['zh-CN', 'en'] as const)(
  'groups registration failures without exposing filenames or raw details (%s)',
  async (language) => {
    const previous = i18n.global.locale.value
    i18n.global.locale.value = language
    const w = mount(FilesView, {
      global: { ...options().global, stubs: { RouterLink: true, PathPicker: true, FileDrawer: true } },
    })
    try {
      await flushPromises()
      await w.get('.page-head .primary').trigger('click')
      const codes = [
        'NOT_FOUND',
        'PATH_FORBIDDEN',
        'FORBIDDEN',
        'FORMAT_UNSUPPORTED',
        'ENGINE_FAILED',
        'CONFLICT',
        term,
      ]
      const errors = codes.map((code) => ({
        path: term,
        error: { code, message_en: term, message_zh: term, detail: term },
      }))
      mocks.post.mockResolvedValueOnce({ registered: [{ id: 'registered' }], errors })
      w.getComponent(PathPicker).vm.$emit('pick', Array(8).fill(term))
      await flushPromises()
      const toasts = useApp().toasts
      expect(toasts.map((t) => t.kind)).toEqual(['ok', 'err'])
      expect(toasts[1].text).toContain(language === 'en' ? 'Failed registrations 7' : '登记失败 7')
      expect(toasts[1].text).toContain(language === 'en' ? 'Access denied 2' : '目录或访问权限受限 2')
      expect(toasts[1].text).not.toContain(term)
      mocks.post.mockRejectedValueOnce(new Error(term))
      w.getComponent(PathPicker).vm.$emit('pick', [term])
      await flushPromises()
      expect(toasts[2].text).not.toContain(term)
      expect(toasts[2].text).toContain(language === 'en' ? 'Refresh' : '刷新')
    } finally {
      w.unmount()
      i18n.global.locale.value = previous
    }
  },
)
