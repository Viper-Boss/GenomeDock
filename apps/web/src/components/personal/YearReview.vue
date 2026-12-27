<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { computed, onMounted, onBeforeUnmount, ref, shallowRef } from 'vue'
import { useI18n } from 'vue-i18n'
import { CalendarDays, Printer, RefreshCw } from 'lucide-vue-next'
import { api } from '../../api/client'
import { bytes } from '../../utils/format'
import { downloadReport } from './localReport'
import { annualHtml, summarize, validateAnnual, type Annual } from './yearReview'

const { locale, t } = useI18n()
const en = computed(() => locale.value === 'en')
const l = (zh: string, english: string) => (en.value ? english : zh)
const years = ref<number[]>([]),
  chosen = ref<number | null>(null)
const data = shallowRef<Annual>()
const s = computed(() => (data.value ? summarize(data.value, en.value, t) : undefined))
const month = ref(1)
const active = computed(() => s.value?.months[month.value - 1])
const metric = ref<'files' | 'completed' | 'bytes'>('files')
const max = computed(() => Math.max(1, ...(s.value?.months.map((m) => m[metric.value]) ?? [])))
const loading = ref(false),
  failed = ref(false),
  confirming = ref(false),
  downloadFailed = ref(false)
let current: AbortController | undefined
async function load(year: number | null) {
  current?.abort()
  const ctrl = new AbortController()
  current = ctrl
  chosen.value = year
  data.value = undefined
  confirming.value = downloadFailed.value = failed.value = false
  loading.value = true
  try {
    const result = await api.post<Annual>('/api/v1/genome/year-review', { year }, ctrl.signal)
    if (ctrl.signal.aborted) return
    if (!validateAnnual(result, year)) {
      failed.value = true
      return
    }
    years.value = [...new Set([result.current_year, result.year, ...result.years])].sort((a, b) => b - a)
    data.value = result
    chosen.value = result.year
    month.value = s.value?.until ?? 1
  } catch {
    if (!ctrl.signal.aborted) failed.value = true
  } finally {
    if (!ctrl.signal.aborted) loading.value = false
  }
}
onMounted(() => load(null))
onBeforeUnmount(() => current?.abort())
function save() {
  if (!confirming.value || !s.value || s.value.empty) return
  confirming.value = false
  downloadFailed.value = false
  try {
    downloadReport(annualHtml(s.value, en.value), 'GenomeDock-Annual.html')
  } catch {
    downloadFailed.value = true
  }
}
</script>
<template>
  <section class="annual stack">
    <div class="card stack">
      <div class="row wrap">
        <span class="icon"><CalendarDays :size="21" /></span>
        <h2>{{ l('年度回顾', 'Year in review') }}</h2>
        <span class="spacer" />
        <select
          v-if="years.length"
          class="select"
          :value="chosen"
          :aria-label="l('选择 UTC 年份', 'Choose UTC year')"
          @change="load(Number(($event.target as HTMLSelectElement).value))"
        >
          <option v-for="y in years" :key="y" :value="y">{{ y }} · UTC</option>
        </select>
        <button class="btn sm" @click="load(chosen)" :disabled="loading">
          <RefreshCw :size="15" />{{ l('刷新', 'Refresh') }}
        </button>
        <button class="btn sm" v-if="s && !s.empty" :disabled="confirming" @click="confirming = true">
          <Printer :size="15" />{{ l('导出打印版', 'Export for print') }}
        </button>
      </div>
      <p v-if="loading" role="status">{{ l('正在汇总工作区记录…', 'Summarizing workspace records…') }}</p>
      <p v-else-if="failed" role="alert">
        {{
          l(
            '未取得完整年度统计。请检查本地服务并刷新。',
            'Complete annual statistics are unavailable. Check the local service and refresh.',
          )
        }}
      </p>
      <template v-else-if="s">
        <p>{{ s.scope }} {{ s.basis }}</p>
        <p v-if="s.excluded" class="note" role="status">{{ s.excluded }}</p>
        <div v-if="confirming" class="note stack">
          <p role="alert" id="annual-warning">
            {{
              l(
                '将下载本工作区全年的明文统计，不含文件名或路径。请避开云同步目录。用浏览器打开 HTML 后可打印或另存为 PDF。',
                'This unencrypted HTML contains annual workspace counts without filenames or paths. Avoid synced folders. Open it in a browser to print or save as PDF.',
              )
            }}
          </p>
          <div class="row wrap">
            <button class="btn sm" @click="confirming = false">{{ l('取消', 'Cancel') }}</button>
            <button class="btn primary sm" aria-describedby="annual-warning" @click="save">
              {{ l('确认下载', 'Confirm download') }} · {{ chosen }}
            </button>
          </div>
        </div>
        <p v-else-if="downloadFailed" role="alert">
          {{ l('未能发起下载，请检查本地权限。', 'Download could not start. Check local permissions.') }}
        </p>
        <div v-if="s.empty" class="note stack" role="status">
          <h3>{{ chosen }} · {{ l('暂无活动记录', 'No activity recorded') }}</h3>
          <p>
            {{
              l(
                '未找到当年登记且仍在库的文件或当年结束的任务。可切换年份或先登记文件。',
                'No retained files registered or tasks finished this year. Select another year or register a file.',
              )
            }}
          </p>
          <RouterLink to="/files">{{ l('前往文件库', 'Open files') }}</RouterLink>
        </div>
        <template v-else>
          <div class="totals">
            <div v-for="item in s.totals" :key="item.label">
              <small>{{ item.label }}</small
              ><b>{{ item.value }}</b>
            </div>
          </div>
          <div class="row wrap">
            <h3>{{ l('每月趋势', 'Monthly activity') }}</h3>
            <span class="spacer" />
            <div class="row wrap">
              <button
                v-for="m in ['files', 'bytes', 'completed'] as const"
                :key="m"
                class="btn sm"
                :aria-pressed="metric === m"
                @click="metric = m"
              >
                {{ s.names[m === 'files' ? 0 : m === 'bytes' ? 1 : 2] }}
              </button>
            </div>
          </div>
          <div class="trend">
            <button
              v-for="m in s.months"
              :key="m.month"
              class="month"
              :disabled="m.future"
              :aria-pressed="month === m.month"
              :aria-label="
                m.label +
                ' · ' +
                (m.future
                  ? l('未来月份', 'Future month')
                  : m.values.map((v, i) => s!.names[i] + ' ' + v).join(' · '))
              "
              @click="month = m.month"
            >
              <span class="bar"
                ><i v-if="!m.future && m[metric]" :style="{ height: (m[metric] / max) * 100 + '%' }"
              /></span>
              <small>{{ m.label }}</small>
            </button>
          </div>
          <div v-if="active" class="readout" aria-live="polite">
            <strong>{{ active.label }}</strong>
            <div v-for="(v, i) in active.values" :key="i">
              <small>{{ s.names[i] }}</small
              ><b>{{ v }}</b>
            </div>
          </div>
          <p>
            {{
              l(
                '选择月份看明细，条高按本年峰值缩放。',
                'Choose a month for details. Bars scale to the annual peak.',
              )
            }}
            {{ s.until < 12 ? l('斜纹为未来月份。', 'Hatching marks future months.') : '' }}
            {{ l('全年取消', 'Yearly cancellations') }}
            {{ s.cancelled }} · {{ l('中断', 'Interruptions') }} {{ s.interrupted }}
          </p>
        </template>
        <small
          >{{ l('统计时间', 'Generated') }} {{ s.date }} ·
          {{ l('仅在本地汇总，不含文件名或路径', 'Local aggregates without filenames or paths') }}</small
        >
      </template>
    </div>
    <template v-if="s && !s.empty">
      <div class="groups">
        <section v-for="(rows, i) in [s.formats, s.tasks]" :key="i" class="card stack">
          <h3>{{ i ? l('已完成任务类别', 'Completed tasks') : l('文件类型 · 按数量', 'File formats by count') }}</h3>
          <p v-if="!rows.length">
            {{
              i
                ? l('未记录已完成的任务。', 'No completed tasks recorded.')
                : l('没有符合条件的文件。', 'No qualifying files.')
            }}
          </p>
          <div v-for="r in rows" :key="r.label" class="item">
            <div class="row wrap">
              <span>{{ r.label }}</span>
              <span class="spacer" />
              <b v-if="i">{{ r.count }}</b>
              <span v-else>
                <b>{{ r.count }} {{ l('个', r.count === 1 ? 'file' : 'files') }}</b>
                <small> · {{ bytes(r.bytes) }}</small>
              </span>
            </div>
            <div class="line">
              <i :style="{ width: (r.count / Math.max(i ? s.completed : s.files, 1)) * 100 + '%' }" />
            </div>
          </div>
        </section>
      </div>
      <div v-if="s.files" class="card stack">
        <h3>{{ l('这批文件的校验记录', 'Verification records for these files') }}</h3>
        <div class="readout">
          <div v-for="item in s.checks" :key="item.label">
            <small>{{ item.label }}</small
            ><b>{{ item.value }}</b>
          </div>
        </div>
        <p>{{ s.caution }}</p>
      </div>
    </template>
  </section>
</template>
<style scoped>
.annual {
  container-type: inline-size;
  min-width: 0;
  font-variant-numeric: tabular-nums;
}
h2,
h3,
p {
  margin: 0;
}
h2 {
  font-size: 1.15rem;
}
h3 {
  font-size: 1rem;
}
small,
p {
  font-size: 0.84rem;
  line-height: 1.55;
  color: var(--text-2);
}
.icon {
  display: grid;
  place-items: center;
  border-radius: 13px;
  background: var(--primary-soft);
  color: var(--primary);
  width: 40px;
  height: 40px;
}
select.select {
  width: auto;
}
.note,
.totals div,
.readout {
  padding: 14px;
  border-radius: 14px;
  background: var(--card-2);
}
.totals,
.groups {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 12px;
}
.totals {
  grid-template-columns: repeat(4, minmax(0, 1fr));
}
.totals div:first-child {
  background: var(--primary-soft);
}
.totals b {
  display: block;
  font-size: 1.35rem;
  overflow-wrap: anywhere;
}
.trend {
  display: grid;
  grid-template-columns: repeat(12, minmax(0, 1fr));
  gap: 6px;
}
.month {
  display: grid;
  gap: 7px;
  grid-template-rows: 112px auto;
  padding: 5px 0;
  cursor: pointer;
  border-radius: 9px;
  background: transparent;
  border: 1px solid transparent;
}
.month[aria-pressed='true'],
.btn[aria-pressed='true'],
.month:enabled:hover {
  background: var(--primary-soft);
  border-color: var(--primary);
}
.month:disabled {
  cursor: default;
}
.bar {
  display: flex;
  align-items: end;
  justify-content: center;
  margin: 0 auto;
  width: 64%;
  max-width: 46px;
  background: var(--card-2);
  border-radius: 7px;
}
.month:disabled .bar {
  background: repeating-linear-gradient(135deg, transparent 0 5px, var(--border) 5px 7px);
}
.month:disabled small {
  color: var(--text-3);
}
i {
  display: block;
  width: 100%;
  min-height: 3px;
  background: linear-gradient(var(--primary), #158e9c);
  border-radius: 6px;
}
.readout {
  display: flex;
  gap: 12px;
  flex-wrap: wrap;
  align-items: center;
}
.readout div {
  display: grid;
  flex: auto;
}
.readout strong {
  color: var(--primary);
}
.item {
  font-size: 0.9rem;
}
.line {
  margin-top: 6px;
  background: var(--card-2);
  border-radius: 5px;
}
.line i {
  height: 5px;
  background: var(--primary);
}
.groups section + section .line i {
  background: #158e9c;
}
[role='alert'] {
  color: var(--danger);
}
@container (max-width:650px) {
  .totals {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }
  .groups {
    grid-template-columns: 1fr;
  }
  .trend {
    grid-template-columns: repeat(6, minmax(0, 1fr));
    gap: 4px;
  }
  .month {
    grid-template-rows: 72px auto;
  }
  .readout {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    align-items: start;
    overflow-wrap: anywhere;
  }
  .readout strong {
    grid-column: 1 / -1;
  }
  .totals b {
    font-size: 1.12rem;
  }
  .totals div {
    padding: 10px;
  }
}
</style>
