// SPDX-License-Identifier: AGPL-3.0-only
import { computed, onActivated, onBeforeUnmount, onDeactivated, ref, watch, type Ref } from 'vue'
import { api } from '../api/client'
import type { FileRecord, StorageSettings } from '../api/types'
import { useApp } from '../stores/app'

// Never resolve a relative, aliased or ambiguous path by guessing another
// destination. The server remains responsible for permissions and disk access.
function validDirectory(path: string) {
  if (!path || path !== path.trim() || /[\p{Cc}\p{Cf}\p{Zl}\p{Zp}\uFFFD]/u.test(path)) return false
  const windows = /^[a-z]:[\\/]/i.test(path)
  if (!windows && (!/^\/(?!\/)/.test(path) || path.includes('\\'))) return false
  const parts = path.slice(windows ? 3 : 1).split(/[\\/]/)
  return (
    !parts.some((part) => part === '..' || part === '.' || (windows && /[:*?"<>|]|[. ]$/.test(part))) &&
    new TextEncoder().encode(path).length <= 4096
  )
}

function parent(path: string) {
  if (!path || /[\\/]$/.test(path) || (path.startsWith('/') && path.includes('\\'))) return ''
  const slash = Math.max(path.lastIndexOf('/'), path.lastIndexOf('\\'))
  if (slash < 0) return ''
  return path.slice(0, slash === 0 || (slash === 2 && path[1] === ':') ? slash + 1 : slash)
}

// Mirror check_windows_output in reads.rs, counting UTF-16 units (including
// surrogate pairs) for the final index path and the longest staging name.
export function exceedsReadPath(path: string, name: string, cram: boolean) {
  if (!/^[a-z]:[\\/]/i.test(path)) return false
  const prefix = path.length + (/[\\/]$/.test(path) ? 0 : 1)
  const scratch = '.reads-part-xxxxxx/' + (cram ? 'target_reference_id.fa.fai' : 'result.zip')
  return prefix + scratch.length >= 260 || prefix + name.length + (cram ? 5 : 0) > 256
}

export function useReadTarget(first: Ref<FileRecord | null>, manual: Ref<string>, batch: Ref<boolean>) {
  const app = useApp()
  const active = ref(true)
  const configured = ref<string>()
  const loading = ref(false)
  const revealed = ref(false)
  const editing = ref(false)
  // Preserve the original batch input. Single-job paths appear only for
  // deliberate edits or inspection, never in placeholders or tooltips.
  const field = computed({
    get: () => ((batch.value || editing.value) && app.auth?.authenticated ? manual.value : ''),
    set: (value: string) => {
      if (app.auth?.authenticated) manual.value = value
    },
  })
  const enabled = computed(() => !!app.auth?.authenticated && active.value && !batch.value)
  const base = computed(() => (enabled.value && !manual.value ? first.value : null))
  const origin = computed(() => (manual.value ? 'manual' : configured.value ? 'settings' : 'first'))
  const output = computed(() => {
    if (!enabled.value || (!manual.value && configured.value === undefined)) return ''
    const value = manual.value || configured.value || parent(first.value?.path ?? '')
    return validDirectory(value) ? value : ''
  })
  let pending: AbortController | undefined
  function reset() {
    pending?.abort()
    pending = undefined
    configured.value = undefined
    loading.value = false
    revealed.value = false
  }
  async function load() {
    reset()
    if (!base.value) return
    loading.value = true
    const controller = new AbortController()
    pending = controller
    const timer = setTimeout(() => {
      if (pending === controller) reset()
    }, 12000)
    controller.signal.addEventListener('abort', () => clearTimeout(timer), { once: true })
    try {
      const settings = await api.get<StorageSettings>('/api/v1/settings/storage', controller.signal)
      if (!controller.signal.aborted && typeof settings?.output_dir === 'string')
        configured.value = settings.output_dir
    } catch {
      // A failed request cannot distinguish the global folder from R1's.
    } finally {
      clearTimeout(timer)
      if (pending === controller) {
        loading.value = false
        pending = undefined
      }
    }
  }
  // Do not fetch for paths as the user types, or for changes to a ZIP name,
  // thread count, R2 or reference. Only an empty single-job field needs a default.
  watch(base, load, { flush: 'sync', immediate: true })
  watch(
    [manual, first, enabled],
    () => {
      revealed.value = false
    },
    { flush: 'sync' },
  )
  watch(
    () => app.auth?.authenticated,
    (authenticated) => {
      if (!authenticated) {
        manual.value = ''
        editing.value = false
      }
    },
    { flush: 'sync' },
  )
  function hide() {
    active.value = false
    editing.value = false
    reset()
  }
  onBeforeUnmount(hide)
  onDeactivated(hide)
  onActivated(() => {
    active.value = true
  })
  return { output, origin, loading, revealed, field, editing, load }
}
