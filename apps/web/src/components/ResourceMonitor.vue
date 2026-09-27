<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<!-- Task-Manager style monitor. Visible only while jobs are running;
     hidden automatically when the server reports the monitor idle. -->
<script setup lang="ts">
import { computed, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { Activity, ChevronDown, ChevronUp, Cpu, HardDrive, MemoryStick } from 'lucide-vue-next'
import LineChart from './LineChart.vue'
import { useLive } from '../stores/live'
import { bytes, speed } from '../utils/format'

const { t } = useI18n()
const live = useLive()
const tab = ref<'cpu' | 'mem' | 'disk'>('cpu')
const collapsed = ref(typeof window !== 'undefined' && window.innerWidth < 720)

const s = computed(() => live.samples)
const last = computed(() => s.value[s.value.length - 1])
const labels = computed(() => s.value.map((x) => new Date(x.time).toLocaleTimeString([], { hour12: false })))
const cpu = computed(() => s.value.map((x) => x.cpu_percent))
const mem = computed(() => s.value.map((x) => (x.memory_total ? (x.memory_used / x.memory_total) * 100 : 0)))
const rd = computed(() => s.value.map((x) => x.disk_read_bps))
const wr = computed(() => s.value.map((x) => x.disk_write_bps))

function spark(values: number[], max: number) {
  if (values.length < 2) return ''
  const w = 90
  const h = 28
  const m = max || Math.max(1, ...values)
  return values
    .slice(-40)
    .map((v, i, a) => `${i ? 'L' : 'M'}${((i / (a.length - 1)) * w).toFixed(1)},${(h - (Math.min(v, m) / m) * (h - 2) - 1).toFixed(1)}`)
    .join('')
}
const diskMax = computed(() => Math.max(1, ...rd.value, ...wr.value))
</script>

<template>
  <transition name="mon">
    <aside v-if="live.monitorActive && last" class="monitor" :class="{ collapsed }" aria-live="polite">
      <header>
        <Activity :size="16" class="pulse" />
        <b>{{ t('monitor.title') }}</b>
        <span class="muted small">{{ t('monitor.running', { n: last.active_jobs }) }}</span>
        <span class="spacer" />
        <span v-if="collapsed" class="small num mini">CPU {{ last.cpu_percent.toFixed(0) }}% · {{ t('monitor.memory') }} {{ mem[mem.length - 1].toFixed(0) }}%</span>
        <button class="btn ghost sm icon-only" :title="collapsed ? t('monitor.show') : t('monitor.hide')" @click="collapsed = !collapsed">
          <ChevronUp v-if="collapsed" :size="16" /><ChevronDown v-else :size="16" />
        </button>
      </header>
      <div v-if="!collapsed" class="body">
        <div class="tiles">
          <button :class="{ active: tab === 'cpu' }" @click="tab = 'cpu'">
            <span class="tt"><Cpu :size="14" /> {{ t('monitor.cpu') }}</span>
            <span class="tv num">{{ last.cpu_percent.toFixed(0) }}%</span>
            <svg class="spark" viewBox="0 0 90 28" preserveAspectRatio="none"><path :d="spark(cpu, 100)" /></svg>
          </button>
          <button :class="{ active: tab === 'mem' }" @click="tab = 'mem'">
            <span class="tt"><MemoryStick :size="14" /> {{ t('monitor.memory') }}</span>
            <span class="tv num">{{ bytes(last.memory_used) }} / {{ bytes(last.memory_total) }}</span>
            <svg class="spark" viewBox="0 0 90 28" preserveAspectRatio="none"><path :d="spark(mem, 100)" /></svg>
          </button>
          <button :class="{ active: tab === 'disk' }" @click="tab = 'disk'">
            <span class="tt"><HardDrive :size="14" /> {{ t('monitor.disk') }}</span>
            <span class="tv num">R {{ speed(last.disk_read_bps) }} · W {{ speed(last.disk_write_bps) }}</span>
            <svg class="spark" viewBox="0 0 90 28" preserveAspectRatio="none"><path :d="spark(rd.map((v, i) => v + wr[i]), diskMax * 2)" /></svg>
          </button>
        </div>
        <div class="chart">
          <LineChart
            v-if="tab === 'cpu'"
            :series="[{ name: t('monitor.cpu'), color: 'var(--series-1)', values: cpu }]"
            :labels="labels" :y-max="100" :y-format="(v) => v.toFixed(0) + '%'" :height="150"
          />
          <LineChart
            v-else-if="tab === 'mem'"
            :series="[{ name: t('monitor.memory'), color: 'var(--series-1)', values: mem }]"
            :labels="labels" :y-max="100" :y-format="(v) => v.toFixed(0) + '%'" :height="150"
          />
          <LineChart
            v-else
            :series="[
              { name: t('monitor.read'), color: 'var(--series-1)', values: rd },
              { name: t('monitor.write'), color: 'var(--series-2)', values: wr },
            ]"
            :labels="labels" :y-format="(v) => speed(v)" :height="150"
          />
          <div class="small muted" v-if="tab === 'cpu'">{{ t('monitor.cores', { n: last.cpu_count }) }}</div>
        </div>
        <table v-if="last.processes.length" class="table procs">
          <thead>
            <tr><th>{{ t('monitor.processes') }}</th><th>{{ t('monitor.pid') }}</th><th>CPU</th><th>{{ t('monitor.memory') }}</th><th>{{ t('monitor.read') }}</th><th>{{ t('monitor.write') }}</th></tr>
          </thead>
          <tbody>
            <tr v-for="p in last.processes" :key="p.pid">
              <td>{{ p.name }}</td><td class="num">{{ p.pid }}</td><td class="num">{{ p.cpu_percent.toFixed(1) }}%</td>
              <td class="num">{{ bytes(p.memory_bytes) }}</td><td class="num">{{ speed(p.read_bps) }}</td><td class="num">{{ speed(p.write_bps) }}</td>
            </tr>
          </tbody>
        </table>
      </div>
    </aside>
  </transition>
</template>

<style scoped>
.monitor {
  position: fixed; right: 20px; bottom: 20px; width: min(520px, calc(100vw - 32px)); z-index: 40;
  background: var(--card); border: 1px solid var(--border); border-radius: var(--radius); box-shadow: var(--shadow-lg);
}
.monitor header { display: flex; align-items: center; gap: 8px; padding: 10px 12px; border-bottom: 1px solid var(--border); }
.monitor.collapsed header { border-bottom: none; }
.pulse { color: var(--success); animation: pulse 1.6s infinite; }
@keyframes pulse { 50% { opacity: .35; } }
.body { padding: 12px; display: flex; flex-direction: column; gap: 10px; max-height: 70vh; overflow: auto; }
.tiles { display: grid; grid-template-columns: repeat(3, 1fr); gap: 8px; }
.tiles button {
  text-align: left; background: var(--card-2); border: 1px solid var(--border); border-radius: 10px; padding: 8px; cursor: pointer;
  color: var(--text); font: inherit; display: flex; flex-direction: column; gap: 2px; min-width: 0;
}
.tiles button.active { border-color: var(--primary); background: var(--primary-soft); }
.tt { display: flex; align-items: center; gap: 4px; font-size: 12px; color: var(--text-2); white-space: nowrap; }
.tv { font-size: 12.5px; font-weight: 600; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
.tiles svg.spark { width: 100%; height: 28px; }
.tiles svg.spark path { fill: none; stroke: var(--series-1); stroke-width: 1.6; vector-effect: non-scaling-stroke; }
.procs td, .procs th { padding: 6px 8px; font-size: 12px; }
.mini { color: var(--text-2); }
.mon-enter-active, .mon-leave-active { transition: all .25s; }
.mon-enter-from, .mon-leave-to { opacity: 0; transform: translateY(16px); }
@media (max-width: 560px) { .tiles { grid-template-columns: minmax(0, 1fr); } .monitor { right: 16px; bottom: 16px; } }
</style>
