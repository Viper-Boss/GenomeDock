// SPDX-License-Identifier: AGPL-3.0-only
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { createPinia } from 'pinia'
import { nextTick } from 'vue'
import { i18n } from '../../i18n'
import { useApp } from '../../stores/app'
import type { Job, WorkflowRecord } from '../../api/types'
import AssistantResults from './AssistantResults.vue'
import { report as qcPreview } from '../qcExport'
import { runRecord, resultSummary, type ResultKind } from './results'

const api = vi.hoisted(() => ({ get: vi.fn(), post: vi.fn(), qc: vi.fn(), ws: vi.fn() }))
vi.mock('../../api/client', () => ({ api }))
vi.mock('../qcPdf', () => ({ pdf: api.qc }))
vi.mock('./resultPdf', () => ({ workspacePdf: api.ws }))
const report = '[data-test=assistant-run]'
const download = '[data-test=assistant-download]'
const original = i18n.global.locale.value
const stamp = '2026-10-01T12:00:00Z'
const privateValue = '/private/hidden-sample.bam'
const dashboard = {
  file_count: 4,
  completed_jobs: 7,
  active_jobs: 2,
  active_downloads: 0,
  verified_references: 2,
  registered_bytes: 2048,
  recent_jobs: [{ title: privateValue }],
  recent_files: [{ path: privateValue }],
}
function source(id: string, extra = '') {
  const steps = ['quickcheck', ...(extra ? [extra] : []), 'flagstat', 'stats', 'coverage']
  const input = id + '-input'
  const workflow = {
    id,
    template_id: 'genome_qc',
    state: 'completed',
    finished_at: stamp,
    title: privateValue,
    input_file_id: input,
    output_dir: privateValue,
    steps: steps.map((kind, i) => ({
      workflow_id: id,
      step_index: i,
      tool_id: kind,
      job_id: id + '-' + kind,
      state: 'completed',
      label: privateValue,
    })),
  } as WorkflowRecord
  const values: Record<string, unknown> = {
    quickcheck: { passed: true, exit_code: 0 },
    flagstat: {
      'QC-passed reads': { primary: 3, 'primary mapped': 3, 'primary duplicates': 0 },
      'QC-failed reads': { primary: 1, 'primary mapped': 0, 'primary duplicates': 0 },
    },
    stats: { depth_bins: [1, 1, 1, 1, 5, 1], 'average quality': 35 },
    coverage: {
      rows: [
        { name: privateValue, end: 100, cov_bases: 80, mean_depth: 36 },
        { name: 'private', end: 300, cov_bases: 0, mean_depth: 0 },
      ],
    },
    realign: { output_file_id: id + '-output' },
  }
  const jobs = steps.map((kind, i) => ({
    id: id + '-' + kind,
    kind,
    state: 'completed',
    finished_at: stamp,
    title: privateValue,
    input_file_id: extra === 'realign' && i > 1 ? id + '-output' : input,
    result: values[kind],
    tool_versions: { samtools: { version: '1.20 ' + privateValue } },
  })) as Job[]
  return { workflow, jobs }
}
function serve(...sources: ReturnType<typeof source>[]) {
  api.get.mockImplementation(async (url: string) => {
    if (url === '/api/v1/dashboard') return dashboard
    if (url === '/api/v1/workflows') return sources.map((s) => s.workflow)
    const job = sources.flatMap((s) => s.jobs).find((j) => url === '/api/v1/jobs/' + j.id)
    if (job) return job
    throw Error(privateValue)
  })
}
const click = vi.fn()
enableAutoUnmount(afterEach)
beforeEach(() => {
  vi.resetAllMocks()
  i18n.global.locale.value = 'en'
  vi.stubGlobal(
    'URL',
    class extends URL {
      static createObjectURL = vi.fn(() => 'blob:local')
      static revokeObjectURL = vi.fn()
    },
  )
  vi.spyOn(HTMLAnchorElement.prototype, 'click').mockImplementation(function (this: HTMLAnchorElement) {
    click(this.download)
  })
  api.qc.mockResolvedValue(new Blob(['qc']))
  api.ws.mockResolvedValue(new Blob(['workspace']))
})
afterEach(() => {
  expect(api.post).not.toHaveBeenCalled()
  expect(api.get.mock.calls.every(([url]) => /^\/api\/v1\//.test(url))).toBe(true)
  vi.unstubAllGlobals()
  vi.restoreAllMocks()
  i18n.global.locale.value = original
})
async function view(kind: ResultKind, jobId?: string, active = true) {
  const pinia = createPinia()
  const app = useApp(pinia)
  app.auth = { mode: 'server', setup_required: false, authenticated: true }
  const w = mount(AssistantResults, { props: { kind, jobId, active }, global: { plugins: [pinia, i18n] } })
  await flushPromises()
  return { w, app }
}
it('waits for explicit selection even with a single report, computes weighted charts and passes only IDs', async () => {
  serve(source('qc1'))
  const { w } = await view('qc_report')
  expect(api.get).toHaveBeenCalledTimes(1)
  expect(w.get<HTMLSelectElement>(report).element.value).toBe('')
  expect(w.find('.tiles').exists()).toBe(false)
  await w.get(report).setValue('qc1')
  await flushPromises()
  expect(w.emitted('selected')).toEqual([[''], ['qc1']])
  expect(w.html()).not.toContain('private')
  expect(w.get('.tiles').text()).toContain('9×')
  expect(w.get('.scope').text()).toContain('80 of 400')
  expect(w.get('.tiles').text()).toContain('20%')
  expect(w.get('.tiles').text()).toContain('75%')
  expect(w.findAll('.bar')).toHaveLength(6)
  await w.findAll('.bar')[4].trigger('click')
  expect(w.get('.annotation').text()).toContain('50.00%')
  await w.get('[data-test=assistant-sequences]').trigger('click')
  expect(w.find('.annotation').exists()).toBe(false)
  expect(w.findAll('.bar')).toHaveLength(2)
  await w.get('.bar').trigger('click')
  expect(w.get('.annotation').text()).toContain('80 / 100 bp')
  await w.get('[data-test=assistant-chart]').trigger('click')
  await w.get('[data-test=assistant-pdf]').trigger('click')
  expect(w.emitted('request')).toEqual([
    ['chart', 'qc1'],
    ['pdf', 'qc1'],
  ])
  expect(api.qc).not.toHaveBeenCalled()
  await w
    .findAll('button')
    .find((b) => b.text().includes('Quickcheck'))!
    .trigger('click')
  expect(w.emitted('inspect')).toEqual([['qc1-quickcheck']])
})
it.each(['index', 'realign'])(
  'accepts a job within the selected workflow with %s and exports an ordinal report',
  async (extra) => {
    serve(source('other'), source('chosen', extra))
    const { w } = await view('pdf', 'chosen-coverage')
    expect(w.emitted('selected')).toBeUndefined()
    expect((w.get(report).element as HTMLSelectElement).value).toBe('chosen')
    expect(api.get.mock.calls.every(([url]) => !url.includes('other'))).toBe(true)
    expect(api.qc).not.toHaveBeenCalled()
    await w.get(download).trigger('click')
    await vi.waitFor(() => expect(click).toHaveBeenCalledWith('GenomeDock-WGS-QC.pdf'))
    const payload = api.qc.mock.calls[0][0]
    expect(payload.rows[0][0]).toBe('1')
    expect(payload.bars).toHaveLength(6)
    expect(JSON.stringify(payload)).not.toMatch(/private|chosen|input|output|hidden-sample/)
  },
)
it('loads a specific older workflow directly and fails closed for an unrelated ID', async () => {
  const older = source('earlier')
  serve(older)
  api.get.mockResolvedValueOnce([]).mockResolvedValueOnce(older.workflow)
  const { w } = await view('chart', older.workflow.id)
  expect(w.find('.graph').exists()).toBe(true)
  api.get.mockResolvedValueOnce([]).mockResolvedValueOnce(older.workflow)
  await w.setProps({ jobId: 'unknown' })
  await flushPromises()
  expect(w.get('[role=alert]').text()).toContain('Could not verify')
  expect(w.find('.graph').exists()).toBe(false)
  expect(w.find('.tiles').exists()).toBe(false)
  expect(w.html()).not.toContain('private')
})
it.each(['../secret', 'constructor', '', 'a'.repeat(129)])('does not fetch malformed IDs %s', async (id) => {
  const { w } = await view('pdf', id)
  expect(w.find('[role=alert]').exists()).toBe(true)
  expect(api.get).not.toHaveBeenCalled()
  expect(w.find(download).exists()).toBe(false)
})
it('rejects cross-input, malformed, incomplete and substituted workflow data', () => {
  const { workflow, jobs } = source('chosen')
  const run = runRecord(workflow)!
  for (const patch of [
    { state: 'failed' },
    { id: 'wrong' },
    { input_file_id: 'wrong' },
    { kind: 'flagstat' },
    { result: { passed: 'true' } },
  ]) {
    expect(resultSummary(run, [{ ...jobs[0], ...patch } as Job, ...jobs.slice(1)])).toBeNull()
  }
  jobs[3].result.rows[0].end = 0
  expect(resultSummary(run, jobs)).toBeNull()
  workflow.steps[0].job_id = workflow.steps[1].job_id
  expect(runRecord(workflow)).toBeNull()
  expect(runRecord({ ...workflow, steps: [] })).toBeNull()
})
it('does not invent depth distributions or numeric values for missing data', async () => {
  const example = source('demo')
  example.jobs[2].result.depth_bins = [1, 2, 3, 4, 5, -1]
  example.jobs[2].result['average quality'] = -1
  serve(example)
  const { w } = await view('chart', 'demo')
  expect(w.get('[data-test=assistant-histogram]').attributes('disabled')).toBeDefined()
  expect(w.findAll('.bar')).toHaveLength(2)
  expect(w.findAll('dd')[6].text()).toBe('—')
})
it('distinguishes local counts from personal QC and only saves on a click', async () => {
  serve()
  i18n.global.locale.value = 'zh-CN'
  const { w } = await view('pdf')
  expect(w.text()).toContain('不含个人质控')
  expect(w.text()).toContain('2.0 KiB')
  expect(w.html()).not.toContain('hidden-sample')
  expect(api.ws).not.toHaveBeenCalled()
  await w.get(download).trigger('click')
  await vi.waitFor(() => expect(click).toHaveBeenCalledWith('GenomeDock-Workspace.pdf'))
  expect(JSON.stringify(api.ws.mock.calls)).not.toContain('private')
  expect(api.qc).not.toHaveBeenCalled()
  await w.get('[data-test=assistant-run-qc]').trigger('click')
  expect(w.emitted('request')).toEqual([['run_qc']])
})
it('keeps workspace statistics, file formats and successful checks distinct', async () => {
  serve()
  const { w } = await view('overview')
  expect(w.text()).toContain('Completed jobs')
  expect(w.html()).not.toContain('private')
  api.get.mockResolvedValueOnce({
    items: [
      { id: 'f', path: privateValue, display_name: privateValue, format: 'bam', exists: true, byte_size: 32 },
    ],
    total: 1,
  })
  await w.setProps({ kind: 'files' })
  await flushPromises()
  expect(w.text()).toContain('BAM')
  expect(w.html()).not.toContain('private')
  const job = source('qc').jobs[0]
  job.result.passed = false
  api.get.mockResolvedValueOnce({ items: [job], total: 1 })
  await w.setProps({ kind: 'jobs' })
  await flushPromises()
  expect(w.text()).toContain('Structure check failed')
  expect(w.html()).not.toContain('private')
  await w.get('.line button').trigger('click')
  expect(w.emitted('inspect')).toEqual([[job.id]])
  api.get.mockResolvedValueOnce({ ...job, id: 'wrong' })
  await w.setProps({ jobId: job.id })
  await flushPromises()
  expect(w.find('[role=alert]').exists()).toBe(true)
  expect(w.find('.line').exists()).toBe(false)
})
it('shows aggregate counts with no personal data when no completed QC workflow exists', async () => {
  serve()
  const { w } = await view('chart')
  expect(w.get('.scope').text()).toContain('No personal QC results')
  expect(w.findAll('.bar')).toHaveLength(5)
  expect(w.find('.tiles').exists()).toBe(false)
  expect(w.find(download).exists()).toBe(false)
  expect(w.find(report).exists()).toBe(false)
  expect(w.text()).not.toContain('Coverage')
  await w.setProps({ active: false })
  expect(w.text()).toBe('')
})
it('does not fall back to aggregate results or leak errors if a selected source is missing', async () => {
  serve(source('a'))
  const { w } = await view('pdf', 'missing')
  expect(w.get('[role=alert]').text()).toContain('Could not verify')
  expect(w.html()).not.toContain('private')
  expect(w.find(download).exists()).toBe(false)
  expect(api.get.mock.calls.some(([url]) => url.endsWith('/dashboard'))).toBe(false)
})
it('renders an actual synthetic QC PDF using the local WGS renderer', async () => {
  const { workflow, jobs } = source('run')
  const summary = resultSummary(runRecord(workflow)!, jobs)!
  const { pdf } = await vi.importActual<typeof import('../qcPdf')>('../qcPdf')
  const blob = await pdf(qcPreview(summary, false))
  expect(blob.type).toBe('application/pdf')
  expect(blob.size).toBeGreaterThan(1000)
}, 15000)
it('passes only safe totals to local PDF rendering, with a clear aggregate-only statement', async () => {
  const { workspacePdf } = await vi.importActual<typeof import('./resultPdf')>('./resultPdf')
  const drawn: string[] = []
  // jsdom does not implement canvas. Capture text and let the real PDF writer
  // embed a transparent 1px PNG in place of the rendered test page.
  const context = { scale: vi.fn(), fillRect: vi.fn(), fillText: (s: string) => drawn.push(s) }
  vi.spyOn(HTMLCanvasElement.prototype, 'getContext').mockReturnValue(
    context as unknown as CanvasRenderingContext2D,
  )
  vi.spyOn(HTMLCanvasElement.prototype, 'toDataURL').mockReturnValue(
    'data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=',
  )
  const { workspace } = await import('./results')
  const blob = await workspacePdf(
    workspace(dashboard as unknown as import('../../api/types').Dashboard),
    false,
  )
  expect(blob.type).toBe('application/pdf')
  expect(drawn.join(' ')).toContain('不含个人质控结果')
  expect(drawn.join(' ')).toContain('2.0 KiB')
  expect(drawn.join(' ')).not.toContain('private')
})
it('keeps the current workflow unavailable after a rejected change and lets the user recover', async () => {
  const a = source('first'),
    b = source('second')
  b.jobs[0].result.passed = false
  serve(a, b)
  const { w } = await view('pdf', 'first')
  await w.get(report).setValue('second')
  await flushPromises()
  expect(w.find('[role=alert]').exists()).toBe(true)
  expect(w.find(download).exists()).toBe(false)
  expect(w.emitted('selected')).toEqual([['']])
  await w.get(report).setValue('first')
  await flushPromises()
  expect(w.find(download).exists()).toBe(true)
  expect(w.emitted('selected')).toEqual([[''], [''], ['first']])
})
it('invalidates old HTTP responses, logout and delayed downloads', async () => {
  const a = source('a'),
    b = source('b')
  serve(a, b)
  const { w, app } = await view('pdf', undefined, false)
  expect(api.get).not.toHaveBeenCalled()
  await w.setProps({ active: true })
  await flushPromises()
  let late!: (j: Job) => void
  api.get.mockReturnValueOnce(
    new Promise<Job>((resolve) => {
      late = resolve
    }),
  )
  await w.get(report).setValue('a')
  const signal = api.get.mock.calls[1][1] as AbortSignal
  await w.get(report).setValue('b')
  expect(signal.aborted).toBe(true)
  late(a.jobs[0])
  await flushPromises()
  expect(w.emitted('selected')).toEqual([[''], [''], ['b']])
  let finish!: (blob: Blob) => void
  api.qc.mockReturnValueOnce(
    new Promise<Blob>((resolve) => {
      finish = resolve
    }),
  )
  await w.get(download).trigger('click')
  await vi.waitFor(() => expect(api.qc).toHaveBeenCalledTimes(1))
  app.clearSession()
  await nextTick()
  finish(new Blob())
  await flushPromises()
  expect(w.find('.result').exists()).toBe(false)
  expect(click).not.toHaveBeenCalled()
})
