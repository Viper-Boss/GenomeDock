// SPDX-License-Identifier: AGPL-3.0-only
import type { About } from '../api/types'

export type DiagnosticLevel = 'basic' | 'engines'

const platforms = [
  'Docker', 'fnOS x86_64', 'fnOS aarch64',
  'windows x86_64 (desktop)', 'windows aarch64 (desktop)',
  'linux x86_64 (desktop)', 'linux aarch64 (desktop)',
  'macos x86_64 (desktop)', 'macos aarch64 (desktop)',
  'windows x86_64', 'windows aarch64', 'linux x86_64', 'linux aarch64', 'macos x86_64', 'macos aarch64',
]
const engines = ['samtools', 'bcftools', 'minimap2', 'bgzip', 'tabix', 'aria2c'] as const
const sources = ['bundled', 'managed', 'override', 'system']

function choice(value: unknown, allowed: string[]) {
  // Return a known literal, not a user-defined platform label or engine string.
  return allowed.find(option => option === value) ?? null
}
function flag(value: unknown) {
  return typeof value === 'boolean' ? value : null
}
function version(value: unknown, minimap = false) {
  if (typeof value !== 'string' || value.length > 24) return null
  const pattern = minimap ? /^\d{1,3}\.\d{1,3}-r\d{1,5}$/ : /^\d{1,3}\.\d{1,3}(?:\.\d{1,3})?$/
  return pattern.test(value) ? value : null
}

// Build a new object from primitives only. No serialization or redaction of
// stores, arbitrary engine names, event payloads, paths or log messages.
export function diagnosticBundle(about: About, offline: unknown, connected: unknown, level: DiagnosticLevel) {
  const schema = about.schema_version
  const basic = {
    format: 'GenomeDock.Diagnostics.1',
    app_version: version(about.version),
    mode: choice(about.mode, ['server', 'desktop']),
    database_schema: Number.isSafeInteger(schema) && schema > 0 && schema < 100_000 ? schema : null,
    offline_mode: flag(offline),
    event_stream_connected: flag(connected),
  }
  if (level !== 'engines') return JSON.stringify(basic, null, 2)
  const tools = engines.map(name => {
    const info = about.engines?.[name]
    if (info?.name !== name || typeof info.ok !== 'boolean') return { name, ok: null, version: null, source: null }
    return { name, ok: info.ok, version: version(info.version, name === 'minimap2'), source: choice(info.source, sources) }
  })
  return JSON.stringify({ ...basic, platform: choice(about.platform, platforms), engines: tools }, null, 2)
}
