// SPDX-License-Identifier: AGPL-3.0-only
// Eligible calls of one VCF: explicit 0/0 records, and records whose FILTER
// is "." because no filter was ever applied. Older servers do not send this.
export type Calls = { reference: number; unfiltered: number }

export function validCalls(calls: Calls, eligible: number) {
  return [calls?.reference, calls?.unfiltered].every(
    (n) => Number.isSafeInteger(n) && n >= 0 && n <= eligible,
  )
}

// A file that lists only variants has no 0/0 calls, apart from a few strays.
// Opposite homozygotes (0/0 against 1/1) are then missing, so a zero IBS0
// count says nothing about the samples.
export function variantOnly(calls: Calls | null | undefined, eligible: number) {
  return !!calls && eligible > 0 && calls.reference * 100 < eligible
}
