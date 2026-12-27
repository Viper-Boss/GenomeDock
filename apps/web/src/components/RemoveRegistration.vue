<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, useId } from 'vue'
import { useI18n } from 'vue-i18n'
import { HardDrive, Unlink, ShieldAlert } from 'lucide-vue-next'
import { api, type ApiError } from '../api/client'

// The parent keys this dialog by the selected record. Never retarget an open confirmation.
const props = defineProps<{ kind: 'file' | 'reference'; id: string }>()
const emit = defineEmits<{ close: []; removed: [] }>()
const { id, kind } = props
const { locale } = useI18n()
const en = computed(() => locale.value === 'en')
const label = useId()
const dialog = ref<HTMLDialogElement>()
const cancel = ref<HTMLButtonElement>()
const confirm = ref<HTMLButtonElement>()
const busy = ref(false)
const failure = ref<'blocked' | 'unknown' | null>(null)
const counts = ref<number[]>([])
const dependencies = computed(() => {
  const labels = en.value
    ? ['Profiles', 'Linked files', 'Unfinished tasks', 'Unfinished workflows']
    : ['个人档案', '关联文件', '未结束的任务', '未结束的工作流']
  return counts.value.map((count, i) => ({ count, label: labels[i] })).filter((item) => item.count > 0)
})
const title = computed(() => {
  if (failure.value === 'blocked') return en.value ? 'Registration still in use' : '登记仍被占用，未移除'
  if (failure.value) return en.value ? 'Removal status unknown' : '无法确认移除结果'
  if (kind === 'file') return en.value ? 'Remove this file registration?' : '移除这份文件的登记？'
  return en.value ? 'Remove this reference registration?' : '移除这份参考基因组的登记？'
})
let active = true
let trigger: HTMLElement | null = null
let timer: number | undefined
onMounted(() => {
  trigger = document.activeElement instanceof HTMLElement ? document.activeElement : null
  if (dialog.value?.showModal) dialog.value.showModal()
  else dialog.value?.setAttribute('open', '')
  cancel.value?.focus()
})
onBeforeUnmount(() => {
  active = false
  window.clearTimeout(timer)
  dialog.value?.close?.()
  if (trigger?.isConnected) trigger.focus()
})

function close() {
  if (!busy.value) emit('close')
}
function keydown(event: KeyboardEvent) {
  if (event.key === 'Escape') {
    event.preventDefault()
    close()
  } else if (event.key === 'Tab') {
    event.preventDefault()
    if (!busy.value)
      (document.activeElement === cancel.value && confirm.value ? confirm.value : cancel.value)?.focus()
  }
}

// Never render an error message, alias or path. Accept only the server's fixed count format.
function dependencyCounts(detail: unknown) {
  if (typeof detail !== 'string') return []
  const match = /^profiles=(\d{1,16});files=(\d{1,16});jobs=(\d{1,16});workflows=(\d{1,16})$/.exec(detail)
  const result = match?.slice(1).map(Number) ?? []
  return result.every(Number.isSafeInteger) ? result : []
}

async function remove() {
  if (busy.value || failure.value || !active || !id || id !== props.id || kind !== props.kind) return
  busy.value = true
  dialog.value?.focus()
  try {
    const key = encodeURIComponent(id)
    // A lost response does not mean the server cancelled the deletion. Allow closing
    // the dialog after a timeout, without implying a failure or attempting a retry.
    await Promise.race([
      api.del(kind === 'file' ? `/api/v1/files/${key}/registration` : `/api/v1/references/${key}`),
      new Promise<never>((_, reject) => {
        timer = window.setTimeout(reject, 20_000)
      }),
    ])
  } catch (error) {
    if (!active) return
    const e = error as Partial<ApiError> | null
    if (e?.status === 409) {
      failure.value = 'blocked'
      if (e.body?.code === 'IN_USE') counts.value = dependencyCounts(e.body.detail)
    } else failure.value = 'unknown'
    busy.value = false
    await nextTick()
    if (active) cancel.value?.focus()
    return
  } finally {
    window.clearTimeout(timer)
  }
  if (active && id === props.id && kind === props.kind) emit('removed')
}
</script>

<template>
  <dialog
    ref="dialog"
    class="card removal"
    role="alertdialog"
    aria-modal="true"
    :aria-labelledby="label"
    :aria-describedby="label + '-body'"
    @cancel.prevent="close"
    @keydown.stop="keydown"
  >
    <div class="row">
      <span class="symbol"
        ><component :is="failure ? ShieldAlert : Unlink" :size="19" aria-hidden="true"
      /></span>
      <h2 :id="label">{{ title }}</h2>
    </div>
    <div :id="label + '-body'" class="stack muted" aria-live="polite">
      <template v-if="failure === 'blocked'">
        <p>
          {{
            en
              ? 'Removal blocked. Check linked profiles and files, tasks and workflows.'
              : '移除已被阻止。请检查关联的个人档案、文件、任务和工作流。'
          }}
        </p>
        <dl v-if="dependencies.length">
          <div v-for="item in dependencies" :key="item.label" class="row">
            <dt>{{ item.label }}</dt>
            <dd class="num">{{ item.count }}</dd>
          </div>
        </dl>
        <p v-if="counts[0]">
          {{
            en
              ? 'Profiles retained after authorization is revoked still depend on the file. Keep the registration if you need those profiles.'
              : '撤销授权后保留的档案仍依赖该文件。若要保留档案，请保留登记。'
          }}
        </p>
        <p v-if="counts[1]">
          {{
            en
              ? 'Check the linked files in the file library before unlinking this reference.'
              : '请先在文件库中核对关联文件，再决定是否解除参考绑定。'
          }}
        </p>
        <p v-if="counts[2] || counts[3]">
          {{
            en ? 'Wait for tasks and workflows to finish, then try again.' : '请等任务和工作流结束后再试。'
          }}
        </p>
      </template>
      <p v-else-if="failure">
        {{
          en
            ? 'Refresh the library to check the registration before trying again.'
            : '请刷新列表核实登记状态，再决定是否重试。'
        }}
      </p>
      <template v-else>
        <p>
          {{
            en
              ? 'The library will lose this registration and its match records. You can import the file again later.'
              : '库中的这条登记及相关匹配记录将被移除。之后可重新导入原文件。'
          }}
        </p>
        <p v-if="busy" role="status">{{ en ? 'Removing registration…' : '正在移除登记…' }}</p>
      </template>
      <div class="row kept">
        <HardDrive :size="18" aria-hidden="true" />
        <span>{{
          kind === 'reference'
            ? en
              ? 'FASTA and index files stay on disk.'
              : '磁盘上的 FASTA 和索引文件都会保留。'
            : en
              ? 'Original and index files stay on disk.'
              : '磁盘上的原文件和索引文件都会保留。'
        }}</span>
      </div>
    </div>
    <div class="row wrap actions">
      <button ref="cancel" type="button" class="btn" autofocus :disabled="busy" @click="close">
        {{ failure ? (en ? 'Close' : '关闭') : en ? 'Cancel' : '取消' }}
      </button>
      <button v-if="!failure" ref="confirm" type="button" class="btn danger" :disabled="busy" @click="remove">
        {{ en ? 'Remove registration' : '移除登记' }}
      </button>
    </div>
  </dialog>
</template>

<style scoped>
.removal {
  margin: auto;
  width: min(440px, calc(100vw - 32px));
  max-height: calc(100vh - 40px);
  overflow: auto;
  color: var(--text);
  padding: 22px;
}
.removal::backdrop {
  background: rgba(8, 17, 35, 0.56);
  backdrop-filter: blur(5px);
}
.symbol {
  background: var(--danger-soft);
  color: var(--danger);
  border-radius: 10px;
  padding: 9px;
  display: inline-flex;
}
h2 {
  font-size: 18px;
  margin: 0;
}
p,
dd,
dl {
  margin: 0;
}
.stack {
  gap: 12px;
  margin: 16px 0 20px;
}
dl {
  border: 1px solid var(--border);
  border-radius: 10px;
  padding: 6px 12px;
  color: var(--text);
}
dl .row {
  justify-content: space-between;
  padding: 5px 0;
}
dd {
  font-weight: 700;
}
.kept {
  background: var(--primary-soft);
  color: var(--text);
  padding: 12px;
  border-radius: 10px;
}
.kept svg {
  color: var(--primary);
  flex-shrink: 0;
}
.actions {
  justify-content: flex-end;
}
.actions .btn {
  max-width: 100%;
  white-space: normal;
  min-height: 40px;
  height: auto;
}
@media (max-width: 420px) {
  .actions .btn {
    width: 100%;
  }
}
</style>
