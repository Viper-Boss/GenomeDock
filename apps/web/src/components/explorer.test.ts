// SPDX-License-Identifier: AGPL-3.0-only
import { expect, it, vi } from 'vitest'
import { createApp, nextTick } from 'vue'
import { createPinia } from 'pinia'
import GeneSearch from './GeneSearch.vue'
import ChromosomeMap from './ChromosomeMap.vue'
import { useApp } from '../stores/app'
import { useLive } from '../stores/live'
import { i18n } from '../i18n'
import type { UsageStatus } from '../api/types'

const mock = vi.hoisted(() => ({ get: vi.fn(), post: vi.fn() }))
vi.mock('../api/client', () => ({ api: mock, requestId: () => 'request' }))
it('requests the pinned edition only on an explicit click, then refreshes the completed index', async () => {
  const pinia = createPinia()
  const app = createApp(GeneSearch, { reference: 'ref', modelValue: '' }).use(pinia).use(i18n)
  app.component('RouterLink', { template: '<span/>' })
  const state = useApp(pinia)
  state.usage = { offline: true } as UsageStatus
  const edition = { release: 'GENCODE v50', assembly: 'GRCh38', sha256: 'a'.repeat(64), bytes: 100, url: 'test' }
  let installed = false
  mock.get.mockImplementation(async (path: string) =>
    path.endsWith('genes') ? (installed ? [{ ...edition, id: 'index', reference_id: 'ref' }] : []) : edition,
  )
  mock.post.mockResolvedValueOnce({ id: 'update' })
  const host = document.createElement('div')
  app.mount(host)
  try {
    await vi.waitFor(() => expect(host.querySelector('.download-edition')).toBeTruthy())
    const button = host.querySelector<HTMLButtonElement>('.download-edition')!
    expect(button.disabled).toBe(true)
    button.click()
    expect(mock.post).not.toHaveBeenCalled()
    state.usage.offline = false
    await nextTick()
    button.click()
    button.click()
    await nextTick()
    expect(mock.post).toHaveBeenCalledExactlyOnceWith('/api/v1/jobs', {
      kind: 'gencode_update',
      reference_id: 'ref',
      client_request_id: 'request',
    })
    installed = true
    useLive(pinia).jobs.update = { state: 'completed', id: 'update', result: { id: 'index' } } as any
    await vi.waitFor(() => expect(host.querySelector('.download-edition')).toBeNull())
  } finally {
    app.unmount()
  }
})
it('discards a pending depth scan when the user selects a different chromosome', async () => {
  const rows = ['chr1', 'chr2'].map((name) => ({
    name,
    end: 50000,
    mean_depth: 15,
    cov_bases: 50000,
    coverage_pct: 100,
  }))
  const app = createApp(ChromosomeMap, { file: 'input', reference: 'ref', vcfs: [], rows }).use(i18n)
  const host = document.createElement('div')
  app.mount(host)
  try {
    host.querySelector<HTMLButtonElement>('button')!.click()
    await nextTick()
    let done!: (rows: unknown[]) => void
    mock.post.mockReturnValueOnce(
      new Promise((resolve) => {
        done = resolve
      }),
    )
    host.querySelector<HTMLButtonElement>('.region button')!.click()
    expect(mock.post).toHaveBeenLastCalledWith('/api/v1/genes/tiles', {
      file_id: 'input',
      reference_id: 'ref',
      chr: 'chr1',
      start: 1,
    })
    host.querySelectorAll<HTMLButtonElement>('.strip')[1].click()
    done([{ start: 1, end: 20000, depth: 15, uncovered: 0 }])
    await nextTick()
    await nextTick()
    expect(host.querySelector('.tiles')).toBeNull()
    expect(host.querySelector('.region')?.textContent).toContain('chr2')
  } finally {
    app.unmount()
  }
})
