// SPDX-License-Identifier: AGPL-3.0-only
import type { ArtOptions } from './art'
import { cycleMs } from './artExport'

export type Draft = ArtOptions & { version: 1; portrait: boolean; resolution: '4K' | '8K'; phase: number }
const keys = [
  'version',
  'theme',
  'palette',
  'seed',
  'density',
  'members',
  'portrait',
  'resolution',
  'phase',
] as const
const validInt = (n: number, min: number, max: number) => Number.isSafeInteger(n) && min <= n && n <= max
export const maxBytes = 2048

// Build a fresh allowlisted object for both directions. Never serialize Vue state.
export function design(d: Draft): Draft {
  if (
    d.version !== 1 ||
    !['helix', 'galaxy', 'ring', 'minimal', 'family', 'stars'].includes(d.theme) ||
    !['aurora', 'sunset', 'jade', 'ice'].includes(d.palette) ||
    !validInt(d.seed, 0, 0x7ffffffe) ||
    !validInt(d.members, 2, 6) ||
    typeof d.portrait !== 'boolean' ||
    !['4K', '8K'].includes(d.resolution) ||
    !Number.isFinite(d.density) ||
    d.density < 0.5 ||
    d.density > 1.5 ||
    Math.abs(Math.round(d.density * 20) - d.density * 20) > 1e-9 ||
    !Number.isFinite(d.phase) ||
    d.phase < 0 ||
    d.phase >= 1
  )
    throw Error('Invalid design')
  return {
    version: 1,
    theme: d.theme,
    palette: d.palette,
    seed: d.seed,
    members: d.members,
    density: d.density,
    portrait: d.portrait,
    resolution: d.resolution,
    phase: d.phase,
  }
}
export async function openDesign(file: File) {
  if (file.size > maxBytes || !file.size) throw Error('Invalid size')
  const data = JSON.parse(await file.text())
  if (
    data === null ||
    typeof data !== 'object' ||
    Array.isArray(data) ||
    Object.keys(data).length !== keys.length ||
    !keys.every((key) => Object.prototype.hasOwnProperty.call(data, key))
  )
    throw Error('Unknown draft')
  return design(data as Draft)
}
export function saveDesign(d: Draft) {
  const file = new Blob([JSON.stringify(design(d), null, 2)], { type: 'application/json' })
  const url = URL.createObjectURL(file)
  try {
    const link = document.createElement('a')
    link.href = url
    link.download = 'GenomeDock-art-v1.json'
    link.click()
  } finally {
    window.setTimeout(() => URL.revokeObjectURL(url), 30000)
  }
}
export function frameTime(phase: number) {
  return Math.min(cycleMs - 1, Math.round(phase * cycleMs))
}
