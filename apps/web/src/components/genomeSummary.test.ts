// SPDX-License-Identifier: AGPL-3.0-only
import fontkit from '@pdf-lib/fontkit'
import { expect, it } from 'vitest'
import { report, html } from './qcExport'
import { summarize } from './genomeSummary'
import fontUrl from '../assets/qc-font.ttf?inline'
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
it('states the depth basis and never presents older bins as duplicate-free', () => {
  const jobs = sample()
  // 32 × 100 bases over 80 covered positions, next to 8× over all 400.
  expect(summarize(jobs)).toMatchObject({ depth: 8, covered_depth: 40, same_reads: false })
  expect(report(summarize(jobs)!, true).notes.join()).toContain('older result may include duplicates')
  jobs[2].result.depth_filter = '0x700'
  const s = summarize(jobs)!
  expect(s.same_reads).toBe(true)
  const notes = report(s, true).notes.join()
  expect(notes).toContain('like the mean depth, duplicate reads')
  expect(notes).toContain('covered positions: 40×')
  jobs[3].result.rows[0].cov_bases = jobs[3].result.rows[0].mean_depth = 0
  expect(summarize(jobs)).toMatchObject({ depth: 0, covered_depth: null })
})
it('uses only characters that the embedded PDF font can draw', () => {
  const font = fontkit.create(Uint8Array.from(atob(fontUrl.split(',')[1]), (c) => c.charCodeAt(0)))
  const jobs = sample()
  jobs[3].result.rows = Array.from({ length: 201 }, (_, i) => ({ name: 'c' + i, end: 9, mean_depth: 1, cov_bases: 9 }))
  for (const filter of [undefined, '0x700']) {
    jobs[2].result.depth_filter = filter
    const text = JSON.stringify(report(summarize(jobs)!, false))
    expect([...text].filter((c) => !font.hasGlyphForCodePoint(c.codePointAt(0)!))).toEqual([])
  }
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
