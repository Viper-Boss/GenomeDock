// SPDX-License-Identifier: AGPL-3.0-only
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { h, nextTick, ref } from 'vue'
import { i18n } from '../i18n'
import Modal from './Modal.vue'
import PathPicker from './PathPicker.vue'

const api = vi.hoisted(() => ({ post: vi.fn() }))
vi.mock('../api/client', () => ({ api }))
const language = i18n.global.locale.value
const options = () => ({ attachTo: document.body, global: { plugins: [i18n] } })
const close = '.mh button'
enableAutoUnmount(afterEach)
beforeEach(() => {
  vi.resetAllMocks()
  i18n.global.locale.value = 'zh-CN'
})
afterEach(() => {
  vi.restoreAllMocks()
  i18n.global.locale.value = language
})

it('labels the dialog and starts on close rather than a destructive confirmation', async () => {
  const w = mount(Modal, {
    ...options(),
    props: { title: '删除下载记录？' },
    slots: { default: '<label><input type="checkbox" />删除文件</label>', footer: '<button>删除</button>' },
  })
  await flushPromises()
  expect(w.get('dialog').attributes('aria-labelledby')).toBe(w.get('.mh b').attributes('id'))
  expect(w.get(close).attributes('aria-label')).toBe('关闭')
  expect(w.get(close).attributes('type')).toBe('button')
  expect(document.activeElement).toBe(w.get(close).element)
  await w.get(close).trigger('click')
  expect(w.emitted('close')).toHaveLength(1)
})

it('respects visible autofocus and wraps both ways around only enabled, visible controls', async () => {
  i18n.global.locale.value = 'en'
  const w = mount(Modal, {
    ...options(),
    props: { title: 'Verify' },
    slots: {
      default:
        '<input autofocus type="hidden" /><input autofocus disabled /><input autofocus id="initial" />',
      footer:
        '<button id="last">Cancel</button><input hidden /><div style="display:none"><button>Hide</button></div><button disabled>Save</button><button tabindex="-1">Skip</button>',
    },
  })
  await flushPromises()
  expect(w.get(close).attributes('aria-label')).toBe('Close')
  expect(document.activeElement).toBe(w.get('#initial').element)
  w.get<HTMLButtonElement>(close).element.focus()
  await w.get(close).trigger('keydown', { key: 'Tab', shiftKey: true })
  expect(document.activeElement).toBe(w.get('#last').element)
  await w.get('#last').trigger('keydown', { key: 'Tab' })
  expect(document.activeElement).toBe(w.get(close).element)
  w.get<HTMLButtonElement>('#last').element.disabled = true
  await w.get(close).trigger('keydown', { key: 'Tab', shiftKey: true })
  expect(document.activeElement).toBe(w.get('#initial').element)
})

it('keeps escape local to the active nested dialog and restores the correct opener at each level', async () => {
  const outer = ref(false),
    inner = ref(false)
  const w = mount(
    {
      setup: () => () =>
        h('div', [
          h('button', {
            id: 'launch',
            onClick: () => {
              outer.value = true
            },
          }),
          outer.value &&
            h(
              Modal,
              {
                title: 'Parent',
                onClose: () => {
                  outer.value = false
                },
              },
              {
                default: () => [
                  h('button', {
                    id: 'child',
                    onClick: () => {
                      inner.value = true
                    },
                  }),
                  inner.value &&
                    h(Modal, {
                      title: 'Child',
                      onClose: () => {
                        inner.value = false
                      },
                    }),
                ],
              },
            ),
        ]),
    },
    options(),
  )
  for (const id of ['#launch', '#child']) {
    w.get<HTMLButtonElement>(id).element.focus()
    await w.get(id).trigger('click')
    await flushPromises()
  }
  const child = w.get('dialog dialog .mh button')
  expect(document.activeElement).toBe(child.element)
  await child.trigger('keydown', { key: 'Escape', isComposing: true })
  await child.trigger('keydown', { key: 'Escape', repeat: true })
  expect(w.findAll('dialog')).toHaveLength(2)
  await child.trigger('keydown', { key: 'Escape' })
  await flushPromises()
  expect(w.findAll('dialog')).toHaveLength(1)
  expect(document.activeElement).toBe(w.get('#child').element)
  await w.get('#child').trigger('keydown', { key: 'Escape' })
  await flushPromises()
  expect(w.find('dialog').exists()).toBe(false)
  expect(document.activeElement).toBe(w.get('#launch').element)
})

it('allows the parent to refuse a native cancel while an operation is pending', async () => {
  const w = mount(Modal, { ...options(), props: { title: 'Pending' } })
  await flushPromises()
  const cancel = new Event('cancel', { cancelable: true })
  w.get('dialog').element.dispatchEvent(cancel)
  expect(cancel.defaultPrevented).toBe(true)
  expect(w.emitted('close')).toHaveLength(1)
  expect(w.get<HTMLDialogElement>('dialog').element.open).toBe(true)
  await w.get('.modal').trigger('mousedown')
  expect(w.emitted('close')).toHaveLength(1)
  await w.get('dialog').trigger('mousedown')
  expect(w.emitted('close')).toHaveLength(2)
})

it('restores a safe focus target when a directory refresh removes the active control', async () => {
  const present = ref(true)
  const w = mount(Modal, {
    ...options(),
    props: { title: 'Files' },
    slots: { default: () => (present.value ? h('button', { id: 'folder' }, 'Enter folder') : null) },
  })
  await flushPromises()
  w.get<HTMLButtonElement>('#folder').element.focus()
  present.value = false
  await flushPromises()
  expect(document.activeElement).toBe(w.get(close).element)
})

it('handles deferred browser focus loss after a button becomes disabled', async () => {
  const w = mount(Modal, {
    ...options(),
    props: { title: 'Pending' },
    slots: { default: '<button id="busy">Apply</button>' },
  })
  await flushPromises()
  const busy = w.get<HTMLButtonElement>('#busy').element
  busy.focus()
  // jsdom keeps focus on a disabled button. Reproduce the deferred
  // focusout event Chrome dispatches once focus has moved to body.
  busy.blur()
  busy.disabled = true
  busy.dispatchEvent(new FocusEvent('focusout', { bubbles: true }))
  await flushPromises()
  expect(document.activeElement).toBe(w.get(close).element)
})

it('wraps to the enabled picker actions after loading and returns to the re-enabled FASTA opener', async () => {
  const picking = ref(false)
  api.post.mockResolvedValue({ path: null, entries: [] })
  const w = mount(
    {
      setup: () => () =>
        h('div', [
          h('button', {
            id: 'pick',
            disabled: picking.value,
            onClick: () => {
              picking.value = true
            },
          }),
          h('button', { id: 'clear' }),
          picking.value &&
            h(PathPicker, {
              multiple: false,
              onClose: () => {
                picking.value = false
              },
            }),
        ]),
    },
    options(),
  )
  w.get<HTMLButtonElement>('#pick').element.focus()
  await w.get('#pick').trigger('click')
  await flushPromises()
  expect(document.activeElement).toBe(w.get(close).element)
  await w.get(close).trigger('keydown', { key: 'Tab', shiftKey: true })
  expect(document.activeElement).toBe(w.get('.mf button').element)
  await w.get('#picker-path').setValue('/demo/ref.fa')
  w.get<HTMLButtonElement>(close).element.focus()
  await w.get(close).trigger('keydown', { key: 'Tab', shiftKey: true })
  expect(document.activeElement).toBe(w.get('.mf .primary').element)
  await w.get('.mf .primary').trigger('keydown', { key: 'Escape' })
  await flushPromises()
  expect(document.activeElement).toBe(w.get('#pick').element)
  expect(api.post).toHaveBeenCalledTimes(1)
  await nextTick()
  expect(w.find('dialog').exists()).toBe(false)
})
