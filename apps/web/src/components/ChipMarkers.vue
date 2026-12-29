<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { computed, onBeforeUnmount, onDeactivated, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { Eye, EyeOff } from 'lucide-vue-next'
import { api } from '../api/client'
import type { Chip } from './chipReport'

const props = defineProps<{ chip: Chip & { token: string }; minor: string }>()
const { locale } = useI18n()
const l = (zh: string, en: string) => locale.value === 'en' ? en : zh
const topics = { eyes: ['眼睛颜色','Eye colour'], hair: ['发色','Hair colour'], texture: ['发质','Hair texture'],
  earwax: ['耳垢类型','Earwax'], blood: ['ABO 标记','ABO markers'], skin: ['色素','Pigmentation'],
  lactose: ['乳糖相关','Lactose'], alcohol: ['酒精代谢','Alcohol metabolism'], height: ['身高','Height'] }
type Marker = { topic: keyof typeof topics; rs: string; gene: string; status: string; genotype?: string; zh: string; en: string; source: string }
const rows = ref<Marker[]>([])
const observed = computed(() => rows.value.filter(row => row.status === 'observed'))
const loading = ref(false)
const failed = ref(false)
let current: AbortController | undefined
function clear() {
  current?.abort()
  current = undefined
  rows.value = []
  loading.value = false
  failed.value = false
}
watch([() => props.chip, () => props.minor], clear, {deep: true, flush: 'sync'})
onBeforeUnmount(clear)
onDeactivated(clear)
async function toggle() {
  if (rows.value.length || loading.value) return clear()
  const request = new AbortController()
  current = request
  loading.value = true
  failed.value = false
  try {
    const result = await api.post<Marker[]>('/api/v1/kinship/chip/markers', {
      chip: props.chip, consent: true, research_only: true, show_genotypes: true, minor: props.minor,
    }, request.signal)
    if (current === request) rows.value = result
  } catch {
    if (current === request) failed.value = true
  } finally {
    if (current === request) loading.value = false
  }
}
</script>
<template>
  <section class="card chip-markers">
    <h3>{{ l('芯片 A · 遗传特征位点','Chip A · Trait markers') }}</h3>
    <p>{{ l('仅在另有特征查看授权时打开。按所选版本的正链坐标显示分型，不预测外貌或血型。关闭即清空，不写入比对 PDF。','Open only with separate permission to view traits. Calls are matched by forward-strand position. No appearance or blood group predictions. Cleared on close and omitted from the comparison PDF.') }}</p>
    <button class="btn" type="button" id="chip-markers" :aria-expanded="!!rows.length" @click="toggle">
      <EyeOff v-if="rows.length || loading" :size="16" /><Eye v-else :size="16" />
      {{ loading ? l('停止读取','Cancel') : rows.length ? l('隐藏并清空','Hide and clear') : l('已获授权，查看分型','Authorized — view genotypes') }}
    </button>
    <p v-if="failed" role="alert">{{ l('未能读取，请重新预检。','Unable to read markers. Run the preview again.') }}</p>
    <template v-if="rows.length">
      <p role="status">{{ l('有可用分型的条目','Entries with calls') }} {{ observed.length }} / {{ rows.length }} · {{ l('无记录或未通过筛选均为未知。研究结论受人群和环境影响。','Missing or excluded calls are unknown. Associations vary by population and environment.') }}</p>
      <div class="markers">
        <details v-for="m in rows" :key="m.topic + m.rs">
          <summary>{{ topics[m.topic][locale === 'en' ? 1 : 0] }} · {{ m.gene }} <small>{{ m.rs }}</small>
            <b>{{ m.status === 'observed' ? m.genotype : m.status === 'mismatch' ? l('不相容','Mismatch') : m.status === 'unsupported' ? l('不支持','Unsupported') : l('未知','Unknown') }}</b>
          </summary>
          <p>{{ l(m.zh,m.en) }}</p>
          <small>{{ l('参考文献','Source') }} · {{ m.source }}</small>
        </details>
      </div>
    </template>
  </section>
</template>
<style scoped>
.chip-markers { padding: 1.15rem; line-height: 1.6; overflow-wrap: anywhere }
h3 { margin: 0 }
p, small { color: var(--muted); font-size: .88rem }
.markers { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(100%, 20rem), 1fr)); gap: .6rem; align-items: start }
details { padding: .8rem; border: 1px solid var(--border); border-radius: .75rem }
summary { cursor: pointer; font-size: .9rem }
b { color: var(--primary); margin-left: .5rem }
</style>
