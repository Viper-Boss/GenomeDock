// SPDX-License-Identifier: AGPL-3.0-only
import { onScopeDispose, watch, type Ref } from 'vue'
import { api } from './client'
import type { FileRecord } from './types'

interface Options {
  page_size: number
  page?: number
  format?: string
  sort?: string
  reference?: string
}
type FilePage = { items: FileRecord[]; total: number }

// Invalidate on edit, even during the debounce interval or before a manual
// submit. The same signal can cover both VCF and compressed VCF requests.
export function useFileSearch(term: Ref<string>) {
  let active: AbortController | undefined
  function cancel() {
    active?.abort()
    active = undefined
  }
  watch(term, cancel, { flush: 'sync' })
  onScopeDispose(cancel)
  return () => {
    cancel()
    active = new AbortController()
    const { signal } = active
    const search = term.value.trim()
    function list(options: Options) {
      // Only the initial, unfiltered lists have public URL parameters.
      // Never retry a failed private request via GET.
      if (
        !search &&
        !options.sort &&
        !options.reference &&
        (!options.format || options.format === 'vcf' || options.format === 'vcf_gz')
      ) {
        const params = new URLSearchParams()
        if (options.format) params.set('format', options.format)
        params.set('page_size', String(options.page_size))
        if (options.page) params.set('page', String(options.page))
        return api.get<FilePage>('/api/v1/files?' + params, signal)
      }
      return api.post<FilePage>('/api/v1/files/search', { ...options, search: search || undefined }, signal)
    }
    return { signal, list }
  }
}

export function searchError(locale: string) {
  return locale === 'en'
    ? 'Could not load files. Check access and try again.'
    : '文件列表读取失败，请检查访问权限后重试。'
}
