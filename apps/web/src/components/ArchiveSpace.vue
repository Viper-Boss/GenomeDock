<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { computed, onBeforeUnmount, onDeactivated, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { HardDrive, X } from 'lucide-vue-next'
import { api } from '../api/client'
import { bytes } from '../utils/format'
import { readSpace, spaceRequest, type ArchiveSpaceItem, type ArchiveSpaceResponse } from './archiveSpace'

const props = defineProps<{
  items: ArchiveSpaceItem[]
  labels?: number[]
  previewKey?: string
  idPrefix?: string
  disabled?: boolean
}>()
const { locale } = useI18n()
const tr = (zh: string, en: string) => (locale.value === 'en' ? en : zh)
const request = computed(() => spaceRequest(props.items, props.labels))
const result = ref<ReturnType<typeof readSpace>>(null)
const unknownVolume = computed(() => result.value?.groups.some((g) => !g.grouped))
const failure = ref<'timeout' | 'unknown' | 'invalid' | null>(null)
const busy = ref(false)
let operation: AbortController | undefined
let deadline: ReturnType<typeof setTimeout> | undefined

function reset() {
  clearTimeout(deadline)
  operation?.abort()
  operation = undefined
  busy.value = false
  result.value = null
  failure.value = null
}
// Compare transport values and row order, not the identity of inline props.
watch(
  [() => JSON.stringify(request.value), () => !!props.labels, () => props.previewKey, () => props.disabled],
  reset,
  {
    flush: 'sync',
  },
)
onBeforeUnmount(reset)
onDeactivated(reset)

async function check() {
  if (props.disabled || !props.items.length) return
  if (busy.value) return reset()
  reset()
  const query = request.value
  if (!query) {
    failure.value = 'invalid'
    return
  }
  const controller = new AbortController()
  operation = controller
  busy.value = true
  deadline = setTimeout(() => {
    reset()
    failure.value = 'timeout'
  }, 15000)
  try {
    const data = await api.post<ArchiveSpaceResponse>(
      '/api/v1/archive/space',
      { items: query.items },
      controller.signal,
    )
    if (controller.signal.aborted) return
    result.value = readSpace(data, query.labels)
    if (!result.value) failure.value = 'unknown'
  } catch {
    if (!controller.signal.aborted) failure.value = 'unknown'
  } finally {
    if (operation === controller) {
      clearTimeout(deadline)
      operation = undefined
      busy.value = false
    }
  }
}
function title(labels: number[]) {
  if (!props.labels && props.items.length === 1) return tr('输出目录', 'Output folder')
  return tr(
    '第 ' + labels.join('、') + ' 组',
    (labels.length === 1 ? 'Group ' : 'Groups ') + labels.join(', '),
  )
}
</script>

<template>
  <div v-if="items.length" class="space">
    <button :id="(idPrefix ?? '') + 'archive-space-check'" class="btn sm" type="button" :disabled="disabled" @click="check">
      <X v-if="busy" :size="15" aria-hidden="true" />
      <HardDrive v-else :size="15" aria-hidden="true" />
      {{
        busy
          ? tr('取消检查', 'Cancel check')
          : result || failure
            ? tr('重新检查空间', 'Recheck space')
            : tr('检查输出空间', 'Check output space')
      }}
    </button>
    <div
      v-if="busy || failure || result"
      :id="(idPrefix ?? '') + 'archive-space-result'"
      class="space-result"
      role="status"
      aria-live="polite"
    >
      <span v-if="busy">{{ tr('正在检查输出空间…', 'Checking output space…') }}</span>
      <div v-else-if="failure" class="notice warn">
        {{
          failure === 'timeout'
            ? tr('检查超时，请稍后重试。', 'Check timed out. Try again later.')
            : failure === 'invalid'
              ? tr(
                  '请核对输入、参考和输出目录后重试。',
                  'Check the inputs, reference and output folder, then retry.',
                )
              : tr(
                  '暂时无法确认空间。请检查目录和访问权限后重试。',
                  'Space could not be confirmed. Check the folder and permissions, then retry.',
                )
        }}
      </div>
      <template v-else-if="result">
        <div v-for="g in result.groups" :key="g.labels[0]" class="volume">
          <div class="head">
            <strong>{{ title(g.labels) }}</strong>
            <strong v-if="g.short" class="short">{{ tr('仍缺 ', 'Short by ') }}{{ bytes(g.short) }}</strong>
            <strong v-else-if="g.short === null || unknownVolume" class="unknown">{{
              tr('无法确认', 'Unconfirmed')
            }}</strong>
            <span v-else>{{ tr('预计无缺口', 'No estimated shortfall') }}</span>
          </div>
          <dl>
            <div>
              <dt>{{ tr('当前可用', 'Available now') }}</dt>
              <dd>{{ g.free === null ? tr('未知', 'Unknown') : bytes(g.free) }}</dd>
            </div>
            <div>
              <dt>{{ tr('预计占用', 'Estimated use') }}</dt>
              <dd>{{ bytes(g.need) }}</dd>
            </div>
            <div>
              <dt>{{ tr('需保留', 'Keep free') }}</dt>
              <dd>{{ bytes(result.reserve) }}</dd>
            </div>
          </dl>
          <div v-if="!g.grouped" class="unknown">
            {{
              tr(
                '无法识别磁盘卷，仅单独估算，可能与其他组共用空间。',
                'Volume unknown. This estimate may share space with other groups.',
              )
            }}
          </div>
        </div>
        <span>{{
          tr(
            '仅反映检查时的空间，未预留容量，也不保证可写或归档成功。',
            'Snapshot only. Space is not reserved. Write access and a successful archive are not guaranteed.',
          )
        }}</span>
      </template>
    </div>
  </div>
</template>

<style scoped>
.space,
.space-result,
.volume {
  display: grid;
  min-width: 0;
  gap: 8px;
  overflow-wrap: anywhere;
}
.space .btn {
  justify-self: start;
}
.space-result {
  font-size: 12.5px;
  line-height: 1.55;
  color: var(--text-2);
}
.volume {
  background: var(--card-2);
  border: 1px solid var(--border);
  border-radius: var(--radius-sm);
  padding: 10px 12px;
}
.head,
dl div {
  display: flex;
  justify-content: space-between;
  flex-wrap: wrap;
  gap: 2px 10px;
}
.head strong,
dd {
  color: var(--text);
}
dl,
dd {
  margin: 0;
}
dd {
  font-variant-numeric: tabular-nums;
}
.head .short {
  color: var(--danger);
}
.volume .unknown {
  color: var(--warning);
}
</style>
