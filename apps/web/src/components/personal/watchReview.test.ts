// SPDX-License-Identifier: AGPL-3.0-only
import { mount, flushPromises } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import { beforeEach, expect, it, vi } from 'vitest'
import { api, request } from '../../api/client'
import WatchReview from './WatchReview.vue'
import { localReport, downloadReport } from './localReport'
import { review, type ResponseData } from './watchReview'

vi.mock('../../api/client', () => ({ api: { post: vi.fn() }, request: vi.fn() }))
const send = vi.mocked(api.post)
it('only allows inert text, static styles, neutral filenames and isolated report elements', async () => {
  expect(() => localReport('title', false, '</style><script>alert(0)</script>')).toThrow()
  expect(() => localReport('title', false, '@import "data:text/css,body{}";')).toThrow()
  const input = '</title><img src=x onerror=alert(1)>&"'
  const { body, add, finish } = localReport(input, false, 'body{color:black}')
  expect(() => add(document.body, 'div')).toThrow()
  expect(() => add(body, 'script' as never)).toThrow()
  const el = add(body, 'p', input)
  expect(el.textContent).toEqual(input)
  expect(el.children).toHaveLength(0)
  expect(() => downloadReport(finish(), 'personal.html' as never)).toThrow()
  el.setAttribute('onclick', 'alert(1)')
  expect(() => finish()).toThrow()
})
const loads = vi.mocked(request)
beforeEach(() => vi.resetAllMocks())
const profiles = [
  { id: 'hidden', active: false, alias: 'Revoked' },
  { id: 'id-private', active: true, alias: 'Alias-private' },
  { id: 'other', active: true, alias: 'Next' },
]
const a = { assembly: 'GRCh38', date: '2026-04-10', sha256: 'a'.repeat(64) } as const
const b = { ...a, date: '2026-05-10', sha256: 'b'.repeat(64) }
const source = { ...a, assembly: 'GRCh37', sha256: 'c'.repeat(64) }
const evidence = {
  variation_id: 86,
  classification: 'Uncertain_significance',
  condition: 'A',
  conflicts: null,
  conflict: false,
  review: null,
}
const conflict = { ...evidence, classification: null, conflict: true, conflicts: 'Conflicting assertions' }
const row = {
  chr: 'chr1',
  pos: 101,
  reference: 'T',
  alt: 'G',
  status: 'ok',
  before: [evidence],
  after: [conflict],
} as const
const result: ResponseData = {
  assembly: a.assembly,
  from: a.sha256,
  to: b.sha256,
  rows: [
    { ...row, before: [evidence], after: [conflict] },
    { ...row, pos: 102, before: [evidence], after: [evidence] },
    { ...row, pos: 103, before: [], after: [] },
    { ...row, pos: 104, status: 'filtered', before: [], after: [] },
    { ...row, pos: 105, before: [], after: [evidence] },
  ],
}
const info = { assembly: a.assembly, favorite_count: result.rows.length }
async function panel(lang = 'en', attachTo?: HTMLElement) {
  send.mockResolvedValueOnce(profiles)
  const view = mount(WatchReview, {
    attachTo,
    global: { plugins: [createI18n({ legacy: false, locale: lang })], stubs: { RouterLink: true } },
  })
  await flushPromises()
  return view
}
async function choose(
  view: Awaited<ReturnType<typeof panel>>,
  meta: unknown = info,
  libraries = [a, b, source],
) {
  send.mockResolvedValueOnce(meta)
  loads.mockResolvedValueOnce(libraries)
  await view.get('#wr-profile').setValue('id-private')
  await flushPromises()
}
async function compare(view: Awaited<ReturnType<typeof panel>>, data: unknown = result) {
  send.mockResolvedValueOnce(data)
  await view.get('form').trigger('submit')
  await flushPromises()
}
it('counts by favorite, distinguishes unmatched from unsupported and one-sided evidence', () => {
  const x = review(result, a, b, 5)
  expect(x.counts).toEqual({ all: 5, changed: 2, same: 1, missing: 1, skipped: 1 })
  expect(x.rows[0].conflict).toBe('B')
  for (const status of ['filtered', 'unverified', 'not_called', 'unsupported', 'too_many'] as const) {
    const skipped = { ...result.rows[0], status, before: [], after: [] }
    expect(review({ ...result, rows: [skipped] }, a, b, 1).counts.skipped).toBe(1)
    expect(() => review({ ...result, rows: [{ ...skipped, after: [conflict] }] }, a, b, 1)).toThrow()
  }
})
it('labels the side with a conflict, including unchanged conflict or an unmatched side', async () => {
  const view = await panel('zh')
  try {
    await choose(view)
    await compare(view, {
      ...result,
      rows: [
        { ...result.rows[0], before: [conflict], after: [evidence] },
        { ...result.rows[1], before: [evidence], after: [conflict] },
        { ...result.rows[2], before: [conflict], after: [conflict] },
        result.rows[3],
        { ...result.rows[4], before: [conflict], after: [] },
      ],
    })
    expect(
      view.findAll('[data-review-row]').map((r) => (r.find('.flag').exists() ? r.get('.flag').text() : '')),
    ).toEqual(['A 标记冲突', 'B 标记冲突', '两版均标记冲突', '', 'A 标记冲突'])
  } finally {
    view.unmount()
  }
})
it.each(['replaced', 'new evidence', 'removed', 'revoked', 'offline'])(
  'refuses a stale download and clears the old review when %s',
  async (scenario) => {
    const view = await panel()
    const create = vi.fn()
    try {
      await choose(view)
      await compare(view)
      await view.get('#wr-filter-changed').trigger('click')
      await view.get('#wr-print').trigger('click')
      vi.stubGlobal('URL', { createObjectURL: create })
      if (scenario === 'revoked' || scenario === 'offline')
        send.mockRejectedValueOnce({
          status: scenario === 'revoked' ? 403 : 0,
          body: { detail: 'private-path' },
        })
      else {
        const rows = result.rows.slice()
        if (scenario === 'removed') rows.pop()
        if (scenario === 'replaced') rows[1] = { ...rows[1], pos: 109 }
        if (scenario === 'new evidence') rows[0] = { ...rows[0], after: [{ ...conflict, review: 'updated' }] }
        send.mockResolvedValueOnce({ ...result, rows })
      }
      await view.get('#wr-confirm').trigger('click')
      await flushPromises()
      expect(create).not.toHaveBeenCalled()
      expect(view.find('#wr-results').exists()).toBe(false)
      expect(view.find('#wr-confirm').exists()).toBe(false)
      expect(view.get('[role=alert]').text()).toContain(
        scenario === 'revoked' ? 'Access' : scenario === 'offline' ? 'Recheck failed' : 'results changed',
      )
      expect(view.text()).not.toContain('private-path')
      expect((view.get('#wr-profile').element as HTMLSelectElement).value).toBe('')
    } finally {
      vi.unstubAllGlobals()
      view.unmount()
    }
  },
)
it('uses cancel as the safe focus target and ignores late checks after Escape or a filter change', async () => {
  const host = document.createElement('div')
  document.body.append(host)
  const view = await panel('en', host)
  const create = vi.fn()
  try {
    await choose(view)
    await compare(view)
    vi.stubGlobal('URL', { createObjectURL: create })
    for (const cancel of ['escape', 'filter']) {
      await view.get('#wr-print').trigger('click')
      await flushPromises()
      expect(document.activeElement).toBe(view.get('#wr-cancel').element)
      let finish!: (data: unknown) => void
      send.mockImplementationOnce(
        () =>
          new Promise((resolve) => {
            finish = resolve
          }),
      )
      await view.get('#wr-confirm').trigger('click')
      expect(view.get('#wr-confirm').attributes('disabled')).toBeDefined()
      if (cancel === 'escape') {
        await view.get('#wr-cancel').trigger('keydown', { key: 'Escape' })
        await flushPromises()
        expect(document.activeElement).toBe(view.get('#wr-print').element)
      } else await view.get('#wr-filter-changed').trigger('click')
      expect(send.mock.calls[send.mock.calls.length - 1][2]?.aborted).toBe(true)
      finish(result)
      await flushPromises()
      expect(create).not.toHaveBeenCalled()
      expect(view.find('#wr-confirm').exists()).toBe(false)
    }
  } finally {
    vi.unstubAllGlobals()
    view.unmount()
    host.remove()
  }
})
it('rejects mixed sources, incomplete, duplicate, unsupported or oversized review payloads', () => {
  expect(() => review(result, a, b, 4)).toThrow()
  expect(() => review(result, a, a, 5)).toThrow()
  expect(() => review(result, b, a, 5)).toThrow()
  expect(() => review({ ...result, assembly: 'GRCh37' }, a, b, 5)).toThrow()
  expect(() => review({ ...result, rows: [...result.rows, result.rows[0]] }, a, b, 6)).toThrow()
  for (const change of [
    { chr: 'a/b' },
    { pos: 0 },
    { reference: 'N' },
    { status: 'anything' },
    { after: Array(51).fill(evidence) },
  ]) {
    expect(() =>
      review({ ...result, rows: [{ ...result.rows[0], ...change }] } as ResponseData, a, b, 1),
    ).toThrow()
  }
})
it('only lists authorized profiles and queries explicitly with fixed routes and no personal URL', async () => {
  const view = await panel()
  try {
    expect(view.text()).not.toContain('Revoked')
    expect(send).toHaveBeenCalledTimes(1)
    await choose(view)
    expect(send.mock.calls[1].slice(0, 2)).toEqual([
      '/api/v1/profiles',
      { action: 'review_info', id: 'id-private' },
    ])
    expect(loads.mock.calls[0].slice(0, 2)).toEqual(['GET', '/api/v1/clinvar'])
    expect(view.findAll('#wr-from option')).toHaveLength(3)
    expect(send).toHaveBeenCalledTimes(2)
    await compare(view)
    expect(send.mock.calls[2].slice(0, 2)).toEqual([
      '/api/v1/profiles',
      { action: 'review_favorites', id: 'id-private', from: a.sha256, to: b.sha256 },
    ])
    expect(view.findAll('[data-review-row]')).toHaveLength(5)
    await view.get('#wr-filter-changed').trigger('click')
    expect(view.findAll('[data-review-row]')).toHaveLength(2)
    await view.get('[data-review-row="0"]').trigger('click')
    expect(view.text()).toContain('Conflicting assertions')
    await view.get('#wr-filter-skipped').trigger('click')
    await view.get('[data-review-row="3"]').trigger('click')
    expect(view.text()).toContain('FILTER')
    expect(view.text()).not.toContain('Conflicting assertions')
    await view.get('#wr-from').setValue(b.sha256)
    expect(view.find('#wr-results').exists()).toBe(false)
    expect(view.get('#wr-submit').attributes('disabled')).toBeDefined()
  } finally {
    view.unmount()
  }
})
it.each([
  { ...info, favorite_count: 0 },
  { ...info, favorite_count: 501 },
  { ...info, assembly: null },
])('blocks unavailable or excessive reviews (%o)', async (meta) => {
  const view = await panel()
  try {
    await choose(view, meta)
    await view.get('form').trigger('submit')
    expect(send).toHaveBeenCalledTimes(2)
    expect(loads).not.toHaveBeenCalled()
    expect(view.get('#wr-submit').attributes('disabled')).toBeDefined()
  } finally {
    view.unmount()
  }
})
it('accepts different hashes on the same date and clears details on authorization errors', async () => {
  const view = await panel()
  try {
    await choose(view, info, [a, { ...b, date: a.date }])
    expect(view.text()).toContain('same-day')
    expect(view.get('#wr-submit').attributes('disabled')).toBeUndefined()
    send.mockRejectedValueOnce({ status: 403, body: { detail: 'private path' } })
    await view.get('form').trigger('submit')
    await flushPromises()
    expect(view.get('[role=alert]').text()).toContain('Access')
    expect(view.text()).not.toContain('private')
    expect(view.find('#wr-results').exists()).toBe(false)
  } finally {
    view.unmount()
  }
})
it('cancels review and isolates late metadata and late review responses', async () => {
  const view = await panel()
  try {
    let finish!: (v: unknown) => void
    send.mockImplementationOnce(
      () =>
        new Promise((resolve) => {
          finish = resolve
        }),
    )
    await view.get('#wr-profile').setValue('other')
    await choose(view)
    expect(send.mock.calls[1][2]?.aborted).toBe(true)
    finish({ ...info, favorite_count: 0 })
    await flushPromises()
    expect(view.get('#wr-submit').attributes('disabled')).toBeUndefined()
    send.mockImplementationOnce(
      () =>
        new Promise((resolve) => {
          finish = resolve
        }),
    )
    await view.get('form').trigger('submit')
    await view.get('#wr-clear').trigger('click')
    expect(send.mock.calls[3][2]?.aborted).toBe(true)
    finish(result)
    await flushPromises()
    expect(view.find('#wr-results').exists()).toBe(false)
    expect((view.get('#wr-profile').element as HTMLSelectElement).value).toBe('')
  } finally {
    view.unmount()
  }
})

it.each(['zh', 'en'])(
  'downloads only the confirmed filter across pages as an inert print document (%s)',
  async (lang) => {
    const view = await panel(lang)
    const create = vi.fn((_blob: Blob) => 'blob:test')
    const revoke = vi.fn()
    const parser = new DOMParser()
    const click = vi.spyOn(HTMLAnchorElement.prototype, 'click').mockImplementation(() => {})
    const sensitive = '<img src="https://example.org/private" onerror="alert(1)">'
    const data = {
      ...result,
      rows: [
        result.rows[1],
        ...Array.from({ length: 13 }, (_, i) => ({
          ...result.rows[0],
          pos: 201 + i,
          after: [{ ...conflict, condition: sensitive }],
        })),
      ],
    }
    try {
      await choose(view, { ...info, favorite_count: 14 })
      await compare(view, data)
      expect(view.findAll('[data-review-row]')).toHaveLength(12)
      await view.get('#wr-print').trigger('click')
      expect(view.get('#wr-confirm').text()).toContain('14')
      await view.get('#wr-filter-changed').trigger('click')
      expect(view.find('#wr-confirm').exists()).toBe(false)
      await view.get('#wr-print').trigger('click')
      expect(view.get('#wr-confirm').text()).toContain(lang === 'en' ? 'Changed' : '收录有变化')
      expect(view.get('#wr-confirm').text()).toContain('13')
      await view.get('#wr-cancel').trigger('click')
      expect(click).not.toHaveBeenCalled()
      await view.get('#wr-print').trigger('click')
      vi.stubGlobal('URL', { createObjectURL: create, revokeObjectURL: revoke })
      vi.useFakeTimers()
      send.mockResolvedValueOnce(data)
      await view.get('#wr-confirm').trigger('click')
      await flushPromises()
      expect(click).toHaveBeenCalledOnce()
      expect((click.mock.contexts[0] as unknown as HTMLAnchorElement).download).toBe('GenomeDock-Review.html')
      vi.advanceTimersByTime(1000)
      expect(revoke).toHaveBeenCalledWith('blob:test')
      vi.useRealTimers()
      vi.unstubAllGlobals()
      const html = await new Promise<string>((resolve, reject) => {
        const reader = new FileReader()
        reader.onload = () => resolve(String(reader.result))
        reader.onerror = () => reject(reader.error)
        reader.readAsText(create.mock.calls[0][0])
      })
      const doc = parser.parseFromString(html, 'text/html')
      expect(
        doc.querySelector('meta[http-equiv="Content-Security-Policy"]')?.getAttribute('content'),
      ).toContain("default-src 'none'")
      expect(doc.querySelector('script,iframe,img,link,form,a,object,[src],[href]')).toBeNull()
      expect(doc.documentElement.lang).toBe(lang === 'en' ? 'en' : 'zh-CN')
      expect(doc.querySelectorAll('tbody tr')).toHaveLength(13)
      expect(html).toContain('chr1:213')
      expect(html).not.toContain('chr1:102')
      expect(html).not.toMatch(/id-private|Alias-private|example\.org|onerror=/)
      expect(html).toContain(a.sha256)
      expect(html).toContain(b.sha256)
      expect(html).toContain(lang === 'en' ? 'Conflict in B' : 'B 标记冲突')
      expect(send).toHaveBeenCalledTimes(4)
      expect(send.mock.calls[3].slice(0, 2)).toEqual(send.mock.calls[2].slice(0, 2))
      expect(loads).toHaveBeenCalledOnce()
      await view.get('#wr-filter-skipped').trigger('click')
      expect(view.get('#wr-print').attributes('disabled')).toBeDefined()
    } finally {
      vi.useRealTimers()
      vi.unstubAllGlobals()
      click.mockRestore()
      view.unmount()
    }
  },
)
