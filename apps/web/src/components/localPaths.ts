// SPDX-License-Identifier: AGPL-3.0-only
// Syntax checks only. The service still resolves paths and verifies access.
export type LocalIssue = 'limit' | 'suffix' | 'path' | 'duplicate'

function invalidPart(part: string, windows: boolean) {
  if (!part || part === '.' || part === '..') return true
  if (!windows) return false
  return (
    /[:*?<>|]|[. ]$/.test(part) ||
    /^(?:con|prn|aux|nul|conin\$|conout\$|(?:com|lpt)[0-9¹²³]) *(?:\.|$)/i.test(part)
  )
}

export function localPaths(
  source: string | string[],
  windows: boolean,
  maximum: number,
  extensions: string[],
  directory: boolean,
): { paths: string[]; issue?: LocalIssue } {
  // One final newline can terminate the list. Keep any empty entries and
  // detect overflow before parsing, never return a valid-looking subset.
  const pasted = typeof source === 'string'
  const lines = pasted ? source.split(/\r?\n/, maximum + 2) : source
  if (pasted && lines.length > 1 && lines[lines.length - 1] === '') lines.pop()
  if (lines.length > maximum) return { paths: [], issue: 'limit' }
  const paths: string[] = []
  const seen = new Set<string>()
  for (const line of lines) {
    const path = pasted && line.startsWith('"') && line.endsWith('"') ? line.slice(1, -1) : line
    if (
      !path ||
      path.length > 32767 ||
      path !== path.trim() ||
      /["\p{Cc}\p{Cf}\p{Cs}\p{Zl}\p{Zp}\uFFFD]/u.test(path) ||
      (windows ? !/^[a-z]:[\\/]/i.test(path) : !/^\/(?!\/)/.test(path) || path.includes('\\'))
    )
      return { paths: [], issue: 'path' }

    const parts = path.slice(windows ? 3 : 1).split(/[\\/]/)
    if (directory && parts[parts.length - 1] === '') parts.pop()
    if (parts.some((part) => invalidPart(part, windows))) return { paths: [], issue: 'path' }
    const lower = path.toLowerCase()
    if (!directory && extensions.length && !extensions.some((ext) => lower.endsWith(ext)))
      return { paths: [], issue: 'suffix' }
    const key = windows ? lower.replace(/\//g, '\\') : path
    if (seen.has(key)) return { paths: [], issue: 'duplicate' }
    seen.add(key)
    paths.push(path)
  }
  return { paths }
}
