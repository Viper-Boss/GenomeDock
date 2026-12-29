// SPDX-License-Identifier: AGPL-3.0-only
import type { Evidence, EvidenceLocus as Locus } from './evidenceChanges'
export type { Locus }
export type Sequence = { chr: string; length: number; clinical: boolean }
export interface Allele {
  pos: number
  reference: string
  alt: string
  index: number
  gt: string
  kind: 'SNV' | 'MNV' | 'INDEL'
  zygosity: 'het' | 'hom' | 'hap'
  filter: string
  qual: number | null
  dp?: number | null
  gq?: number | null
  ref_depth?: number | null
  alt_depth?: number | null
  count: number | null
  conflict: boolean
  evidence: Evidence[]
}
export type CallSummary = {
  records: number
  missing: number
  unsupported: number
  reference_only: number
  total: number
  rows: Allele[]
}
export const pageSize = 50
export function position(value: string, length: number) {
  const raw = value.trim()
  if (!/^[0-9]+$/.test(raw)) return
  const n = Number(raw)
  if (Number.isSafeInteger(n) && Number.isSafeInteger(length) && n >= 1 && n <= length) return n
}
export function knownAssembly(assembly: string | null | undefined, seq?: Sequence) {
  if (seq?.clinical && (assembly === 'GRCh37' || assembly === 'GRCh38')) return assembly
}
export function comparison(
  assembly: string | null | undefined,
  seq: Sequence | undefined,
  pos: number | undefined,
  row: Allele,
): Locus | undefined {
  const build = knownAssembly(assembly, seq)
  if (
    !seq ||
    !build ||
    !/^[A-Za-z0-9_.-]{1,128}$/.test(seq.chr) ||
    seq.chr === 'chr' ||
    pos === undefined ||
    pos !== row.pos ||
    !Number.isSafeInteger(pos) ||
    pos < 1 ||
    !/^[ACGT]{1,100}$/.test(row.reference) ||
    !/^[ACGT]{1,100}$/.test(row.alt) ||
    row.reference === row.alt ||
    !Number.isSafeInteger(seq.length) ||
    row.reference.length > seq.length - pos + 1 ||
    !Number.isSafeInteger(row.index) ||
    row.index < 1 ||
    !/^\d+(?:[|/]\d+)?$/.test(row.gt) ||
    !row.gt.split(/[|/]/).some((n) => Number(n) === row.index)
  )
    return
  return { assembly: build, chr: seq.chr, pos, reference: row.reference, alt: row.alt }
}
export function atPosition(chr: string, pos: number, sha256: string, page: number) {
  return {
    chr,
    lo: pos,
    hi: pos,
    kind: '',
    zygosity: '',
    pass: false,
    min_qual: null,
    clinvar: sha256 || null,
    evidence: '',
    page,
  }
}
export function depthParts(row: Allele) {
  const a = row.ref_depth,
    b = row.alt_depth
  if (
    a == null ||
    b == null ||
    !Number.isSafeInteger(a) ||
    !Number.isSafeInteger(b) ||
    a < 0 ||
    b < 0 ||
    !Number.isSafeInteger(a + b) ||
    a + b === 0
  )
    return
  return { reference: (a / (a + b)) * 100, alternate: (b / (a + b)) * 100 }
}
