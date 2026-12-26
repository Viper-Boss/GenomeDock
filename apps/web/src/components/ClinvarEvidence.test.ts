// SPDX-License-Identifier: AGPL-3.0-only
import { it, expect, vi } from 'vitest'
import { createApp, ref, nextTick, h } from 'vue'
import ClinvarEvidence from './ClinvarEvidence.vue'
import { i18n } from '../i18n'
const getRelease = vi.hoisted(() => vi.fn())
const post = vi.hoisted(() => vi.fn())
vi.mock('../api/client', () => ({
  api: { get: getRelease, post },
}))
it('links only compatible releases, splits ALT and discards stale evidence', async () => {
  getRelease.mockResolvedValueOnce([{ sha256: 'test', date: '2026-01-01', assembly: 'GRCh38' }])
  const assembly = ref<string | null>(null)
  const host = document.createElement('div')
  const app = createApp({
    render: () =>
      h(ClinvarEvidence, {
        chrom: 'chr1',
        start: 30,
        end: 50,
        assembly: assembly.value,
        variants: [{ start: 41, name: 'A→G,T' }],
      }),
  }).use(i18n)
  app.component('RouterLink', { template: '<span />' })
  app.mount(host)
  try {
    await vi.waitFor(() => expect(host.querySelector('select')).toBeTruthy())
    expect(host.querySelectorAll('.variants button')).toHaveLength(0)
    assembly.value = 'GRCh37'
    await nextTick()
    expect(host.querySelectorAll('.variants button')).toHaveLength(0)
    assembly.value = 'GRCh38'
    await nextTick()
    const buttons = host.querySelectorAll<HTMLButtonElement>('.variants button')
    expect(buttons).toHaveLength(2)
    let release!: (v: unknown) => void
    post.mockReturnValueOnce(
      new Promise((resolve) => {
        release = resolve
      }),
    )
    buttons[1].click()
    expect(post).toHaveBeenCalledExactlyOnceWith('/api/v1/clinvar/query', {
      sha256: 'test',
      assembly: 'GRCh38',
      chrom: 'chr1',
      pos: 42,
      reference: 'A',
      alternate: 'T',
    })
    assembly.value = null
    await nextTick()
    release([{ variation_id: 99, classification: 'stale' }])
    await nextTick()
    await nextTick()
    expect(host.textContent).not.toContain('stale')
    expect(host.querySelectorAll('.variants button')).toHaveLength(0)
  } finally {
    app.unmount()
  }
})

it('keeps an in-flight database list when the first map interval opens', async () => {
  const start = ref(1)
  let resolve!: (data: unknown[]) => void
  getRelease.mockReturnValueOnce(
    new Promise((done) => {
      resolve = done
    }),
  )
  const app = createApp({
    render: () => h(ClinvarEvidence, { chrom: 'chr1', start: start.value, end: 2000 }),
  }).use(i18n)
  app.component('RouterLink', { template: '<span />' })
  const host = document.createElement('div')
  app.mount(host)
  try {
    start.value = 101
    await nextTick()
    resolve([{ sha256: 'test', date: '2026-01-01', assembly: 'GRCh37' }])
    await vi.waitFor(() => expect(host.querySelector('select')?.textContent).toContain('GRCh37'))
  } finally {
    app.unmount()
  }
})
