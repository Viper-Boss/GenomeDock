// SPDX-License-Identifier: AGPL-3.0-only
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { createApp, nextTick } from 'vue'
import { createPinia } from 'pinia'
import VcfWorkbench from './VcfWorkbenchView.vue'
import { useApp } from '../stores/app'
import { useLive } from '../stores/live'
import { i18n } from '../i18n'
import type { About, FileRecord } from '../api/types'

const mocks = vi.hoisted(() => ({ get: vi.fn(), post: vi.fn(), push: vi.fn() }))
vi.mock('../api/client', () => ({ api: { get: mocks.get, post: mocks.post }, requestId: () => 'test-id', errorText: (e: unknown) => String(e) }))
vi.mock('vue-router', () => ({ useRouter: () => ({ push: mocks.push }), useRoute: () => ({query:{}}) }))
const fixture = { id: 'fixture', display_name: 'synthetic.vcf', format: 'vcf', exists: true, path_redacted: '…/synthetic.vcf', stats_json: null } as FileRecord
let host: HTMLDivElement
let mounted: ReturnType<typeof createApp>
const tick = async () => { await new Promise(resolve => setTimeout(resolve, 0)); await nextTick() }
const button = (text: string) => Array.from(host.querySelectorAll('button')).find(b => b.textContent?.trim() === text)!
const input = (placeholder: string) => host.querySelector<HTMLInputElement>(`input[placeholder="${placeholder}"]`)!
async function change(el: HTMLInputElement | HTMLSelectElement, value: string) {
  el.value = value
  el.dispatchEvent(new Event(el instanceof HTMLSelectElement ? 'change' : 'input', { bubbles: true }))
  await tick()
}

beforeEach(async () => {
  vi.clearAllMocks()
  mocks.get.mockImplementation(async (path: string) => path === '/api/v1/references'
    ? [{ id:'source', name:'Source', validation_status:'verified' }, { id:'target', name:'Target', validation_status:'verified' }, { id:'pending', validation_status:'pending' }]
    : path === '/api/v1/references/chains'
    ? [{id:'GRCh37_to_GRCh38', from:'GRCh37', to:'GRCh38', ready:false, bytes:285250}]
    : path === '/api/v1/tools/catalog'
    ? { backends:{jvm:{ok:true, version:'17.0'}}, runtimes:[{package:{id:'picard'}, engine:{ok:true}}] }
    : path === '/api/v1/clinvar'
    ? [{ date:'2026-01-01', assembly:'GRCh37', sha256:'a'.repeat(64), records:2 }] : path.includes('?')
    ? { items: path.includes('format=vcf&') ? [fixture] : [], total: path.includes('format=vcf&') ? 1 : 0 }
    : { file: fixture })
  mocks.post.mockResolvedValue({ id: 'job1', title: 'VCF', state: 'queued' })
  host = document.createElement('div')
  document.body.appendChild(host)
  const pinia = createPinia()
  mounted = createApp(VcfWorkbench).use(pinia).use(i18n)
  useApp(pinia).about = { engines: { samtools:{ok:true}, bcftools: { ok: true, version: '1.24' } } } as About
  i18n.global.locale.value = 'en'
  mounted.mount(host)
  await tick()
  await change(host.querySelector('select')!, 'fixture')
})
afterEach(() => { mounted.unmount(); host.remove() })

describe('VCF workbench interactions', () => {
  it('requires verified FASTA selections and resets the chain on a reference change', async () => {
    const start = button('Create normalized copy')
    const source = host.querySelector<HTMLSelectElement>('.transform select')!
    expect(source.options).toHaveLength(3)
    expect(start.disabled).toBe(true)
    await change(source, 'source')
    host.querySelector<HTMLInputElement>('.transform input[type=checkbox]')!.click()
    await tick()
    start.click()
    await tick()
    expect(mocks.post).toHaveBeenCalledWith('/api/v1/jobs', {
      kind:'vcf_normalize', file_id:'fixture', reference_id:'source', atomize:false, split_alt:true, output_dir:null, client_request_id:'test-id',
    })
    button('Lift over VCF').click()
    await tick()
    const target = host.querySelectorAll<HTMLSelectElement>('.transform select')[1]
    expect(target.options).toHaveLength(2)
    await change(target, 'target')
    expect(button('Create lifted VCF').disabled).toBe(true)
    expect(button('Choose chain').disabled).toBe(false)
    await change(source, 'target')
    expect(button('Choose chain').disabled).toBe(true)
  })
  it('permits only explicit public chain download and reuses its ID offline', async () => {
    button('Lift over VCF').click()
    await tick()
    const [source, target] = host.querySelectorAll<HTMLSelectElement>('.transform select')
    await change(source, 'source')
    await change(target, 'target')
    const app = useApp()
    app.usage = {offline:true} as NonNullable<typeof app.usage>
    await tick()
    expect(button('Download and use').disabled).toBe(true)
    expect(mocks.post).not.toHaveBeenCalled()
    app.usage.offline = false
    await tick()
    mocks.post.mockResolvedValueOnce({id:'GRCh37_to_GRCh38', ready:true})
    button('Download and use').click()
    await tick()
    expect(mocks.post).toHaveBeenCalledWith('/api/v1/references/chains/GRCh37_to_GRCh38', {})
    app.usage.offline = true
    await tick()
    button('Create lifted VCF').click()
    await tick()
    expect(mocks.post).toHaveBeenLastCalledWith('/api/v1/jobs', {
      file_id:'fixture', reference_id:'source', target_reference_id:'target', output_dir:null, client_request_id:'test-id',
      kind:'vcf_liftover', chain_id:'GRCh37_to_GRCh38',
    })
    await change(target, '')
    await change(target, 'target')
    expect(button('Create lifted VCF').disabled).toBe(true)
  })
  it('requires explicit assembly and submits local IDs only for annotation', async () => {
    const submit = button('Create annotated copy')
    expect(submit.disabled).toBe(true)
    const assembly = host.querySelector<HTMLSelectElement>('.batch select')!
    await change(assembly, 'GRCh38')
    expect(submit.disabled).toBe(true)
    await change(assembly, 'GRCh37')
    expect(submit.disabled).toBe(false)
    submit.click()
    await tick()
    expect(mocks.post).toHaveBeenCalledWith('/api/v1/jobs', {
      kind:'clinvar_annotate', file_id:'fixture', clinvar_assembly:'GRCh37', clinvar_sha256:'a'.repeat(64), output_dir:null, client_request_id:'test-id',
    })
  })
  it('exports all matching records with filters and normalizes empty QUAL', async () => {
    await change(input('chr1:10000-20000'), 'chr1:10-30')
    const qual = host.querySelector<HTMLInputElement>('input[type="number"]')!
    await change(qual, '30')
    mocks.post.mockResolvedValueOnce({ id: 'job0', title: 'VCF', state: 'completed' })
    button('Export filtered copy').click()
    await tick()
    expect(mocks.post).toHaveBeenLastCalledWith('/api/v1/jobs', expect.objectContaining({ vcf_options: expect.objectContaining({ min_qual: 30 }) }))
    await change(qual, '')
    button('Export filtered copy').click()
    await tick()
    expect(mocks.post).toHaveBeenCalledWith('/api/v1/jobs', expect.objectContaining({
      kind: 'vcf_filter', file_id: 'fixture', output_name: 'synthetic.filtered.vcf.gz', create_index: true,
      vcf_options: { region: 'chr1:10-30', variant_id: '', variant_type: 'all', pass_only: false, min_qual: null },
    }))
    expect(button('View / cancel task')).toBeTruthy()
    expect(host.textContent).toContain('Queued')
  })
  it('discards a stale preview after conditions change', async () => {
    let resolve!: (value: unknown) => void
    mocks.post.mockImplementationOnce(() => new Promise(r => { resolve = r }))
    button('Preview first 100').click()
    await tick()
    await change(input('rs123'), 'rs2')
    resolve({ rows: [{ chromosome: 'chr1', position: 10, id: 'stale-rs1', reference: 'A', alternate: 'G', filter: 'PASS' }], has_more: false })
    await tick()
    expect(host.textContent).not.toContain('stale-rs1')
    expect(host.querySelector('table')).toBeNull()
  })
  it('refreshes persisted statistics on file changes', async () => {
    mocks.get.mockResolvedValue({ file: { ...fixture, stats_json: { vcf: { computed_at: '2026-10-08', data: { counts: { 'number of records': 1234 }, transversions: 0, ti_tv: 0 } } } } })
    useLive().filesTick++
    await tick()
    expect(host.textContent).toContain('1,234')
    expect(host.textContent).toContain('2026-10-08')
  })
})
