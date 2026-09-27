import { describe, expect, it } from 'vitest'
import { bytes, duration, middle, percent } from './format'

describe('format', () => {
  it('formats IEC bytes', () => {
    expect(bytes(512)).toBe('512 B')
    expect(bytes(1536)).toBe('1.5 KiB')
    expect(bytes(3 * 1024 ** 3)).toBe('3.0 GiB')
    expect(bytes(null)).toBe('—')
  })
  it('formats durations and percent', () => {
    expect(duration(65)).toBe('01:05')
    expect(duration(3725)).toBe('1:02:05')
    expect(percent(0.653)).toBe('65.3%')
  })
  it('middle-truncates', () => {
    const s = 'GRCh38_full_analysis_set_plus_decoy_hla.fa.gz'
    expect(middle(s, 20).length).toBe(20)
    expect(middle('short.bam')).toBe('short.bam')
  })
})
