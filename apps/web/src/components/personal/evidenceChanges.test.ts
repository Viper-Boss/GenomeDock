// SPDX-License-Identifier: AGPL-3.0-only
import { mount, flushPromises } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import { expect, it, vi, beforeEach } from 'vitest'
import { api, request } from '../../api/client'
import EvidenceChanges from './EvidenceChanges.vue'
import {
  allele,
  evidenceDiff,
  snapshots,
  type Evidence,
  type EvidenceLocus,
  type Snapshot,
} from './evidenceChanges'

vi.mock('../../api/client', () => ({ request: vi.fn(), api: { post: vi.fn() } }))
beforeEach(() => vi.resetAllMocks())

const locus: EvidenceLocus = { assembly: 'GRCh38', chr: 'chr1', pos: 51, reference: 'a', alt: 'g' }
const previous: Snapshot = { assembly: 'GRCh38', date: '2026-01-01', sha256: 'a'.repeat(64) }
const latest: Snapshot = { ...previous, date: '2026-02-01', sha256: 'b'.repeat(64) }
const other: Snapshot = { ...latest, assembly: 'GRCh37', sha256: 'c'.repeat(64) }
const evidence: Evidence = {
  variation_id: 40,
  classification: 'Uncertain_significance',
  review: null,
  condition: 'A',
  conflict: false,
  conflicts: null,
}
const conflict: Evidence = { ...evidence, condition: 'B', conflict: true, conflicts: 'conflicting data' }

it('only offers distinct, addressable same-assembly snapshots in descending date order', () => {
  expect(snapshots([previous, other, previous, latest, { ...latest, sha256: 'bad' }], 'GRCh38')).toEqual([
    latest,
    previous,
  ])
  expect(snapshots([previous, other, latest], 'GRCh37')).toEqual([other])
})

it('matches literal alleles without coordinate shifts, multiallelic collapsing or symbolic guesses', () => {
  expect(allele(locus)).toEqual({
    assembly: 'GRCh38',
    chrom: 'chr1',
    pos: 51,
    reference: 'A',
    alternate: 'G',
  })
  for (const change of [
    { pos: 0 },
    { pos: 5.5 },
    { pos: 2 ** 32 },
    { chr: 'chr' },
    { chr: 'a/b' },
    { reference: 'G' },
    { alt: 'a,g' },
    { alt: '<DEL>' },
    { alt: 'G'.repeat(10001) },
  ]) {
    expect(allele({ ...locus, ...change })).toBeUndefined()
  }
})

it('tracks one-sided, changed and repeated Variation IDs without depending on row order', () => {
  const a = { ...evidence, variation_id: 2 }
  const b = { ...evidence, variation_id: 3 }
  expect(evidenceDiff([], [])).toEqual([])
  expect(evidenceDiff([a, evidence], [b, conflict]).map((x) => [x.id, x.state, x.changed])).toEqual([
    [2, 'onlyA', []],
    [3, 'onlyB', []],
    [40, 'changed', ['condition', 'conflicts']],
  ])
  expect(evidenceDiff([evidence, conflict], [conflict, evidence])[0].state).toBe('same')
  expect(evidenceDiff([evidence, evidence], [evidence])[0].state).toBe('changed')
  expect(
    evidenceDiff(
      [evidence, conflict],
      [
        { ...evidence, condition: 'B' },
        { ...conflict, condition: 'A' },
      ],
    )[0].state,
  ).toBe('changed')
  expect(() => evidenceDiff([], [{ ...evidence, variation_id: 0 }])).toThrow()
  expect(() => evidenceDiff([], Array(51).fill(evidence))).toThrow()
})
async function mountPanel(prefill?: EvidenceLocus, libraries = [latest, previous, other]) {
  vi.mocked(request).mockResolvedValueOnce(libraries)
  const view = mount(EvidenceChanges, {
    props: { locus: prefill },
    global: { plugins: [createI18n({ legacy: false, locale: 'en' })], stubs: { RouterLink: true } },
  })
  await flushPromises()
  return view
}
it('distinguishes same-day releases by hash and shows an absent classification as unknown', async () => {
  const sameDate = { ...previous, date: latest.date }
  const view = await mountPanel(locus, [sameDate, latest])
  try {
    expect(view.text()).toContain('same-day')
    await view.get('#ec-from').setValue(sameDate.sha256)
    await view.get('#ec-to').setValue(latest.sha256)
    const send = vi.mocked(api.post)
    send.mockResolvedValueOnce([{ ...evidence, classification: null }]).mockResolvedValueOnce([evidence])
    await view.get('form').trigger('submit')
    await flushPromises()
    expect(send.mock.calls.map(([, body]) => (body as Snapshot).sha256)).toEqual([
      sameDate.sha256,
      latest.sha256,
    ])
    const [a, b] = view.findAll('#ec-result .side')
    expect(a.text()).toContain(sameDate.sha256.slice(0, 10))
    expect(b.text()).toContain(latest.sha256.slice(0, 10))
    expect(a.get('dd').text()).toBe('Unknown')
    expect(b.get('dd').text()).toBe(evidence.classification)
    expect(a.get('dt.changed').text()).toBe('Classification')
  } finally {
    view.unmount()
  }
})
it('displays all 50 matches but withholds both sides if the API exceeds the cap', async () => {
  const view = await mountPanel(locus)
  try {
    const send = vi.mocked(api.post)
    send.mockResolvedValueOnce(Array(50).fill(evidence)).mockResolvedValueOnce([])
    await view.get('form').trigger('submit')
    await flushPromises()
    expect(view.findAll('#ec-result dl')).toHaveLength(50)
    send.mockResolvedValueOnce([evidence]).mockResolvedValueOnce(Array(51).fill(evidence))
    await view.get('form').trigger('submit')
    await flushPromises()
    expect(view.find('#ec-result').exists()).toBe(false)
    expect(view.get('[role=alert]').text()).toContain('50 matches')
    expect(view.find('#ec-export').exists()).toBe(false)
  } finally {
    view.unmount()
  }
})
it('exports only on fresh confirmation, with a neutral filename and allowlisted snapshot fields', async () => {
  const privateData = { profile_id: 'private-id', path: '/private-path', sample: 'private-sample' }
  const view = await mountPanel({ ...locus, ...privateData }, [{ ...previous, ...privateData }, latest])
  const create = vi.fn((_blob: Blob) => 'blob:example')
  const revoke = vi.fn()
  vi.stubGlobal('URL', { createObjectURL: create, revokeObjectURL: revoke })
  const click = vi.spyOn(HTMLAnchorElement.prototype, 'click').mockImplementation(() => {})
  try {
    expect(view.find('#ec-export').exists()).toBe(false)
    const send = vi.mocked(api.post)
    const compare = async () => {
      send.mockResolvedValueOnce([{ ...evidence, ...privateData }]).mockResolvedValueOnce([conflict])
      await view.get('form').trigger('submit')
      await flushPromises()
    }
    await compare()
    await view.get('#ec-export').trigger('click')
    expect(view.get('#ec-warning').text()).toContain('sensitive')
    await view.get('#ec-cancel').trigger('click')
    expect(view.find('#ec-confirm').exists()).toBe(false)
    await view.get('#ec-export').trigger('click')
    await view.get('#ec-pos').setValue('102')
    await compare()
    expect(view.find('#ec-confirm').exists()).toBe(false)
    await view.get('#ec-export').trigger('click')
    expect(create).not.toHaveBeenCalled()
    vi.useFakeTimers()
    await view.get('#ec-confirm').trigger('click')
    expect(click).toHaveBeenCalledOnce()
    const anchor = click.mock.contexts[0] as unknown as HTMLAnchorElement
    expect(anchor.download).toBe('GenomeDock-ClinVar.json')
    expect(anchor.href).toBe('blob:example')
    vi.advanceTimersByTime(1000)
    expect(revoke).toHaveBeenCalledWith('blob:example')
    vi.useRealTimers()
    const blob = create.mock.calls[0][0]
    expect(blob.type).toBe('application/json')
    const text = await new Promise<string>((resolve, reject) => {
      const reader = new FileReader()
      reader.onload = () => resolve(String(reader.result))
      reader.onerror = () => reject(reader.error)
      reader.readAsText(blob)
    })
    expect(text).not.toContain('private-')
    expect(JSON.parse(text)).toMatchObject({
      schema_version: 1,
      query: { assembly: 'GRCh38', chrom: 'chr1', pos: 102, reference: 'A', alternate: 'G' },
      snapshots: {
        A: { date: previous.date, sha256: previous.sha256 },
        B: { date: latest.date, sha256: latest.sha256 },
      },
      comparison: [
        {
          variation_id: 40,
          state: 'changed',
          changed_fields: ['condition', 'conflicts'],
          A: [evidence],
          B: [conflict],
        },
      ],
      notes: { en: expect.stringContaining('unknown'), zh: expect.stringContaining('仅供研究') },
    })
    expect(view.find('#ec-confirm').exists()).toBe(false)
    expect(send).toHaveBeenCalledTimes(4)
    expect(request).toHaveBeenCalledOnce()
  } finally {
    vi.useRealTimers()
    click.mockRestore()
    vi.unstubAllGlobals()
    view.unmount()
  }
})
it('keeps replacement results when an earlier locus request resolves late, clears on removal', async () => {
  const view = await mountPanel(locus)
  try {
    let finish!: (r: unknown) => void
    const send = vi.mocked(api.post)
    send
      .mockImplementationOnce(
        () =>
          new Promise((r) => {
            finish = r
          }),
      )
      .mockResolvedValueOnce([conflict])
      .mockResolvedValueOnce([{ ...evidence, variation_id: 77 }])
      .mockResolvedValueOnce([])
    await view.get('form').trigger('submit')
    await view.setProps({ locus: { ...locus, alt: 'T' } })
    expect(send).toHaveBeenCalledTimes(2)
    expect((view.get('#ec-alt').element as HTMLInputElement).value).toBe('T')
    await view.get('form').trigger('submit')
    await flushPromises()
    expect(view.find('[data-variation="77"]').exists()).toBe(true)
    finish([evidence])
    await flushPromises()
    expect(view.find('[data-variation="77"]').exists()).toBe(true)
    expect(view.find('[data-variation="40"]').exists()).toBe(false)
    await view.setProps({ locus: undefined })
    expect(view.find('#ec-result').exists()).toBe(false)
    expect((view.get('#ec-alt').element as HTMLInputElement).value).toBe('')
    expect(send).toHaveBeenCalledTimes(4)
  } finally {
    view.unmount()
  }
})
it('requires an explicit comparison and sends a fixed payload only to the local POST endpoint', async () => {
  const view = await mountPanel(locus)
  try {
    const send = vi.mocked(api.post)
    expect(send).not.toHaveBeenCalled()
    expect(view.findAll('#ec-from option')).toHaveLength(3)
    send.mockResolvedValueOnce([evidence]).mockResolvedValueOnce([conflict])
    await view.get('form').trigger('submit')
    await flushPromises()
    expect(send).toHaveBeenCalledTimes(2)
    for (const [i, db] of [previous, latest].entries()) {
      expect(send.mock.calls[i].slice(0, 2)).toEqual([
        '/api/v1/clinvar/query',
        { assembly: 'GRCh38', chrom: 'chr1', pos: 51, reference: 'A', alternate: 'G', sha256: db.sha256 },
      ])
    }
    expect(view.get('[data-variation="40"]').text()).toContain('Conflicting evidence')
    expect(view.get('#ec-result').text()).toContain(previous.sha256)
    await view.get('#ec-from').setValue(latest.sha256)
    expect(view.find('#ec-result').exists()).toBe(false)
    expect(view.get('#ec-submit').attributes('disabled')).toBeDefined()
    await view.get('#ec-build').setValue('GRCh37')
    expect((view.get('#ec-chr').element as HTMLInputElement).value).toBe('')
    expect(view.get('#ec-submit').attributes('disabled')).toBeDefined()
  } finally {
    view.unmount()
  }
})
it('clears pending queries on replacement and never displays one successful half as evidence', async () => {
  const view = await mountPanel()
  try {
    const send = vi.mocked(api.post)
    let finish!: (r: unknown) => void
    send
      .mockImplementationOnce(
        () =>
          new Promise((r) => {
            finish = r
          }),
      )
      .mockResolvedValueOnce([conflict])
    await view.setProps({ locus })
    await view.get('form').trigger('submit')
    await view.setProps({ locus: { ...locus, pos: 53 } })
    expect(send.mock.calls[0][2]?.aborted).toBe(true)
    finish([evidence])
    await flushPromises()
    expect(view.find('#ec-result').exists()).toBe(false)
    expect((view.get('#ec-pos').element as HTMLInputElement).value).toBe('53')
    send.mockResolvedValueOnce([evidence]).mockRejectedValueOnce(new Error('private path'))
    await view.get('form').trigger('submit')
    await flushPromises()
    expect(view.find('#ec-result').exists()).toBe(false)
    expect(view.get('[role=alert]').text()).not.toContain('private path')
    send.mockResolvedValueOnce([]).mockResolvedValueOnce([])
    await view.get('form').trigger('submit')
    await flushPromises()
    expect(view.get('#ec-result').text()).toContain('Evidence unknown')
    await view.get('#ec-clear').trigger('click')
    expect(view.find('#ec-result').exists()).toBe(false)
  } finally {
    view.unmount()
  }
})
