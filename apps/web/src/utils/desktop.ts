// SPDX-License-Identifier: AGPL-3.0-only
// Bridge to the Tauri desktop shell. Every function degrades gracefully in a
// normal browser (NAS mode), where the server-side file browser is used.

export function isTauri(): boolean {
  return typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window
}

export async function backendInfo(): Promise<{ base_url: string; token: string }> {
  const { invoke } = await import('@tauri-apps/api/core')
  return invoke('backend_info')
}

export async function pickFiles(multiple = true, filters?: { name: string; extensions: string[] }[]): Promise<string[]> {
  const { open } = await import('@tauri-apps/plugin-dialog')
  const r = await open({ multiple, directory: false, filters })
  if (!r) return []
  return Array.isArray(r) ? r : [r]
}

export async function pickDirectory(): Promise<string | null> {
  const { open } = await import('@tauri-apps/plugin-dialog')
  const r = await open({ multiple: false, directory: true })
  return typeof r === 'string' ? r : null
}

export async function revealPath(path: string): Promise<void> {
  if (!isTauri()) return
  const { revealItemInDir } = await import('@tauri-apps/plugin-opener')
  await revealItemInDir(path)
}

export async function openExternal(url: string): Promise<void> {
  if (isTauri()) {
    const { openUrl } = await import('@tauri-apps/plugin-opener')
    await openUrl(url)
  } else {
    window.open(url, '_blank', 'noopener')
  }
}

/** Whether an installed Xunlei/Thunder client registered `thunder://` (Windows). */
export async function thunderAvailable(): Promise<boolean> {
  if (!isTauri()) return false
  try {
    const { invoke } = await import('@tauri-apps/api/core')
    return await invoke<boolean>('thunder_available')
  } catch {
    return false
  }
}
