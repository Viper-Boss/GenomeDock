// SPDX-License-Identifier: AGPL-3.0-only
import { expect, test } from 'vitest'
import type { Job } from './api/types'
import { diagnostics } from './diagnostics'

test('legacy commands, logs, free text, identity and paths stay out of diagnostics', () => {
  const job = { id: 'private', kind: 'vcf_stats', state: 'failed', stage: 'private', error_code: 'ENGINE_FAILED',
    error_message: 'private sample', command_summary: 'stats /home/private.vcf', result: { sample: 'private' },
    params: { input: 'private' }, tool_versions: { path: 'private' } } as unknown as Job
  expect(JSON.parse(diagnostics(job, '0.1.3'))).toEqual({ kind: 'vcf_stats', state: 'failed', error: 'ENGINE_FAILED', version: '0.1.3' })
  expect(diagnostics({ ...job, error_code: '/home/private.vcf' })).not.toContain('private')
})
