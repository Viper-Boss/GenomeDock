// SPDX-License-Identifier: AGPL-3.0-only
import type { DeliverySummary } from './deliveryReport'

type Check = Pick<DeliverySummary['entries'][number], 'number' | 'state' | 'reason'>
type Change = { before: Check; after: Check }

// One selection owns the numbering for its entire lifetime. Retain only
// categorical results, never the original lines or links back to the list.
export function rememberChecks(summary: DeliverySummary) {
  return {
    flagged: summary.flagged,
    files: summary.entries.map(({ number, state, reason }) => ({ number, state, reason })),
  }
}

function listedMatch(check: Check) {
  return check.state === 'match' && (check.reason === 'matched' || check.reason === 'manual_match')
}

export function compareChecks(saved: ReturnType<typeof rememberChecks>, current: DeliverySummary) {
  const lost: Change[] = []
  const remaining: Change[] = []
  const resolved: Change[] = []
  const stable: Change[] = []
  if (saved.files.length !== current.entries.length) return null
  for (let i = 0; i < current.entries.length; i++) {
    const before = saved.files[i]
    const after = current.entries[i]
    if (before.number !== after.number) return null
    // A missing list entry can leave a matching manual value behind. It
    // still needs attention even when the file's measured hash matches it.
    const change = { before, after }
    if (listedMatch(after)) {
      if (listedMatch(before)) stable.push(change)
      else resolved.push(change)
    } else if (listedMatch(before)) lost.push(change)
    else remaining.push(change)
  }
  return { open: lost.concat(remaining), lost: lost.length, resolved, stable }
}
