<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { computed, onBeforeUnmount, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { FileUp, X } from 'lucide-vue-next'
import DeliveryIssues from './DeliveryIssues.vue'
import {
  MANIFEST_MAX_BYTES,
  MANIFEST_MAX_LINES,
  countManifestIssues,
  readManifestFile,
  type ManifestError,
  type ManifestReport,
} from './deliveryManifest'

const props = defineProps<{
  report: ManifestReport
  locked: boolean
  filesByLine: ReadonlyMap<number, number>
}>()
const emit = defineEmits<{
  update: [text: string, problem: ManifestError | null, reading: boolean]
  jump: [number: number, from: EventTarget | null]
  leave: []
}>()
const { locale } = useI18n()
const l = (zh: string, en: string) => (locale.value === 'en' ? en : zh)
const pasted = ref('')
const importing = ref(false)
const fromFile = ref(false)
const failed = ref<ManifestError | null>(null)
const error = computed(() => failed.value ?? props.report.error)
const issueCount = computed(() => countManifestIssues(props.report))
const errors = computed(() => ({
  size: l('清单超过 1 MiB，请拆分后再试。', 'Over 1 MiB. Split the list and try again.'),
  lines: l('清单行数超限，请拆分后再试。', 'Too many lines. Split the list and try again.'),
  encoding: l('请用 UTF-8 编码保存清单。', 'Save the list as UTF-8.'),
  empty: l('清单为空，请重新选择。', 'Empty list. Choose another file.'),
  read: l('读取失败，请重新选择。', 'Unable to read this list. Choose it again.'),
}))
// Keep private IDs and checksums out of the navigation model.
const lines = computed(() =>
  props.report.rows.map(({ line, reason }) => ({ line, reason, number: props.filesByLine.get(line) })),
)
function toggle(event: Event) {
  if (!(event.currentTarget as HTMLDetailsElement).open) emit('leave')
}

// File contents go only to the in-memory reconciler. Don't echo arbitrary
// lines, paths, read exceptions or the name of the manifest in the UI.
let generation = 0
onBeforeUnmount(() => {
  generation++
})
function change(text = '', problem: ManifestError | null = null, reading = false, file = false) {
  generation++
  fromFile.value = file
  failed.value = problem
  importing.value = reading
  pasted.value = file ? '' : text
  emit('update', text, problem, reading)
}
function paste(event: Event) {
  const box = event.target as HTMLTextAreaElement
  if (props.locked || importing.value) {
    box.value = pasted.value
    return
  }
  // Reject the whole paste, never silently truncate to a usable prefix.
  if (
    box.value.length > MANIFEST_MAX_BYTES ||
    new TextEncoder().encode(box.value).length > MANIFEST_MAX_BYTES
  ) {
    box.value = ''
    change('', 'size')
  } else change(box.value)
}
async function pick(event: Event) {
  const element = event.target as HTMLInputElement
  const file = element.files?.[0]
  element.value = ''
  if (!file || props.locked || importing.value) return
  change('', null, true)
  const ticket = generation
  const result = await readManifestFile(file)
  if (ticket !== generation) return
  if (!result.ok) change('', result.error)
  else change(result.text, null, false, true)
}
</script>

<template>
  <details class="manifest" @toggle="toggle">
    <summary>{{ l('导入或粘贴 SHA-256 清单', 'Load or paste a SHA-256 manifest') }}</summary>
    <div class="fields">
      <p>
        {{
          l(
            '使用 sha256sum 格式，校验值和文件名间留两个空格，或一个空格加 *。只按已选文件名精确匹配。',
            'Use sha256sum format with two spaces or a space and * before the exact selected filename.',
          )
        }}
      </p>
      <div class="row wrap">
        <label class="btn sm picker" :class="{ off: locked || importing }">
          <FileUp :size="15" aria-hidden="true" />{{ l('选择本地清单', 'Choose local list') }}
          <input
            type="file"
            accept=".sha256,.sha256sum,.txt,.sums,text/plain"
            data-test="delivery-manifest-file"
            :disabled="locked || importing"
            @change="pick"
          />
        </label>
        <span class="limits"
          >UTF-8 · ≤ 1 MiB · ≤ {{ MANIFEST_MAX_LINES }} {{ l('个非空行', 'nonblank lines') }}</span
        >
        <span class="spacer" />
        <button
          class="btn sm ghost"
          data-test="delivery-manifest-clear"
          :disabled="locked || (!importing && !pasted && !fromFile && !error)"
          @click="change()"
        >
          <X :size="14" aria-hidden="true" />{{
            importing ? l('放弃读取', 'Discard') : l('清空清单', 'Clear list')
          }}
        </button>
      </div>
      <div v-if="importing || fromFile" class="source" role="status">
        {{
          importing
            ? l('正在本地读取清单…', 'Reading locally…')
            : l(
                '已在本页载入清单。可重新选择文件，或清空后改用粘贴。',
                'Loaded on this page. Choose another file or clear to paste instead.',
              )
        }}
      </div>
      <textarea
        v-else
        :value="pasted"
        class="input"
        rows="3"
        spellcheck="false"
        autocomplete="off"
        autocorrect="off"
        autocapitalize="off"
        :disabled="locked"
        :aria-label="l('粘贴 SHA-256 清单', 'Paste SHA-256 list')"
        :placeholder="l('粘贴清单，每行一个校验值和文件名', 'Paste one checksum and filename per line')"
        @input="paste"
      />
      <p v-if="error" role="alert" class="failure">
        {{ errors[error] }} {{ l('本次清单未应用。', 'No entries applied.') }}
      </p>
      <div v-else-if="!importing && (fromFile || pasted)" class="tally row wrap" role="status">
        <span
          >{{ l('填入', 'Filled') }} {{ report.values.size }} · {{ l('跳过行数', 'Lines skipped') }}
          {{ issueCount }}</span
        >
        <span v-if="report.counts.manual_match"
          >{{ l('与手填值一致', 'Manual entries retained') }} {{ report.counts.manual_match }}</span
        >
        <strong v-if="report.uncovered"
          >{{ l('清单未覆盖', 'Files not covered') }} {{ report.uncovered }}</strong
        >
      </div>
      <slot />
      <DeliveryIssues
        v-if="!error && !importing && issueCount"
        :lines="lines"
        :locked="locked"
        @jump="(number, from) => emit('jump', number, from)"
        @leave="emit('leave')"
      />
    </div>
  </details>
</template>

<style scoped>
.manifest {
  color: var(--text-2);
  font-size: 0.86rem;
  overflow-wrap: anywhere;
}
summary {
  cursor: pointer;
  font-weight: 640;
  color: var(--primary);
  padding: 4px 0;
}
.fields {
  display: grid;
  gap: 10px;
  margin-top: 10px;
  grid-template-columns: minmax(0, 1fr);
}
p {
  margin: 0;
  line-height: 1.6;
}
.picker {
  position: relative;
  overflow: hidden;
  cursor: pointer;
}
.picker input {
  position: absolute;
  inset: 0;
  width: 100%;
  height: 100%;
  cursor: pointer;
  opacity: 0;
}
.picker:focus-within {
  outline: 2px solid var(--primary);
  outline-offset: 2px;
}
.off {
  opacity: 0.55;
}
.limits,
.tally {
  font-size: 0.8rem;
}
.source {
  background: var(--primary-soft);
  padding: 10px 12px;
  border-radius: 10px;
}
.failure {
  color: var(--danger);
}
textarea {
  resize: vertical;
  font-family: var(--mono);
  min-height: 76px;
  width: 100%;
  min-width: 0;
}
.tally strong {
  color: var(--warning);
  font-weight: 600;
  font-variant-numeric: tabular-nums;
}
</style>
