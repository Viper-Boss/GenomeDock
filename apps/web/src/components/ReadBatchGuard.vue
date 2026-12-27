<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
// The planner belongs to the current view. Never keep filenames, request IDs
// or a recovery token in a URL or browser storage.
import { onBeforeUnmount, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRouter } from 'vue-router'
import Modal from './Modal.vue'

const props = defineProps<{ pending: boolean; sending: boolean }>()
const emit = defineEmits<{ discard: [] }>()
const { locale } = useI18n()
const router = useRouter()
const asking = ref(false)
let pendingMove: ((go: boolean) => void) | undefined
function answer(go: boolean) {
  const resume = pendingMove
  pendingMove = undefined
  asking.value = false
  if (go && resume) emit('discard')
  resume?.(go)
}
function warn(event: BeforeUnloadEvent) {
  event.preventDefault()
  event.returnValue = true
}
watch(
  () => props.pending,
  (value, _, cleanup) => {
    if (!value) return
    window.addEventListener('beforeunload', warn)
    // A query change may also destroy the form or replace the current input.
    const unregister = router.beforeEach?.((to, from) => {
      if (to.path === '/login' || !props.pending || to.fullPath === from.fullPath) {
        answer(false)
        return true
      }
      answer(false)
      return new Promise<boolean>((resolve) => {
        pendingMove = resolve
        asking.value = true
      })
    })
    cleanup(() => {
      window.removeEventListener('beforeunload', warn)
      unregister?.()
      answer(false)
    })
  },
  { immediate: true, flush: 'sync' },
)
onBeforeUnmount(() => answer(false))
</script>

<template>
  <Modal
    v-if="asking"
    :title="locale === 'en' ? 'Leave this ZIP list?' : '离开这份归档清单？'"
    @close="answer(false)"
  >
    <p v-if="sending">
      {{
        locale === 'en'
          ? 'Submission is in progress. Leaving stops sending new requests. A request already sent may still be accepted.'
          : '正在提交。离开后不会再发送新请求，已经发出的请求仍有可能入队。'
      }}
    </p>
    <p>
      {{
        locale === 'en'
          ? 'Unsent groups and unconfirmed requests will be cleared from this page. Check Jobs before submitting again. Jobs already queued will continue.'
          : '离开后会清空本页未提交的分组和待核对的请求记录。已入队的任务会继续，请到任务中心核对后再决定是否重新提交。'
      }}
    </p>
    <template #footer>
      <button type="button" id="batch-leave-confirm" class="btn" @click="answer(true)">
        {{ locale === 'en' ? 'Clear and leave' : '清空并离开' }}
      </button>
      <button type="button" id="batch-leave-stay" class="btn primary" @click="answer(false)">
        {{ locale === 'en' ? 'Keep editing' : '保留清单' }}
      </button>
    </template>
  </Modal>
</template>
<style scoped>
p {
  line-height: 1.65;
}
p + p {
  margin-top: 8px;
}
</style>
