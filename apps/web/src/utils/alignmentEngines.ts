// SPDX-License-Identifier: AGPL-3.0-only
import { computed, onBeforeUnmount, onMounted, ref, shallowRef, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { api, type ApiError } from '../api/client'
import type { EngineSet } from '../api/types'
import { useApp } from '../stores/app'
import { useLive } from '../stores/live'

export const minimapVersion = '2.31-r1302'
export function useAlignmentEngines(enabled: () => boolean = () => true) {
  const app = useApp()
  const live = useLive()
  const { locale } = useI18n()
  const l = (zh: string, en: string) => (locale.value === 'en' ? en : zh)
  const engines = shallowRef<EngineSet | null>(null)
  const loading = ref(false)
  const failed = ref(false)
  const inUse = ref(false)
  const mismatch = computed(
    () => engines.value?.minimap2?.ok === true && engines.value.minimap2.version !== minimapVersion,
  )
  const ready = computed(
    () => engines.value?.minimap2?.ok === true && !mismatch.value && engines.value.samtools?.ok === true,
  )
  const status = computed(() => {
    if (loading.value) return l('正在检测工具…', 'Checking engines…')
    if (inUse.value)
      return l(
        '正在使用或更新工具，请等任务结束后重新检测。',
        'Tools are in use or updating. Recheck after the job finishes.',
      )
    if (failed.value || !engines.value)
      return l('未能确认工具状态，请重试。', 'Engine status unavailable. Retry the check.')
    if (engines.value.minimap2?.ok !== true) return l('Minimap2 不可用', 'Minimap2 unavailable')
    if (mismatch.value) return l('Minimap2 版本不符', 'Minimap2 version mismatch')
    if (!ready.value) return l('samtools 不可用', 'samtools unavailable')
    return l('已就绪', 'Ready')
  })
  const guidance = computed(() => {
    if (ready.value || !engines.value) return ''
    const mm = mismatch.value || engines.value.minimap2?.ok !== true
    const custom = (mm ? engines.value.minimap2 : engines.value.samtools)?.source === 'override'
    const key = mm ? 'GENOMEDOCK_MINIMAP2' : 'GENOMEDOCK_SAMTOOLS'
    return custom
      ? l(
          '自定义引擎优先于内置版本。请检查 ' + key + '，更改环境变量后重启应用或服务。',
          'A custom engine takes precedence. Check ' +
            key +
            ' and restart the app or service after changing the variable.',
        )
      : l(
          '请检查安装包是否完整，或请管理员检查服务端的引擎目录。修复后重新检测。',
          'Check the installed package or ask your administrator to check the server engine directory. Re-detect after fixing it.',
        )
  })
  let pending: AbortController | undefined
  let probing = false
  async function check(manual = false) {
    // The POST itself emits engines_changed before the response arrives.
    // Do not let that event replace the probe with a cached GET.
    if (probing || (manual && loading.value) || !enabled()) return
    pending?.abort()
    const request = new AbortController()
    pending = request
    probing = manual
    loading.value = true
    failed.value = false
    inUse.value = false
    engines.value = null
    try {
      const data = manual
        ? await api.post<EngineSet>('/api/v1/engines/reprobe', {}, request.signal)
        : await api.get<EngineSet>('/api/v1/engines', request.signal)
      if (request.signal.aborted) return
      if (typeof data?.samtools?.ok !== 'boolean') throw Error('Invalid engine status')
      engines.value = data
      if (app.about && data.bcftools && data.bgzip && data.tabix && data.aria2c) app.about.engines = data
    } catch (e) {
      if (!request.signal.aborted) {
        failed.value = true
        inUse.value = manual && (e as ApiError | undefined)?.body?.code === 'IN_USE'
      }
    } finally {
      if (pending === request) {
        pending = undefined
        probing = false
        loading.value = false
      }
    }
  }
  onMounted(() => check())
  watch([enabled, () => live.enginesTick], () => check())
  onBeforeUnmount(() => pending?.abort())
  return { engines, loading, failed, ready, status, guidance, mismatch, reprobe: () => check(true) }
}
