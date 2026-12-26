// SPDX-License-Identifier: AGPL-3.0-only
import { expect, it } from 'vitest'
import { report, html } from './qcExport'
import { summarize } from './genomeSummary'
import type { Job } from '../api/types'

function sample() {
  return [
    { kind: 'quickcheck', result: { passed: true } },
    {
      kind: 'flagstat',
      result: {
        'QC-passed reads': { primary: 8, 'primary mapped': 7, 'primary duplicates': 2 },
        'QC-failed reads': { primary: 2, 'primary mapped': 1, 'primary duplicates': 0 },
      },
    },
    { kind: 'stats', result: { 'average quality': 36, depth_bins: [1, 2, 3, 4, 5, 6] } },
    {
      kind: 'coverage',
      result: {
        rows: [
          { name: 'chr1', end: 100, mean_depth: 32, cov_bases: 80 },
          { name: 'chr2', end: 300, mean_depth: 0, cov_bases: 0 },
        ],
      },
    },
  ].map((j) => ({ ...j, state: 'completed', input_file_id: 'a' })) as Job[]
}

it('weights all reference bases and counts both QC groups', () => {
  expect(summarize(sample())).toMatchObject({
    primary: 10,
    depth: 8,
    breadth_percent: 20,
    mapped_percent: 80,
    duplicate_percent: 20,
    quality: 36,
    length: null,
  })
})
it('does not fabricate ratios or claim that duplicates are absent', () => {
  const jobs = sample()
  jobs[1].result = { 'QC-passed reads': { primary: 0 }, 'QC-failed reads': { primary: 0 } }
  expect(summarize(jobs)).toMatchObject({ primary: 0, mapped_percent: null, duplicate_percent: null })
})
it('rejects a failed structure check or mismatched input files', () => {
  const jobs = sample()
  jobs[0].result.passed = false
  expect(summarize(jobs)).toBeNull()
  jobs[0].result.passed = true
  jobs[1].input_file_id = 'unrelated'
  expect(summarize(jobs)).toBeNull()
})
it('requires the registered realignment output for downstream QC', () => {
  const jobs = sample()
  jobs[0].input_file_id = 'source'
  jobs.push({
    kind: 'realign',
    state: 'completed',
    input_file_id: 'source',
    result: { output_file_id: 'a' },
  } as Job)
  expect(summarize(jobs)?.depth).toBe(8)
  jobs[4].result.output_file_id = 'another'
  expect(summarize(jobs)).toBeNull()
})

it('keeps identifiers and markup out of standalone reports and discloses limits', () => {
  const s = summarize(sample())!
  s.rows = Array(201).fill({ ...s.rows[0], name: '<script>secret</script>' })
  s.samtools = 'private/path'
  s.finished = 'secret'
  s.histogram = null
  const data = report(s, true)
  expect(data.rows).toHaveLength(200)
  expect(data.limit).toContain('200')
  expect(data.bars).toEqual([])
  const content = html(data)
  expect(content).toContain("default-src 'none'")
  expect(content).not.toMatch(/secret|private|script>|https?:|NaN/)
  expect(html(report(s, false))).toContain('序列覆盖')
})
