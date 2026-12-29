// SPDX-License-Identifier: AGPL-3.0-only
import { flushPromises, mount } from '@vue/test-utils'
import { expect, it, vi, beforeEach } from 'vitest'
import { i18n } from '../../i18n'
import { api, request } from '../../api/client'
import DepthStrip from './DepthStrip.vue'
import StudioView from '../../views/StudioView.vue'

vi.mock('vue-router', () => ({ useRoute: () => ({ query: {} }) }))
vi.mock('../../api/client', () => ({ api: { post: vi.fn() }, request: vi.fn(), errorText: String }))
const global = { plugins: [i18n], stubs: { RouterLink: true } }
beforeEach(() => vi.resetAllMocks())
it('drops a late scan from a previous chromosome, and clears stale results on failure', async () => {
  const props = { file: 'data', reference: 'reference', chr: 'chr1', center: 2200000, length: 2300000 }
  const view = mount(DepthStrip, { props, global })
  const tile = { start: 1, end: 99, depth: 0, uncovered: 99 }
  const send = vi.mocked(api.post)
  let finish!: (data: unknown) => void
  send
    .mockImplementationOnce(
      () =>
        new Promise((resolve) => {
          finish = resolve
        }),
    )
    .mockResolvedValueOnce([tile])
  await view.get('#scan-depth').trigger('click')
  expect(send.mock.calls[0][1]).toMatchObject({ chr: 'chr1', start: 1300001 })
  await view.setProps({ chr: 'chr2', center: 1, length: 99 })
  expect(send.mock.calls[0][2]?.aborted).toBe(true)
  await view.get('#scan-depth').trigger('click')
  finish([{ ...tile, depth: 350 }])
  await flushPromises()
  expect(send.mock.calls[1][1]).toMatchObject({ chr: 'chr2', start: 1 })
  await view.get('.tile').trigger('click')
  expect(view.emitted('pick')).toEqual([[tile]])
  send.mockRejectedValueOnce(new Error('Unavailable'))
  await view.get('#scan-depth').trigger('click')
  await flushPromises()
  expect(view.find('.tile').exists()).toBe(false)
  expect(view.get('[role=alert]').text()).toContain('Unavailable')
  view.unmount()
})
it('requires explicit loading, resets confirmation on selection and clears the report on return to the example', async () => {
  const steps = ['quickcheck', 'coverage', 'flagstat', 'stats'].map((job_id) => ({ job_id }))
  const wf = { id: 'run', template_id: 'genome_qc', state: 'completed', steps }
  const get = vi.mocked(request)
  get.mockImplementation(async (_, path) => {
    if (path.endsWith('workflows')) return [wf]
    if (path.endsWith('files/alignment')) return { file: { id: 'alignment', exists: false } }
    const kind = path.split('/').pop()
    const rows = ['chr1', 'chr2'].map((name) => ({
      name,
      end: 150,
      mean_depth: 8,
      cov_bases: 149,
      coverage_pct: 99.33,
    }))
    return { kind, state: 'completed', input_file_id: 'alignment', result: { passed: true, rows } }
  })
  const view = mount(StudioView, { global })
  await flushPromises()
  expect(get).toHaveBeenCalledTimes(1)
  expect(view.findAll('.chromosome-hit')).toHaveLength(24)
  await view.get('#studio-run').setValue(wf.id)
  await flushPromises()
  expect(view.findAll('.chromosome-hit')).toHaveLength(2)
  expect(view.find('#open-igv').exists()).toBe(false)
  expect(view.find('#studio-vcf').exists()).toBe(false)
  expect(view.get('#scene-svg').attributes('disabled')).toBeDefined()
  await view.get('#allow-scene').setValue(true)
  expect(view.get('#scene-svg').attributes('disabled')).toBeUndefined()
  await view.get('#studio-chr').setValue('chr2')
  expect(view.get('#scene-svg').attributes('disabled')).toBeDefined()
  await view.get('#studio-run').setValue('')
  await flushPromises()
  expect(view.findAll('.chromosome-hit')).toHaveLength(24)
  expect(view.find('.legend').exists()).toBe(false)
  expect(view.find('#allow-scene').exists()).toBe(false)
  expect(api.post).not.toHaveBeenCalled()
  view.unmount()
})
