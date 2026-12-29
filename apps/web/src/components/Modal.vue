<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import {
  nextTick,
  onActivated,
  onBeforeMount,
  onBeforeUnmount,
  onDeactivated,
  onUpdated,
  ref,
  useId,
} from 'vue'
import { useI18n } from 'vue-i18n'
import { X } from 'lucide-vue-next'
withDefaults(defineProps<{ title: string; width?: number }>(), { width: 560 })
const emit = defineEmits<{ close: [] }>()
const { t } = useI18n()
const heading = useId()
const dialog = ref<HTMLDialogElement>()
const closeButton = ref<HTMLButtonElement>()
let opener: HTMLElement | null = null
let active = false

function available(el: HTMLElement) {
  if (
    el.matches(':disabled, [type="hidden"], [aria-disabled="true"]') ||
    el.closest('[hidden], [inert], [aria-hidden="true"]')
  )
    return false
  if (el.checkVisibility) return el.checkVisibility({ visibilityProperty: true })
  for (let p: HTMLElement | null = el; p; p = p.parentElement) {
    const style = getComputedStyle(p)
    if (style.display === 'none' || style.visibility === 'hidden' || style.visibility === 'collapse')
      return false
  }
  return true
}
function activate() {
  if (active) return
  active = true
  opener = document.activeElement instanceof HTMLElement ? document.activeElement : null
  // Register before mounting children so dialogs opened together enter the
  // browser's modal stack from outermost to innermost.
  void nextTick(() => {
    const el = dialog.value
    if (!active || !el || el.open) return
    if (el.showModal && el.isConnected) el.showModal()
    else el.open = true
    const initial = Array.from(el.querySelectorAll<HTMLElement>('[autofocus]')).find(
      (item) => item.closest('dialog') === el && available(item),
    )
    const target = initial || closeButton.value
    target?.focus({ preventScroll: true })
  })
}
function deactivate() {
  if (!active) return
  active = false
  const previous = opener
  opener = null
  const el = dialog.value
  if (!el?.open) return
  if (el.close) el.close()
  else el.open = false
  // The opener may be disabled until its parent handles the close event.
  void nextTick(() => {
    if (
      !active &&
      previous?.isConnected &&
      available(previous) &&
      (!document.activeElement ||
        document.activeElement === document.body ||
        el.contains(document.activeElement))
    )
      previous.focus({ preventScroll: true })
  })
}
function onKey(e: KeyboardEvent) {
  const el = dialog.value
  if (!el?.open || e.defaultPrevented || e.isComposing) return
  if (e.key === 'Escape') {
    e.preventDefault()
    if (!e.repeat) emit('close')
    return
  }
  if (e.key !== 'Tab') return
  // Use the browser's normal keyboard behavior within the dialog. Only wrap
  // the ends, accounting for controls enabled or hidden while browsing.
  const candidates = Array.from(
    el.querySelectorAll<HTMLElement>(
      'a[href],button,input,select,textarea,summary,[contenteditable="true"],[tabindex]',
    ),
  )
  const canTab = (item: HTMLElement) => item.tabIndex >= 0 && item.closest('dialog') === el && available(item)
  const first = candidates.find(canTab)
  const last = candidates.reverse().find(canTab)
  if (document.activeElement === (e.shiftKey ? first : last) || document.activeElement === el) {
    e.preventDefault()
    const target = e.shiftKey ? last : first
    target?.focus()
  }
}
function recoverFocus() {
  // A selected folder can disappear from the DOM when its contents load.
  // A newly disabled submit button also drops focus to the document body.
  void nextTick(() => {
    if (dialog.value?.open && document.activeElement === document.body && !document.hidden)
      closeButton.value?.focus({ preventScroll: true })
  })
}
function onFocusOut(event: FocusEvent) {
  // Chrome blurs disabled controls after Vue's update. Never override a
  // deliberate transfer, in particular a nested dialog being opened.
  if (event.target instanceof HTMLElement && event.target.matches(':disabled')) recoverFocus()
}
onBeforeMount(activate)
onActivated(activate)
onUpdated(recoverFocus)
onDeactivated(deactivate)
onBeforeUnmount(deactivate)
</script>
<template>
  <dialog
    ref="dialog"
    class="backdrop"
    role="dialog"
    aria-modal="true"
    :aria-labelledby="heading"
    @mousedown.self="emit('close')"
    @focusout.stop="onFocusOut"
    @keydown.stop="onKey"
    @cancel.stop.prevent="emit('close')"
  >
    <div class="modal card" :style="{ width: `min(${width}px, calc(100vw - 32px))` }">
      <div class="mh">
        <b :id="heading">{{ title }}</b
        ><span class="spacer" /><button
          ref="closeButton"
          type="button"
          class="btn ghost sm icon-only"
          :aria-label="t('common.close')"
          @click="emit('close')"
        >
          <X :size="16" aria-hidden="true" />
        </button>
      </div>
      <div class="mb"><slot /></div>
      <div class="mf" v-if="$slots.footer"><slot name="footer" /></div>
    </div>
  </dialog>
</template>
<style scoped>
.backdrop[open] {
  position: fixed;
  inset: 0;
  margin: 0;
  width: 100%;
  max-width: none;
  height: 100%;
  max-height: none;
  border: 0;
  color: inherit;
  background: rgba(10, 20, 40, 0.45);
  z-index: 80;
  display: flex;
  align-items: flex-start;
  justify-content: center;
  padding: 8vh 0 0;
}
.backdrop::backdrop {
  background: transparent;
}
.modal {
  padding: 0;
  max-height: 84vh;
  display: flex;
  flex-direction: column;
  box-shadow: var(--shadow-lg);
}
.mh {
  display: flex;
  align-items: center;
  padding: 14px 16px;
  border-bottom: 1px solid var(--border);
  font-size: 16px;
}
.mb {
  padding: 16px;
  overflow: auto;
}
.mf {
  padding: 12px 16px;
  border-top: 1px solid var(--border);
  display: flex;
  justify-content: flex-end;
  gap: 8px;
}
</style>
