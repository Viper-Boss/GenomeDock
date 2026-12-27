<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { computed, onActivated, onBeforeUnmount, onDeactivated, onMounted, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRouter } from 'vue-router'
import {
  ArrowRight,
  Check,
  Eye,
  EyeOff,
  ListPlus,
  Layers,
  Dna,
  FileArchive,
  FileText,
  FolderOpen,
  HardDrive,
  Library,
  Play,
  RefreshCw,
  Search,
  ShieldCheck,
} from 'lucide-vue-next'
import { api, requestId, type ApiError } from '../api/client'
import { searchError, useFileSearch } from '../api/fileSearch'
import type { FileDetail, FileRecord, Job, ReferenceRecord } from '../api/types'
import { minimapVersion, useAlignmentEngines } from '../utils/alignmentEngines'
import { useApp } from '../stores/app'
import { useLive } from '../stores/live'
import { bytes, num } from '../utils/format'
import PathPicker from './PathPicker.vue'
import ReadBatch from './ReadBatch.vue'
import ReadBatchGuard from './ReadBatchGuard.vue'
import {
  MAX_READ_BATCH,
  folderNumbers,
  readFolder as folder,
  usableBatchInput,
  validId,
  type ReadBatchDraft,
} from './readBatch'
import ArchiveNameHint from './ArchiveNameHint.vue'
import { exceedsReadPath, useReadTarget } from './readTarget'
import ArchiveSpace from './ArchiveSpace.vue'
import { recordedFastaBytes, type ArchiveSpaceItem } from './archiveSpace'
import PackPaths from './PackPaths.vue'
import PackReference from './PackReference.vue'
import { isDeliveryPair } from './personal/delivery'
import { actionId, actionReceipt } from './assistant/action'

const props = defineProps<{
  initialFile?: string
  initialMate?: string
  initialReference?: string
  embedded?: 'reads_zip' | 'reads_cram'
}>()
const emit = defineEmits<{
  busy: [value: boolean]
  submitted: [id: string]
  context: [fileIds: string[], referenceId?: string]
}>()
const { t, locale } = useI18n()
const en = computed(() => locale.value === 'en')
const app = useApp()
const live = useLive()
const router = useRouter()
const mode = ref<'reads_zip' | 'reads_cram'>(props.embedded ?? 'reads_zip')
const cram = computed(() => mode.value === 'reads_cram')
const layout = ref<'single' | 'paired' | ''>('')
const paired = computed(() => layout.value === 'paired')
const first = ref<FileRecord | null>(null)
const second = ref<FileRecord | null>(null)
const term = ref('')
const beginSearch = useFileSearch(term)
const matches = ref<FileRecord[]>([])
const limited = ref(false)
const loading = ref(false)
const searchFailed = ref(false)
const stale = ref(false)
const initialLoading = ref(false)
const pairPrefilled = ref(false)
const pairRejected = ref(false)
const checking = ref(false)
const importing = ref(false)
const registering = ref(false)
const importNote = ref('')
const reveal = ref(false)
const references = ref<ReferenceRecord[]>([])
const choosingReference = ref(false)
const refsFailed = ref(false)
const loadingRefs = ref(true)
const referenceId = ref(props.embedded && actionId(props.initialReference) ? props.initialReference : '')
const reference = computed(() => references.value.find((r) => r.id === referenceId.value))
const {
  engines,
  ready: enginesReady,
  status: toolStatus,
  guidance,
  loading: checkingEngines,
  reprobe,
} = useAlignmentEngines(() => cram.value)
const threads = ref(0)
const directory = ref('')
const picking = ref(false)
const names = ref({ reads_zip: '', reads_cram: '' })
const consent = ref(false)
const zipConsent = ref(false)
const pairChecked = ref(false)
const busy = ref(false)
if (props.embedded) watch(busy, value => emit('busy', value), { flush: 'sync' })
const errorCode = ref('')
// The ordinary single archive and CRAM forms keep their own submit path.
// No background pairing, no queue requests until the list is confirmed.
const batchMode = ref(false)
const {
  output: target,
  origin: targetOrigin,
  loading: loadingTarget,
  revealed: revealTarget,
  field: targetField,
  editing: editingTarget,
  load: retryTarget,
} = useReadTarget(first, directory, batchMode)
const targetLabel = computed(() => {
  if (targetOrigin.value === 'settings')
    return en.value ? 'Save to the global output folder' : '将保存到全局输出目录'
  if (targetOrigin.value === 'manual') return en.value ? 'Save to the chosen folder' : '将保存到手选目录'
  if (paired.value) return en.value ? 'Save beside R1' : '将保存到 R1 所在目录'
  return en.value ? 'Save beside the input' : '将保存到输入文件所在目录'
})
const batch = ref<InstanceType<typeof ReadBatch>>()
const batchHeading = ref<HTMLElement>()
const batchSending = ref(false)
const batchPending = ref(false)
const batchCandidates = ref<FileRecord[]>([])
const libraryUpdated = ref(false)
// After a library change only the ordering survives, never old file metadata.
const candidateOrder = ref<string[]>([])
const folderNumber = folderNumbers()
const formRevision = ref(0)
watch(
  [layout, referenceId, directory, () => names.value.reads_zip],
  () => {
    if (batchMode.value) formRevision.value++
  },
  { flush: 'sync' },
)
const maxInputs = MAX_READ_BATCH * 2
const added = ref(false)
const inList = (file: FileRecord) => !!batchMode.value && !!batch.value?.usedIds.has(file.id)
function leaveList() {
  batchMode.value = false
  batchSending.value = false
  batchPending.value = false
  batchCandidates.value = []
  libraryUpdated.value = false
  candidateOrder.value = []
  added.value = false
  names.value.reads_zip = ''
  clearInputs()
}
function afterAdd() {
  clearInputs()
  names.value.reads_zip = ''
  consent.value = false
  added.value = true
}
function openList() {
  batchHeading.value?.focus({ preventScroll: true })
  batchHeading.value?.scrollIntoView?.({ block: 'start', inline: 'nearest' })
}
function switchList() {
  if (batchPending.value || batchSending.value || busy.value || registering.value) return
  if (batchMode.value) leaveList()
  else batchMode.value = true
}
watch([first, second], () => {
  if (first.value || second.value) added.value = false
})
watch(cram, (value) => {
  revealTarget.value = false
  if (value && batchMode.value) leaveList()
})

let requestKey = ''
let submission: AbortController | undefined
// The manual form stays mounted behind the assistant. Do not share radio
// groups or label targets with it, even while that form is inert.
const prefix = props.embedded ? 'assistant-' : ''
let alive = true
let visible = true
let refsVersion = 0
let prefillRequest: AbortController | undefined
let resumePrefill = false
let checkVersion = 0
onBeforeUnmount(() => {
  alive = false
  submission?.abort()
  cancelPrefill()
})
onDeactivated(() => {
  visible = false
  resumePrefill = initialLoading.value || pairPrefilled.value
  cancelPrefill()
  reveal.value = false
  consent.value = false
  pairChecked.value = false
})
onActivated(() => {
  visible = true
  if (resumePrefill) {
    resumePrefill = false
    prefill()
  }
})
watch(() => app.auth?.authenticated, (authenticated) => {
  if (!authenticated && (initialLoading.value || pairPrefilled.value || resumePrefill)) clearInputs()
})

function usable(f: FileRecord) {
  if (props.embedded) return usableBatchInput(f) && actionId(f.id)
  return validId(f.id) && f.exists && f.byte_size > 0 && (f.format === 'fastq' || f.format === 'fastq_gz')
}
function same(a: FileRecord | null, b: FileRecord | null) {
  return !!a && !!b && (a.id === b.id || (!!a.path && a.path === b.path))
}
const mixedFolders = computed(
  () =>
    !!(
      paired.value &&
      first.value &&
      second.value &&
      (!folder(first.value) || folder(first.value) !== folder(second.value))
    ),
)
watch(
  [first, second, layout, mode],
  () => {
    pairChecked.value = false
    reveal.value = false
  },
  { flush: 'sync' },
)
const cramCompatible = (r: ReferenceRecord) =>
  Number.isSafeInteger(r.total_length) && r.total_length >= 1 && r.total_length <= 4_000_000_000
const invalidReference = computed(() => cram.value && !!reference.value && !cramCompatible(reference.value))
const options = computed(() => {
  const selected = [first.value, second.value].filter((f): f is FileRecord => !!f)
  const recent = batchMode.value && !term.value.trim()
  const latest = recent ? batchCandidates.value : []
  const all = new Map([...latest, ...matches.value, ...selected].map((f) => [f.id, f]))
  const preferred: FileRecord[] = []
  if (recent) {
    for (const id of candidateOrder.value) {
      const file = all.get(id)
      if (file) preferred.push(file)
      all.delete(id)
    }
  }
  const result = [...preferred, ...all.values()]
  return batchMode.value ? result.filter(usableBatchInput) : result
})
// Distinguish identical file names without exposing paths by default. Include only
// enough parent directories to disambiguate when explicitly requested.
const duplicates = computed(() => {
  const groups = new Map<string, FileRecord[]>()
  for (const file of options.value) {
    const key = file.display_name.normalize('NFKC').toUpperCase()
    const group = groups.get(key) ?? []
    group.push(file)
    groups.set(key, group)
  }
  const result = new Map<string, string>()
  for (const group of groups.values()) {
    if (group.length < 2) continue
    const dirs = group.map((file) => file.path?.split(/[\\/]/).filter(Boolean).slice(0, -1) ?? [])
    group.forEach((file, i) => {
      let label = folderLabel(file)
      if (reveal.value) {
        const parts = dirs[i]
        let depth = 1
        while (
          depth < parts.length &&
          dirs.some((other, j) => i !== j && other.slice(-depth).join('/') === parts.slice(-depth).join('/'))
        )
          depth++
        label += ' · …/' + parts.slice(-depth).join('/')
      }
      result.set(file.id, label)
    })
  }
  return result
})
function folderLabel(file: FileRecord) {
  return (en.value ? 'Folder #' : '目录 #') + folderNumber(folder(file))
}
function fileLabel(f: FileRecord) {
  const marker = duplicates.value.get(f.id) ?? (batchMode.value ? folderLabel(f) : '')
  return [marker, f.display_name, bytes(f.byte_size)].filter(Boolean).join(' · ')
}
function choose(e: Event, slot: 'first' | 'second') {
  if (registering.value) return
  const file = options.value.find((f) => f.id === (e.target as HTMLSelectElement).value) ?? null
  if (file && inList(file)) return
  forgetPair()
  if (slot === 'first') first.value = file
  else second.value = file
  stale.value = false
  importNote.value = ''
}
function clearInputs() {
  forgetPair()
  first.value = null
  second.value = null
  stale.value = false
  importNote.value = ''
  reveal.value = false
}
async function search() {
  const { list, signal } = beginSearch()
  const tick = live.filesTick
  loading.value = true
  searchFailed.value = false
  limited.value = false
  matches.value = []
  try {
    const pages = await Promise.all(['fastq', 'fastq_gz'].map((format) => list({ format, page_size: 200 })))
    if (signal.aborted || tick !== live.filesTick) return
    const records = pages.flatMap((p) => p.items)
    if (batchCandidates.value.length) {
      // A returned record takes precedence even if it is now unusable.
      const seen = new Map(records.map((file) => [file.id, file]))
      batchCandidates.value = batchCandidates.value
        .map((file) => seen.get(file.id) ?? file)
        .filter(usableBatchInput)
    }
    matches.value = records.filter(usable)
    limited.value = pages.some((p) => p.total > p.items.length)
  } catch {
    if (!signal.aborted && tick === live.filesTick) searchFailed.value = true
  } finally {
    if (!signal.aborted && tick === live.filesTick) loading.value = false
  }
}
watch(term, (_, __, cleanup) => {
  reveal.value = false
  matches.value = []
  loading.value = true
  searchFailed.value = false
  clearTimeout(debounce)
  debounce = window.setTimeout(search, 250)
  cleanup(() => clearTimeout(debounce))
})
let debounce: number | undefined
function submitSearch() {
  clearTimeout(debounce)
  search()
}
function updatedLibraryNote() {
  return en.value
    ? 'Library updated. Select files from the refreshed list or search by file name.'
    : '文件库已更新，请从刷新后的列表中选择，也可以按文件名搜索。'
}
async function register(paths: string[]) {
  if (!paths.length || registering.value || !alive) return
  // A non-empty pick replaces the previous inputs, even on a failed or
  // partial registration. A late route prefill cannot restore old reads.
  clearInputs()
  consent.value = false
  const cleared = en.value ? 'Previous file selection cleared. ' : '已清空原文件选择。'
  const multi = batchMode.value && !cram.value
  // Keep an explicit paired layout, but never let a previous single-end
  // choice silently discard one of two newly imported files.
  if (!multi && paths.length > 1 && layout.value === 'single') layout.value = ''
  batchCandidates.value = []
  libraryUpdated.value = false
  candidateOrder.value = []
  if (
    paths.length > (multi ? maxInputs : 2) ||
    paths.some((path) => !/\.(?:fastq|fq)(?:\.gz)?$/i.test(path))
  ) {
    if (multi) {
      importNote.value =
        cleared +
        (en.value
          ? 'Choose up to 24 FASTQ/FQ files, optionally gzipped.'
          : '每次最多选择 24 份 FASTQ、FQ 或其 .gz 文件。')
      return
    }
    importNote.value =
      cleared +
      (en.value
        ? 'Choose one or two FASTQ/FQ files, optionally gzipped.'
        : '请选择一到两份 FASTQ、FQ 或其 .gz 文件。')
    return
  }
  checkVersion++
  checking.value = false
  registering.value = true
  const tick = live.filesTick
  importNote.value = ''
  try {
    const data = await api.post<{ registered: FileRecord[]; errors: unknown[] }>('/api/v1/files/register', {
      paths,
    })
    if (!alive) return
    const available = [
      ...new Map(
        data.registered.filter(multi ? usableBatchInput : usable).map((file) => [file.id, file]),
      ).values(),
    ]
    const count = available.length
    const skipped = paths.length - count
    if (multi) {
      // A selection in batch mode never infers layout, sample, mate or order.
      candidateOrder.value = available.map((file) => file.id)
      if (tick === live.filesTick) batchCandidates.value = available
      else libraryUpdated.value = true
      added.value = false
      const summary = en.value
        ? `${count} files available at registration. ${skipped} unavailable or repeated.`
        : `登记时可用 ${count} 份，重复或不可用 ${skipped} 份。`
      importNote.value = summary + (en.value ? ' Assign each group manually.' : '请手动选择每组的文件。')
    } else if (count === 1 && paths.length === 1 && !data.errors.length) {
      first.value = available[0]
      importNote.value = en.value
        ? 'New file selected. Check the layout below.'
        : '已选中新文件，请核对读段类型。'
    } else if (count === 2 && !data.errors.length) {
      importNote.value =
        cleared +
        (en.value
          ? 'Two files available. For a pair, choose Paired and assign R1 and R2. Single-end packs only one file.'
          : '两份文件可用。如为双端，请选“双端”并手动指定 R1 和 R2。选“单端”只会打包一份文件。')
    } else {
      importNote.value =
        cleared +
        (en.value ? 'Registration incomplete. Unavailable files: ' : '登记不完整，不可用文件数：') +
        skipped
    }
    if (term.value) term.value = ''
    else submitSearch()
  } catch {
    if (alive && multi) submitSearch()
    if (alive)
      importNote.value =
        cleared +
        (en.value
          ? 'Registration not confirmed. Check the file library.'
          : '无法确认登记结果，请检查文件库。')
  } finally {
    if (alive) registering.value = false
  }
}
function cancelPrefill() {
  prefillRequest?.abort()
  prefillRequest = undefined
  initialLoading.value = false
}
function forgetPair() {
  cancelPrefill()
  resumePrefill = false
  pairPrefilled.value = pairRejected.value = false
}
function rejectPrefill() {
  clearInputs()
  if (props.initialMate !== undefined) {
    layout.value = ''
    pairRejected.value = true
  } else stale.value = true
}
function sameDeliveryFile(previous: FileRecord | null, next: FileRecord) {
  return (
    previous?.id === next.id &&
    previous.path === next.path &&
    previous.format === next.format &&
    previous.byte_size === next.byte_size &&
    previous.mtime === next.mtime &&
    previous.created_at === next.created_at &&
    previous.sha256?.toLowerCase() === next.sha256?.toLowerCase()
  )
}
function usableDeliveryRead(f: FileRecord): f is FileRecord & { sha256: string } {
  return (
    usableBatchInput(f) &&
    f.path.slice(folder(f).length) === f.display_name &&
    typeof f.sha256 === 'string' &&
    /^[a-f0-9]{64}$/i.test(f.sha256)
  )
}
async function prefill() {
  const { initialFile: id, initialMate: mate } = props
  const valid = (key: string) => validId(key) && /^[a-zA-Z0-9]/.test(key) && !(key in Object.prototype)
  if (!id || !valid(id) || (mate !== undefined && (!valid(mate) || id === mate))) return rejectPrefill()
  cancelPrefill()
  prefillRequest = new AbortController()
  const { signal } = prefillRequest
  const timeout = window.setTimeout(rejectPrefill, 30_000)
  signal.addEventListener('abort', () => clearTimeout(timeout), { once: true })
  const detail = (key: string) => api.get<FileDetail>('/api/v1/files/' + key, signal)
  initialLoading.value = true
  try {
    const [{ file }, other] = await Promise.all([detail(id), mate === undefined ? null : detail(mate)])
    if (signal.aborted) return
    if (file.id !== id || !usable(file)) return rejectPrefill()
    if (mate === undefined) {
      first.value = file
      return
    }
    const right = other?.file
    if (
      !right ||
      right.id !== mate ||
      !isDeliveryPair(file, right) ||
      !usableDeliveryRead(file) ||
      !usableDeliveryRead(right) ||
      file.sha256.toLowerCase() === right.sha256.toLowerCase()
    )
      return rejectPrefill()
    // Keep the original snapshots. A change to either end invalidates both.
    if (pairPrefilled.value) {
      if (!sameDeliveryFile(first.value, file) || !sameDeliveryFile(second.value, right)) rejectPrefill()
      return
    }
    layout.value = 'paired'
    first.value = file
    second.value = right
    pairPrefilled.value = true
  } catch {
    if (!signal.aborted) rejectPrefill()
  } finally {
    if (!signal.aborted) cancelPrefill()
  }
}
async function loadReferences() {
  const version = ++refsVersion
  refsFailed.value = false
  loadingRefs.value = true
  references.value = []
  try {
    const records = await api.get<ReferenceRecord[]>('/api/v1/references')
    if (alive && refsVersion === version)
      references.value = records.filter((r) => r.validation_status === 'verified')
  } catch {
    if (alive && refsVersion === version) refsFailed.value = true
  } finally {
    if (alive && refsVersion === version) loadingRefs.value = false
  }
}
onMounted(() => {
  if (props.initialFile !== undefined || props.initialMate !== undefined) prefill()
  search()
  loadReferences()
})
watch(
  () => live.filesTick,
  (_, __, cleanup) => {
    if (props.embedded) zipConsent.value = consent.value = false
    const version = ++checkVersion
    const fromRoute = initialLoading.value || pairPrefilled.value
    if (fromRoute && visible) prefill()
    checking.value = !fromRoute && !!(first.value || second.value)
    if (batchMode.value) {
      batchCandidates.value = []
      reveal.value = false
      matches.value = []
      loading.value = true
      if (candidateOrder.value.length) libraryUpdated.value = true
      // Registration publishes one files_changed per new file. Refresh both
      // formats once on completion, and coalesce any trailing notifications.
      if (registering.value) return
      const timer = window.setTimeout(() => refreshFiles(version), 150)
      cleanup(() => clearTimeout(timer))
      return
    }
    refreshFiles(version)
  },
)
async function refreshFiles(version: number) {
  if (!alive || version !== checkVersion) return
  submitSearch()
  if (initialLoading.value || pairPrefilled.value || resumePrefill) return
  await Promise.all(
    [first, second].map(async (slot) => {
      const picked = slot.value
      if (!picked) return
      if (validId(picked.id) && (!batchMode.value || usableBatchInput(picked))) {
        try {
          const { file } = await api.get<FileDetail>('/api/v1/files/' + encodeURIComponent(picked.id))
          if (
            usable(file) &&
            (!batchMode.value || usableBatchInput(file)) &&
            file.id === picked.id &&
            file.format === picked.format &&
            file.byte_size === picked.byte_size &&
            file.mtime === picked.mtime &&
            file.path === picked.path
          )
            return
        } catch {
          /* Missing or revoked files cannot be submitted. */
        }
      }
      if (alive && version === checkVersion && slot.value === picked) {
        slot.value = null
        stale.value = true
      }
    }),
  )
  if (alive && version === checkVersion) checking.value = false
}
watch(() => live.refsTick, loadReferences)
watch(layout, () => {
  if (pairPrefilled.value) forgetPair()
  second.value = null
}, { flush: 'sync' })
watch(pairChecked, () => {
  consent.value = false
  zipConsent.value = false
})

const selected = computed(() =>
  [first.value, paired.value ? second.value : null].filter((f): f is FileRecord => !!f),
)
if (props.embedded) {
  watch(
    [selected, reference, initialLoading, loadingRefs],
    () => {
      if (!alive || !visible || initialLoading.value || loadingRefs.value || busy.value) return
      emit('context', selected.value.map((f) => f.id), reference.value?.id)
    },
    { flush: 'post' },
  )
}
const complete = computed(
  () =>
    !!layout.value &&
    !!first.value &&
    (!paired.value || (!!second.value && !same(first.value, second.value))),
)
const total = computed(() => selected.value.reduce((sum, f) => sum + f.byte_size, 0))
const packing = ref<HTMLFieldSetElement>()
const missing = computed(() => {
  if (!layout.value)
    return { field: '.layout input', text: en.value ? 'Choose single-end or paired' : '确认单端或双端' }
  if (!first.value)
    return { field: '[data-test=read-first]', text: en.value ? 'Choose the input file' : '选择输入文件' }
  if (paired.value && !second.value)
    return { field: '[data-test=read-second]', text: en.value ? 'Choose R2' : '补充 R2 文件' }
  if (mixedFolders.value && !pairChecked.value)
    return { field: '[data-test=confirm-folders]', text: en.value ? 'Check both folders' : '核对两端目录' }
  if ((cram.value && !reference.value) || (referenceId.value && !reference.value) || invalidReference.value)
    return { field: '[data-test=pack-reference]', text: en.value ? 'Review the reference' : '核对参考基因组' }
  if (invalidName.value)
    return { field: '#assistant-pack-name', text: en.value ? 'Check the output name' : '检查输出文件名' }
  if (!target.value || pathTooLong.value)
    return { field: '#assistant-pack-dir', text: en.value ? 'Check the destination' : '检查输出目录' }
  return null
})
function goToMissing() {
  if (!visible || !missing.value) return
  const field = packing.value?.querySelector<HTMLElement>(missing.value.field)
  field?.focus({ preventScroll: true })
  field?.scrollIntoView?.({ block: 'nearest' })
}
const fastaBytes = computed(() => (reference.value ? recordedFastaBytes(reference.value) : null))
const estimate = computed(() => {
  if (!complete.value) return null
  if (!cram.value) return total.value + Math.ceil(total.value / 50) + 16 * 1024 ** 2
  if (fastaBytes.value === null || invalidReference.value) return null
  return (
    selected.value.reduce((sum, f) => sum + f.byte_size * (f.format === 'fastq_gz' ? 16 : 4), 0) +
    fastaBytes.value +
    128 * 1024 ** 2
  )
})
const suffix = computed(() => (cram.value ? '.cram' : '.zip'))
const defaultName = computed(
  () =>
    (first.value?.display_name.replace(/\.(fastq|fq)(\.gz)?$|\.gz$/i, '') ?? 'FASTQ') +
    '.reads' +
    suffix.value,
)
const name = computed(() => names.value[mode.value].trim())
const outputName = computed(() => name.value || defaultName.value)
const pathTooLong = computed(
  () => !!target.value && exceedsReadPath(target.value, outputName.value, cram.value),
)
// The backend caps each leaf at 200 UTF-8 bytes, including the index suffix.
const nameLimit = computed(() => (cram.value ? 195 : 200))
const tooLong = computed(() => new TextEncoder().encode(outputName.value).length > nameLimit.value)
const invalidName = computed(() => {
  const v = outputName.value
  return (
    !v.endsWith(suffix.value) ||
    v.includes('##idx##') ||
    v.length <= suffix.value.length ||
    tooLong.value ||
    /^-|[\\/:*?"<>|\x00-\x1f\x7f-\x9f]|^(?:con|prn|aux|nul|com[1-9]|lpt[1-9])\./i.test(v)
  )
})
const spaceItems = computed<ArchiveSpaceItem[]>(() => {
  if (
    batchMode.value ||
    !target.value ||
    pathTooLong.value ||
    !complete.value ||
    !first.value ||
    invalidName.value ||
    invalidReference.value ||
    ((cram.value || referenceId.value) && !reference.value)
  )
    return []
  return [
    {
      kind: mode.value,
      file_id: first.value.id,
      second_file_id: paired.value ? (second.value?.id ?? null) : null,
      reference_id: reference.value?.id ?? null,
      output_dir: target.value,
    },
  ]
})
const ready = computed(
  () =>
    !busy.value &&
    !initialLoading.value &&
    !checking.value &&
    !registering.value &&
    !importing.value &&
    !choosingReference.value &&
    complete.value &&
    (batchMode.value || (!!target.value && !pathTooLong.value)) &&
    (!mixedFolders.value || pairChecked.value) &&
    !invalidReference.value &&
    !invalidName.value &&
    !picking.value &&
    (!referenceId.value || !!reference.value) &&
    (!cram.value || (!!reference.value && enginesReady.value && consent.value)),
)
watch(
  [
    mode,
    layout,
    first,
    second,
    choosingReference,
    referenceId,
    reference,
    threads,
    directory,
    target,
    name,
    engines,
  ],
  () => {
    consent.value = false
    zipConsent.value = false
    requestKey = ''
    errorCode.value = ''
  },
)
const rowDraft = computed<ReadBatchDraft | null>(() => {
  if (!batchMode.value || cram.value || !ready.value || !first.value || estimate.value === null) return null
  return {
    first: first.value,
    second: paired.value ? second.value : null,
    directory: directory.value.trim(),
    reference: reference.value ?? null,
    outputName: outputName.value,
    estimate: estimate.value,
  }
})
const failure = computed(() => {
  switch (errorCode.value) {
    case 'IN_USE':
      return en.value
        ? 'Another task is using this output. Check Jobs or choose a different output name.'
        : '同一输出已有任务在处理。请到任务中心查看进度，或更换输出文件名。'
    case 'CONFLICT':
    case 'NOT_FOUND':
      return en.value
        ? 'An input or reference changed. Check the file library and select again.'
        : '输入文件或参考已变动，请核对文件库后重新选择。'
    case 'OUTPUT_EXISTS':
      return en.value ? 'That output exists. Choose a new name.' : '输出文件已存在，请换一个名称。'
    case 'PATH_TOO_LONG':
      return en.value
        ? 'Choose a shorter local output path or file name.'
        : '请缩短本地输出目录路径或文件名。'
    case 'PATH_FORBIDDEN':
      return en.value ? 'Choose an authorized output folder.' : '请选择已授权的输出目录。'
    case 'DISK_SPACE_LOW':
      return en.value ? 'Not enough free space. Choose another drive.' : '可用空间不足，请更换磁盘。'
    case 'REFERENCE_MISSING':
    case 'REFERENCE_MISMATCH':
      return en.value ? 'Check the reference file in the library.' : '请在参考库中核对所选参考文件。'
    case 'SAME_FILE':
      return en.value ? 'Choose two different files.' : '请选择两份不同的文件。'
    case 'ENGINE_NOT_FOUND':
      return en.value
        ? 'Check Minimap2 and samtools in engine settings.'
        : '请在工具设置中检查 Minimap2 和 samtools。'
    case 'INVALID_INPUT':
    case 'FORMAT_UNSUPPORTED':
      return en.value
        ? 'Check the FASTQ files, layout and output name.'
        : '请核对 FASTQ 文件、单双端选择和输出名称。'
    default:
      return en.value
        ? 'Submission not confirmed. Check Jobs before retrying.'
        : '无法确认提交结果，请先到任务中心核实再重试。'
  }
})
async function start() {
  if (!alive || !visible || batchMode.value || !ready.value || !first.value) return
  if (props.embedded && (props.embedded !== mode.value || (!cram.value && !zipConsent.value))) return
  busy.value = true
  errorCode.value = ''
  const owner = submission = props.embedded ? new AbortController() : undefined
  const timer = owner && setTimeout(() => owner.abort(), 60000)
  try {
    requestKey ||= requestId()
    const payload = {
      kind: mode.value,
      file_id: first.value.id,
      second_file_id: paired.value ? second.value?.id : null,
      reference_id: reference.value?.id ?? null,
      output_dir: target.value,
      output_name: name.value || null,
      threads: cram.value && threads.value ? threads.value : null,
      client_request_id: requestKey,
    }
    const job = owner
      ? await api.post<Job>('/api/v1/jobs', payload, owner.signal)
      : await api.post<Job>('/api/v1/jobs', payload)
    if (owner?.signal.aborted || !job?.id) throw new Error()
    if (!alive) return
    if (props.embedded) {
      if (!visible) return
      if (
        !actionReceipt(job, payload.kind, payload.file_id, payload.client_request_id) ||
        job.params?.second_file_id !== payload.second_file_id ||
        job.params?.reference_id !== payload.reference_id
      ) throw new Error()
      emit(
        'context',
        payload.second_file_id ? [payload.file_id, payload.second_file_id] : [payload.file_id],
        payload.reference_id ?? undefined,
      )
      emit('submitted', job.id)
      return
    }
    app.toast(t('convert.started'), 'ok')
    if (visible && !packing.value?.closest('[inert]')) router.push('/jobs?id=' + encodeURIComponent(job.id))
  } catch (error) {
    if (props.embedded) zipConsent.value = consent.value = false
    if (alive) errorCode.value = (error as ApiError | null)?.body?.code || 'UNKNOWN'
  } finally {
    clearTimeout(timer)
    submission = undefined
    if (alive) busy.value = false
  }
}
</script>

<template>
  <fieldset ref="packing" class="packing" :disabled="busy" :aria-busy="busy">
    <legend class="sr">{{ en ? 'Pack FASTQ reads' : 'FASTQ 归档与压缩' }}</legend>
    <div v-if="embedded" class="stack small">
      <div class="row">
        <component :is="cram ? Dna : FileArchive" :size="18" aria-hidden="true" />
        <b>{{ cram ? (en ? 'Align & compress · CRAM' : '参考压缩 · CRAM') : (en ? 'Original files · ZIP' : '原样归档 · ZIP') }}</b>
      </div>
      <div v-if="!initialLoading && !loadingTarget" class="row wrap muted" role="status">
        <button v-if="missing" class="btn sm" type="button" data-test="assistant-missing" @click="goToMissing">
          {{ missing.text }} <ArrowRight :size="14" aria-hidden="true" />
        </button>
        <template v-else>
          {{ en ? 'Review files, destination and space before starting.' : '请核对文件、输出目录和所需空间。' }}
        </template>
      </div>
    </div>
    <div v-else class="modes">
      <label class="card choice" :class="{ chosen: !cram }">
        <input v-model="mode" name="read-mode" type="radio" value="reads_zip" />
        <FileArchive :size="24" aria-hidden="true" />
        <span>
          <b>{{ en ? 'Original files · ZIP' : '原样归档 · ZIP' }}</b>
          <small>{{
            en
              ? 'Keep every byte. Existing .gz files are stored as-is and may not shrink further.'
              : '原文件可逐字节还原。已有 .gz 直接存入，不会再次压缩。'
          }}</small>
        </span>
      </label>
      <label class="card choice" :class="{ chosen: cram }">
        <input
          v-model="mode"
          name="read-mode"
          type="radio"
          value="reads_cram"
          :disabled="batchPending || batchSending || (batchMode && registering)"
        />
        <Dna :size="24" aria-hidden="true" />
        <span>
          <b>{{ en ? 'Align & compress · CRAM' : '参考压缩 · CRAM' }}</b>
          <small>{{
            en
              ? 'Align short reads locally for analysis. Not a byte-for-byte backup.'
              : '本地比对短读段，生成分析用文件。无法逐字节还原。'
          }}</small>
        </span>
      </label>
    </div>
    <fieldset class="pack-grid" :disabled="batchSending">
      <legend class="sr">{{ en ? 'Choose inputs and output' : '选择输入和输出' }}</legend>
      <section class="card stack inputs">
        <div class="row wrap">
          <h2><span>1</span>{{ en ? 'Your sequencing files' : '选择测序文件' }}</h2>
          <span class="spacer" />
          <button
            v-if="!embedded"
            type="button"
            class="btn sm"
            data-test="import-reads"
            :disabled="registering"
            @click="importing = true"
          >
            <FolderOpen :size="15" />{{ en ? 'Import FASTQ' : '导入 FASTQ' }}
          </button>
        </div>
        <div v-if="!cram && !embedded" class="batch-entry" :class="{ enabled: batchMode }">
          <label>
            <Layers :size="17" aria-hidden="true" />
            <span>{{ en ? 'Multiple groups · one ZIP each' : '多组归档 · 每组一个 ZIP' }}</span>
            <input
              type="checkbox"
              id="batch-mode"
              :checked="batchMode"
              :disabled="batchPending || batchSending || registering"
              @change="switchList"
            />
          </label>
          <p v-if="batchMode" class="small">
            {{
              en
                ? 'Register up to 24 files at once. Add each group below. Confirm the list to queue jobs.'
                : '一次可登记 24 份文件。逐组选择单端或双端，加入清单后统一确认。'
            }}
          </p>
          <button
            v-if="batchMode && batchPending"
            id="batch-next"
            type="button"
            class="btn sm"
            @click="openList"
          >
            {{ en ? 'Review or clear list' : '查看或清空清单' }} <ArrowRight :size="14" aria-hidden="true" />
          </button>
        </div>
        <p v-if="importNote || registering" class="notice small" role="status">
          {{ registering ? (en ? 'Registering files…' : '正在登记文件…') : importNote }}
          <span v-if="libraryUpdated && candidateOrder.length"> {{ updatedLibraryNote() }}</span>
        </p>
        <fieldset class="layout" :disabled="registering || (initialLoading && initialMate !== undefined)">
          <legend class="small muted">
            {{ en ? 'Check your delivery sheet for the layout.' : '请根据测序交付说明选择读段类型。' }}
          </legend>
          <label v-for="choice in ['single', 'paired']" :key="choice" :class="{ chosen: layout === choice }">
            <input v-model="layout" type="radio" :name="prefix + 'read-layout'" :value="choice" />
            {{
              choice === 'single'
                ? en
                  ? 'Single-end · 1 file'
                  : '单端 · 1 份文件'
                : en
                  ? 'Paired · R1 + R2'
                  : '双端 · R1 + R2'
            }}
          </label>
        </fieldset>
        <form class="row" @submit.prevent="submitSearch">
          <input
            v-model="term"
            type="search"
            class="input grow"
            autocomplete="off"
            spellcheck="false"
            :aria-label="en ? 'Search registered FASTQ files' : '搜索已登记的 FASTQ 文件'"
            :placeholder="en ? 'Search FASTQ, FQ and .gz files' : '搜索 FASTQ、FQ 及其 .gz 文件'"
          />
          <button type="submit" class="btn"><Search :size="15" />{{ t('common.search') }}</button>
        </form>
        <div v-if="searchFailed" class="notice err small" role="alert">{{ searchError(locale) }}</div>
        <div v-else-if="loading" class="small muted" role="status">{{ en ? 'Searching…' : '正在搜索…' }}</div>
        <p v-else-if="!matches.length && term.trim()" role="status" class="small muted">
          {{
            en
              ? 'No available matches. Check the name or import files.'
              : '没有找到可用文件，请检查名称或先导入文件。'
          }}
        </p>
        <p v-else-if="embedded && !options.length && !first && !second" class="notice small" role="status">
          {{ en ? 'Register FASTQ files in Files before packing.' : '请先在基因组文件页登记 FASTQ。' }}
        </p>
        <p v-else-if="!options.length && !first && !second" class="notice small" role="status">
          {{
            app.auth?.mode === 'server'
              ? en
                ? 'No FASTQ registered here. Use Import FASTQ to select files in an authorized folder on the server. This does not upload files from your device.'
                : '暂无可用的 FASTQ。点击“导入 FASTQ”选择 NAS 或服务器的已授权目录中的文件，不会从当前设备上传。'
              : en
                ? batchMode
                  ? 'Import FASTQ files, then select the files for each ZIP.'
                  : 'Use Import FASTQ to register one file or a pair. Originals stay in place.'
                : batchMode
                  ? '点击“导入 FASTQ”登记文件，再逐组选择。'
                  : '点击“导入 FASTQ”登记一份文件或一对文件，原件会留在原位置。'
          }}
        </p>
        <p v-if="limited" class="small muted">
          {{
            en
              ? 'Up to 200 files per format. Narrow the search to see more.'
              : '每种格式最多列出 200 份，请缩小搜索范围。'
          }}
        </p>
        <p v-if="initialLoading && initialMate !== undefined" class="small muted" role="status">
          {{ en ? 'Checking both file records…' : '正在核对两份文件的登记记录…' }}
        </p>
        <p v-else-if="pairRejected" class="notice warn small" role="alert" data-test="read-pair-rejected">
          {{
            en
              ? 'Could not confirm both FASTQ files and their distinct SHA-256 records. Neither was selected. Check the delivery again or choose both manually.'
              : '无法确认两份 FASTQ 及其不同的 SHA-256 记录，均未预选。请返回交付验收重新核对，或手动选择两端。'
          }}
        </p>
        <p v-else-if="pairPrefilled" class="notice small" role="status" data-test="read-pair-prefilled">
          {{
            en
              ? 'R1 and R2 preselected from file records. Check the files and order before packing. No new checksum was computed.'
              : '已按登记记录预选 R1 和 R2。请在打包前核对文件和顺序，本页未重新计算校验值。'
          }}
        </p>
        <p v-else-if="stale" class="notice warn small" role="alert">
          {{
            en
              ? 'The file list changed or the file is unavailable. Select again.'
              : '文件库已变动或文件不可用，请重新选择。'
          }}
        </p>
        <div v-if="duplicates.size" class="row wrap small">
          <span>{{ en ? 'Same name, different folders' : '不同目录有同名文件' }}</span>
          <button
            type="button"
            class="btn sm"
            data-test="reveal-folders"
            :aria-pressed="reveal"
            @click="reveal = !reveal"
          >
            {{ reveal ? (en ? 'Hide folders' : '隐藏目录') : en ? 'Show folder names' : '核对目录' }}
          </button>
        </div>
        <div class="read-files" :class="{ two: paired }">
          <label class="field"
            ><b>{{ paired ? 'R1' : en ? 'FASTQ file' : 'FASTQ 文件' }}</b>
            <select
              class="select"
              data-test="read-first"
              :value="first?.id || ''"
              :disabled="initialLoading || registering"
              @change="choose($event, 'first')"
            >
              <option value="">{{ t('convert.chooseFile') }}</option>
              <option
                v-for="item in options"
                :key="item.id"
                :value="item.id"
                :disabled="same(item, second) || inList(item)"
              >
                {{ inList(item) ? (en ? 'In list · ' : '已加入 · ') : '' }}{{ fileLabel(item) }}
              </option>
            </select>
            <small v-if="first && (duplicates.has(first.id) || first.display_name.length > 28)">{{
              fileLabel(first)
            }}</small>
          </label>
          <label v-if="paired" class="field"
            ><b>R2</b>
            <select
              class="select"
              data-test="read-second"
              :value="second?.id || ''"
              :disabled="initialLoading || registering"
              @change="choose($event, 'second')"
            >
              <option value="">{{ t('convert.chooseFile') }}</option>
              <option
                v-for="item in options"
                :key="item.id"
                :value="item.id"
                :disabled="same(item, first) || inList(item)"
              >
                {{ inList(item) ? (en ? 'In list · ' : '已加入 · ') : '' }}{{ fileLabel(item) }}
              </option>
            </select>
            <small v-if="second && (duplicates.has(second.id) || second.display_name.length > 28)">{{
              fileLabel(second)
            }}</small>
          </label>
        </div>
        <div v-if="first || second" class="row wrap small muted">
          <span v-if="paired && !complete" role="status"
            >{{ en ? 'Still needed' : '还需选择' }} {{ first ? 'R2' : 'R1' }}</span
          >
          <span class="spacer" />
          <button
            type="button"
            class="btn sm ghost"
            data-test="clear-reads"
            :disabled="initialLoading || registering"
            @click="clearInputs"
          >
            {{ en ? 'Clear file selection' : '清空文件选择' }}
          </button>
        </div>
        <p v-if="paired" class="small muted">
          {{
            en
              ? 'Check the run and order. Both files need the same number of records with matching read names. File names do not prove pairing.'
              : '请核对两端的批次、顺序和记录数，读段名称需逐条对应。文件名不能证明配对。'
          }}
        </p>
        <PackPaths :first="first" :second="second" :paired="paired" />
        <label v-if="mixedFolders" class="agree small">
          <input v-model="pairChecked" type="checkbox" data-test="confirm-folders" />
          {{
            en
              ? 'R1 and R2 are in different folders. I checked the paths and verified both ends belong to the same run and sample.'
              : 'R1 与 R2 来自不同目录。我已核对路径，确认两端来自同一批次和样本。'
          }}
        </label>
        <div class="row wrap divider">
          <h2>
            <span>2</span>{{ en ? 'Reference' : '参考基因组' }}
            <small>{{ cram ? (en ? 'Required' : '必选') : en ? 'Optional' : '可选' }}</small>
          </h2>
          <span class="spacer" />
          <router-link v-if="!embedded" class="row small" to="/references"
            ><Library :size="15" />{{ en ? 'Reference library' : '打开参考库' }}</router-link
          >
        </div>
        <select
          v-model="referenceId"
          class="select"
          data-test="pack-reference"
          :disabled="choosingReference"
          :aria-label="t('convert.reference')"
        >
          <option value="">
            {{
              cram
                ? en
                  ? 'Select a verified FASTA'
                  : '请选择已验证的 FASTA'
                : en
                  ? 'No reference metadata'
                  : '不记录参考信息'
            }}
          </option>
          <option v-if="referenceId && !reference" :value="referenceId" disabled>
            {{ en ? 'Reference unavailable' : '参考不可用' }}
          </option>
          <option v-for="r in references" :key="r.id" :value="r.id" :disabled="cram && !cramCompatible(r)">
            {{ r.name }} · {{ r.release_id || bytes(recordedFastaBytes(r)) }} · #{{ r.id.slice(-8) }}
            {{ cram && !cramCompatible(r) ? (en ? '· Unsupported length' : '· 长度不支持') : '' }}
          </option>
        </select>
        <PackReference
          v-if="!embedded"
          :records="references"
          :selected="referenceId"
          :disabled="busy || picking || importing || registering"
          :align="cram"
          @lock="choosingReference = $event"
          @choose="referenceId = $event"
          @refresh="loadReferences"
        />
        <p
          v-if="!loadingRefs && (refsFailed || (referenceId && !reference))"
          class="small muted"
          role="alert"
        >
          {{ en ? 'Reference unavailable.' : '参考不可用。' }}
          <button class="btn sm" @click="loadReferences">{{ en ? 'Refresh' : '刷新' }}</button>
        </p>
        <p v-else-if="embedded && cram && !loadingRefs && !references.length" class="notice warn small" role="status">
          {{ en ? 'Import a FASTA in the reference library first.' : '请先在参考库导入 FASTA。' }}
        </p>
        <p v-else-if="cram && !loadingRefs && !references.length" class="notice warn small" role="status">
          {{
            en
              ? 'No verified FASTA yet. Import one here or open the library to choose a public reference.'
              : '还没有已验证的 FASTA。可在这里导入本地文件，或到参考库主动下载。'
          }}
        </p>
        <div v-if="reference" class="row wrap small">
          <span class="tag ok"><Check :size="13" />{{ en ? 'Verified FASTA' : 'FASTA 已验证' }}</span>
          <span>{{ reference.release_id || reference.name }}</span>
          <span
            >{{ num(reference.seq_count) }} {{ en ? 'sequences' : '条序列' }} ·
            {{ num(reference.total_length) }} bp
            <template v-if="fastaBytes !== null"> · {{ bytes(fastaBytes) }}</template></span
          >
        </div>
        <PackPaths v-if="reference" :reference="reference" />
        <p v-if="invalidReference" class="notice warn small" role="alert">
          {{
            en
              ? 'This CRAM workflow accepts references of 1–4,000,000,000 bp. Select another FASTA.'
              : '此压缩流程要求参考总长为 1–4,000,000,000 bp，请另选 FASTA。'
          }}
        </p>
        <small v-if="!cram">{{
          en
            ? 'If selected, only the reference summary is recorded in the manifest. No FASTA is included and no match to these reads is implied.'
            : '选填时只在清单记录参考摘要，不打包 FASTA，也不表示这些读段与它匹配。'
        }}</small>
        <template v-else>
          <small>{{
            en
              ? 'Only 30–1,000 bp reads with uppercase ACGTN bases and Phred+33 quality scores. Encoding ranges overlap, so confirm Phred+33 with the provider. Keep this exact reference for decoding.'
              : '仅支持 30–1000 bp 的大写 ACGTN 短读段和 Phred+33 质量值。编码范围会重叠，请向测序方确认使用 Phred+33。解码需保留完全相同的参考。'
          }}</small>
          <div class="row wrap small">
            <span class="tag" :class="enginesReady ? 'ok' : 'warn'" role="status">{{ toolStatus }}</span>
            <span>Minimap2 {{ minimapVersion }} + samtools</span>
            <button
              class="btn sm"
              type="button"
              :disabled="checkingEngines"
              data-test="pack-reprobe"
              @click="reprobe"
            >
              <RefreshCw :size="14" aria-hidden="true" />{{ t('settings.reprobe') }}
            </button>
            <router-link v-if="!embedded" to="/settings?tab=engines">{{ en ? 'Engine settings' : '工具设置' }}</router-link>
          </div>
          <small v-if="guidance">{{ guidance }}</small>
        </template>
        <details v-if="paired || cram" class="small muted">
          <summary>{{ en ? 'Read name requirements' : '读段命名要求' }}</summary>
          <p v-if="paired">
            {{
              en
                ? 'Both ends must use consistent markers. If present, /1 and /2 or CASAVA labels must agree with the assigned R1 and R2.'
                : '两端标记格式需一致。如有 /1 和 /2 后缀或 CASAVA 端标记，必须与所选 R1 和 R2 顺序一致。'
            }}
          </p>
          <p v-if="cram">
            {{
              en
                ? 'After removing the leading @ and mate suffix, the first field must contain 1–254 printable ASCII characters. It cannot contain @ or be a single *.'
                : '去掉行首 @ 和端后缀后，首字段须为 1–254 个可打印 ASCII 字符，不能含 @ 或仅为 *。'
            }}
          </p>
        </details>
      </section>

      <section class="card stack summary">
        <h2><span>3</span>{{ en ? 'Output preview' : '输出预览' }}</h2>
        <div class="flow" aria-hidden="true">
          <span><FileText :size="21" />{{ paired ? 'R1 + R2' : 'FASTQ' }}</span>
          <ArrowRight :size="16" />
          <span
            ><component :is="cram ? Dna : FileArchive" :size="21" />{{ cram ? 'CRAM + CRAI' : 'ZIP' }}</span
          >
        </div>
        <dl aria-live="polite">
          <div>
            <dt>{{ en ? 'Input size' : '输入大小' }}</dt>
            <dd>{{ bytes(total || null) }}</dd>
          </div>
          <div>
            <dt>{{ en ? 'Space to reserve' : '预计预留空间' }}</dt>
            <dd data-test="pack-estimate">{{ bytes(estimate) }}</dd>
          </div>
        </dl>
        <small>{{
          cram
            ? en
              ? 'Includes temporary space. Alignment can take hours and cannot be paused.'
              : '含临时空间。比对可能持续数小时，无法暂停。'
            : en
              ? 'Allows for the archive and manifest. Keep additional space free.'
              : '包含归档和清单的估算空间，请额外留出余量。'
        }}</small>
        <div class="field">
          <label :for="prefix + 'pack-dir'">{{ t('convert.outDir') }}</label>
          <div class="row">
            <input
              :id="prefix + 'pack-dir'"
              v-model="targetField"
              @focus="editingTarget = true"
              @blur="editingTarget = false"
              class="input grow"
              autocomplete="off"
              spellcheck="false"
              :placeholder="
                batchMode
                  ? en
                    ? 'R1 folder for each group'
                    : '每组的首份文件所在目录'
                  : directory
                    ? en
                      ? 'Edit chosen folder'
                      : '编辑已选目录'
                    : en
                      ? 'Optional · choose a different folder'
                      : '可选 · 更换输出目录'
              "
            />
            <button
              type="button"
              class="btn icon-only"
              :aria-label="en ? 'Choose output folder' : '选择输出目录'"
              @click="picking = true"
            >
              <FolderOpen :size="17" />
            </button>
          </div>
        </div>
        <div
          v-if="!batchMode && app.auth?.authenticated && (first || directory)"
          class="destination small"
          data-test="pack-target"
          :data-origin="target ? targetOrigin : undefined"
        >
          <span v-if="loadingTarget" role="status">{{
            en ? 'Checking the default folder…' : '正在读取默认输出位置…'
          }}</span>
          <template v-else-if="target">
            <div class="row wrap">
              <b role="status">{{ targetLabel }}</b>
              <button
                type="button"
                class="btn sm"
                data-test="pack-target-toggle"
                :aria-expanded="revealTarget"
                @keydown.esc="revealTarget = false"
                @click="revealTarget = !revealTarget"
              >
                <component :is="revealTarget ? EyeOff : Eye" :size="14" aria-hidden="true" />
                {{
                  revealTarget ? (en ? 'Hide path' : '隐藏路径') : en ? 'Check destination' : '核对保存位置'
                }}
              </button>
            </div>
            <code v-if="revealTarget" data-test="pack-target-path" dir="auto">{{ target }}</code>
            <span v-if="pathTooLong" class="bad" role="alert">{{
              en ? 'Choose a shorter local output path or file name.' : '请缩短本地输出目录路径或文件名。'
            }}</span>
          </template>
          <template v-else>
            <span class="bad" role="alert">{{
              directory
                ? en
                  ? 'Enter an absolute local folder or clear this field for the default.'
                  : '请填写本地绝对目录，或清空以使用默认位置。'
                : en
                  ? 'Default destination unavailable. Retry or choose an authorized folder above.'
                  : '无法确认默认输出位置。请重试，或在上方手选已授权目录。'
            }}</span>
            <button
              v-if="!directory"
              class="btn sm"
              type="button"
              data-test="pack-target-retry"
              @click="retryTarget"
            >
              <RefreshCw :size="14" aria-hidden="true" />{{ en ? 'Retry' : '重试' }}
            </button>
          </template>
        </div>
        <small v-if="batchMode && !directory.trim()" class="muted">{{
          en
            ? 'For a list, an empty folder uses each first input’s folder, even when a global output folder is set.'
            : '多组模式留空时，分别保存到每组首份文件的目录，不使用全局输出目录。'
        }}</small>
        <small v-if="batchMode && batchPending" class="notice small">{{
          en
            ? 'Changes to files, reference or output apply to the next group only. To change an unsent group, remove it and add it again.'
            : '文件、参考和输出设置的修改只对下一组生效。要修改尚未提交的组，请先移除再重新添加。'
        }}</small>
        <label class="field"
          >{{ t('convert.outName') }}
          <input
            v-model="names[mode]"
            :id="prefix + 'pack-name'"
            class="input"
            autocomplete="off"
            spellcheck="false"
            :placeholder="defaultName"
            :aria-invalid="invalidName"
          />
          <small v-if="tooLong" class="bad" data-test="pack-length" role="alert"
            >{{
              en
                ? `Use at most ${nameLimit} UTF-8 bytes including the extension.`
                : `文件名连同后缀最多 ${nameLimit} 个 UTF-8 字节。`
            }}<template v-if="cram">{{
              en ? ' Allow 5 more bytes for .crai.' : '需为索引后缀 .crai 另留 5 个字节。'
            }}</template></small
          >
          <small v-else-if="invalidName" class="bad" role="alert"
            >{{
              en ? 'Use a valid file name without a path, ending in' : '请输入合法文件名，不含路径，后缀使用'
            }}
            {{ suffix }}</small
          >
          <small v-else>{{
            cram
              ? en
                ? 'Include .cram. A CRAI index is also created.'
                : '使用 .cram 后缀，另生成 CRAI 索引。'
              : en
                ? 'Include .zip. Leave blank for automatic naming.'
                : '使用 .zip 后缀，留空自动命名。'
          }}</small>
        </label>
        <ArchiveNameHint
          v-if="!invalidName"
          :name="outputName"
          :directory="batchMode ? directory.trim() || (first ? folder(first) : '') : target"
          :cram="cram"
          @choose="names[mode] = $event"
        />
        <label v-if="cram" class="row"
          >{{ t('convert.threads') }} <span class="spacer" /><select
            class="select"
            :id="prefix + 'pack-threads'"
            v-model.number="threads"
          >
            <option :value="0">{{ t('convert.auto') }}</option>
            <option v-for="n in [1, 2, 4, 6, 8, 12, 16]" :key="n" :value="n">{{ n }}</option>
          </select></label
        >
        <div class="row small muted">
          <HardDrive :size="16" />{{
            en
              ? 'Originals stay intact. ZIP and CRAM are unencrypted. Use a private folder.'
              : '原件保留。ZIP 和 CRAM 均未加密，请存放在私人目录。'
          }}
        </div>
        <p
          v-if="complete && cram && reference && !invalidReference && fastaBytes === null"
          class="small muted"
          data-test="pack-size-stale"
        >
          {{
            en
              ? 'The recorded FASTA size is unreliable. Check output space to use the current file size.'
              : '这份参考的登记大小可能有误。点击“检查输出空间”，按当前 FASTA 大小估算。'
          }}
        </p>
        <ArchiveSpace
          v-if="spaceItems.length"
          :items="spaceItems"
          :id-prefix="prefix"
          :preview-key="live.filesTick + ',' + live.refsTick"
          :disabled="busy || choosingReference || picking || checking || importing || registering"
        />
        <label v-if="cram" class="agree small">
          <input
            type="checkbox"
            data-test="confirm-cram"
            v-model="consent"
            :disabled="
              !complete ||
              !target ||
              pathTooLong ||
              choosingReference ||
              !reference ||
              !enginesReady ||
              invalidName ||
              invalidReference ||
              (mixedFolders && !pairChecked)
            "
          />
          {{
            en
              ? 'I confirmed Phred+33, the reference and space. Reads are reordered and FASTQ header comments are lost. The first field (QNAME) is kept without /1 or /2 and may contain sensitive information.'
              : '我已确认 Phred+33、参考和空间。读段会重新排序，原 FASTQ 头部注释无法还原。首字段（QNAME）保留，去掉 /1 或 /2 后缀后仍可能包含敏感信息。'
          }}
        </label>
        <label v-else-if="embedded" class="agree small">
          <input type="checkbox" data-test="assistant-zip-confirm" v-model="zipConsent" :disabled="!ready" />
          {{ en ? 'I checked the files, read layout and destination. This ZIP is not encrypted.' : '我已核对文件、读段类型和输出目录，了解此 ZIP 未加密。' }}
        </label>
        <p v-if="errorCode" role="alert" class="notice err small">
          {{ failure }} <router-link v-if="!embedded" to="/jobs">{{ en ? 'Jobs' : '任务中心' }}</router-link>
        </p>
        <button
          v-if="batchMode"
          class="btn primary block start"
          type="button"
          id="batch-add"
          :disabled="!batch?.canAdd"
          @click="batch?.add()"
        >
          <ListPlus :size="16" aria-hidden="true" />{{ en ? 'Add group to list' : '将这组加入清单' }}
        </button>
        <p v-if="batchMode && added && batchPending" class="small" role="status">
          {{
            en
              ? 'Group added. Choose more reads or review the list below.'
              : '已加入清单。可继续选文件，或在下方核对并提交。'
          }}
        </p>
        <button
          v-if="!batchMode"
          type="button"
          class="btn primary block start"
          data-test="pack-start"
          :disabled="!ready || (!!embedded && !cram && !zipConsent)"
          @click="start"
        >
          <Play :size="16" />{{
            busy
              ? en
                ? 'Submitting…'
                : '正在提交…'
              : cram
                ? en
                  ? 'Create CRAM'
                  : '开始参考压缩'
                : en
                  ? 'Create ZIP archive'
                  : '开始原样归档'
          }}
        </button>
        <small class="row" v-if="!layout"
          ><ShieldCheck :size="15" />{{
            en ? 'Choose single-end or paired reads first.' : '请先选择单端或双端。'
          }}</small
        >
      </section>
    </fieldset>
    <div v-if="batchMode" ref="batchHeading" tabindex="-1" class="batch-area">
      <ReadBatch
        ref="batch"
        :draft="rowDraft"
        :folder-number="folderNumber"
        :form-revision="formRevision"
        :disabled="
          busy ||
          importing ||
          registering ||
          picking ||
          choosingReference ||
          checking ||
          loadingRefs ||
          initialLoading
        "
        :editing="!!(first || second)"
        @added="afterAdd"
        @pending="batchPending = $event"
        @submitting="batchSending = $event"
      />
      <ReadBatchGuard :pending="batchPending" :sending="batchSending" @discard="leaveList" />
    </div>
    <PathPicker
      v-if="importing"
      allow-local-paths
      mode="files"
      :multiple="true"
      :max-files="batchMode ? maxInputs : 2"
      :allowed-suffixes="['.fq', '.fastq', '.fq.gz', '.fastq.gz']"
      :filter-ext="['fq', 'fastq', 'gz']"
      :title="
        batchMode
          ? en
            ? 'Register up to 24 FASTQ / FQ files (.gz supported)'
            : '最多登记 24 份 FASTQ / FQ 文件（支持 .gz）'
          : en
            ? 'Choose 1 or 2 FASTQ / FQ files (.gz supported)'
            : '请选择 1 或 2 份 FASTQ / FQ 文件（支持 .gz）'
      "
      @pick="register"
      @close="importing = false"
    />
    <PathPicker
      v-if="picking"
      mode="dir"
      @pick="(paths) => (directory = paths[0] ?? directory)"
      @close="picking = false"
    />
  </fieldset>
</template>

<style scoped>
fieldset {
  margin: 0;
  padding: 0;
  border: 0;
  min-width: 0;
}
.sr {
  position: absolute;
  width: 1px;
  height: 1px;
  clip-path: inset(100%);
  overflow: hidden;
}
.packing {
  display: grid;
  gap: 16px;
  overflow-wrap: anywhere;
}
.batch-entry {
  border: 1px solid var(--border);
  border-radius: 10px;
  padding: 10px 12px;
  display: grid;
  gap: 8px;
  background: var(--surface-2);
}
.batch-entry.enabled {
  border-color: var(--primary);
  background: var(--primary-soft);
}
.batch-entry label {
  display: flex;
  align-items: center;
  gap: 8px;
  font-weight: 600;
  cursor: pointer;
  font-size: 13px;
}
.batch-entry svg {
  color: var(--primary);
}
.batch-entry input {
  flex: 0 0 17px;
  height: 17px;
  margin-left: auto;
}
.batch-entry p {
  line-height: 1.6;
  margin: 0;
  color: var(--text-2);
}
.batch-entry .btn {
  justify-self: start;
}
.batch-entry:focus-within,
.batch-area:focus-visible {
  outline: 2px solid var(--primary);
  outline-offset: 3px;
}
.batch-area {
  min-width: 0;
  scroll-margin-top: 84px;
}
.packing svg {
  flex-shrink: 0;
}
summary {
  cursor: pointer;
  color: var(--primary);
}
details p {
  margin-top: 6px;
}
.modes,
.read-files.two,
.layout {
  display: grid;
  gap: 12px;
  grid-template-columns: repeat(2, minmax(0, 1fr));
}
.choice {
  display: flex;
  align-items: center;
  gap: 12px;
  cursor: pointer;
}
.choice b {
  display: block;
  font-size: 16px;
  margin-bottom: 3px;
}
.choice svg {
  color: var(--primary);
}
.choice input {
  order: 1;
  margin-left: auto;
}
.choice input,
.layout input,
.agree input {
  width: 16px;
  height: 16px;
  flex-shrink: 0;
}
.choice:hover,
.layout label:hover {
  border-color: var(--primary);
}
.choice:focus-within,
.layout label:focus-within,
.agree:focus-within {
  outline: 2px solid var(--primary);
  outline-offset: 2px;
}
.pack-grid {
  display: grid;
  grid-template-columns: minmax(0, 1.6fr) minmax(320px, 1fr);
  gap: 16px;
  align-items: start;
}
.inputs,
.summary {
  padding: 22px;
  gap: 14px;
}
h2 {
  display: flex;
  align-items: center;
  gap: 9px;
  font-size: 17px;
}
h2 span {
  display: inline-grid;
  place-items: center;
  width: 25px;
  height: 25px;
  border-radius: 50%;
  background: var(--primary-soft);
  color: var(--primary);
  font-size: 13px;
}
p {
  margin: 0;
}
small {
  font-size: 12.5px;
  color: var(--text-2);
  line-height: 1.55;
}
.layout legend {
  margin-bottom: 7px;
}
.layout label {
  display: flex;
  align-items: center;
  gap: 6px;
  border-radius: 10px;
  border: 1px solid var(--border);
  padding: 10px 8px;
  cursor: pointer;
}
.choice.chosen,
.layout label.chosen {
  color: var(--primary);
  background: var(--primary-soft);
  border-color: var(--primary);
}
.grow {
  flex: 1;
  min-width: 0;
}
.destination {
  display: grid;
  justify-items: start;
  gap: 8px;
  margin-top: -6px;
  line-height: 1.5;
}
.destination .row {
  width: 100%;
  justify-content: space-between;
}
.destination code {
  padding: 8px 10px;
  border-radius: 8px;
  width: 100%;
  background: var(--primary-soft);
  overflow-wrap: anywhere;
  white-space: pre-wrap;
}
.select {
  max-width: 100%;
}
.divider {
  padding-top: 17px;
  border-top: 1px solid var(--border);
}
.flow {
  display: grid;
  grid-template-columns: 1fr auto 1fr;
  gap: 8px;
  align-items: center;
  padding: 13px;
  background: linear-gradient(110deg, var(--primary-soft), var(--violet-soft));
  color: var(--primary);
  border-radius: 12px;
}
.flow span {
  display: grid;
  justify-items: center;
  gap: 6px;
  font-weight: 650;
  font-size: 13px;
}
.flow span:last-child {
  color: var(--violet);
}
dl {
  display: grid;
  gap: 6px;
  margin: 0;
}
dl div {
  display: flex;
  gap: 8px;
  justify-content: space-between;
}
dt {
  color: var(--text-2);
}
dd {
  margin: 0;
  font-weight: 650;
  font-variant-numeric: tabular-nums;
}
.bad {
  color: var(--danger);
}
.agree {
  display: flex;
  align-items: flex-start;
  gap: 8px;
  border-radius: 10px;
  background: var(--warning-soft);
  padding: 12px;
  cursor: pointer;
}
.start {
  height: 42px;
}
@media (max-width: 1080px) {
  .pack-grid {
    grid-template-columns: minmax(0, 1fr);
  }
}
@media (max-width: 740px) {
  .modes,
  .read-files.two {
    grid-template-columns: minmax(0, 1fr);
  }
  .inputs,
  .summary,
  .choice {
    padding: 15px;
  }
  .packing {
    gap: 12px;
  }
  .choice b {
    font-size: 15px;
  }
}
@media (max-width: 450px) {
  .layout {
    grid-template-columns: minmax(0, 1fr);
    gap: 7px;
  }
}
</style>
