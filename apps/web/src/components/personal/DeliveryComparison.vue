<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { computed, nextTick, onDeactivated, ref, shallowRef, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import {
  ArrowRight,
  BookmarkPlus,
  ChevronLeft,
  ChevronRight,
  GitCompareArrows,
  TriangleAlert,
  X,
} from 'lucide-vue-next'
import { compareChecks, rememberChecks } from './deliveryComparison'
import { deliveryLabels, type DeliverySummary } from './deliveryReport'

const props = defineProps<{ summary: DeliverySummary; hasList: boolean; paused: boolean }>()
const emit = defineEmits<{ jump: [number: number, from: EventTarget | null]; leave: [] }>()
const { locale } = useI18n()
const l = (zh: string, en: string) => (locale.value === 'en' ? en : zh)
const labels = computed(() => deliveryLabels(props.summary, locale.value === 'en'))
const source = computed(() => ({
  ...labels.value.source,
  missing: l('清单未列出', 'Not in list'),
}))
function manualMatch(check: DeliverySummary['entries'][number]) {
  return check.state === 'match' && check.reason === 'unlisted'
}
const title = computed(() => l('更正前后对照', 'Compare results'))
const baseline = shallowRef<ReturnType<typeof rememberChecks>>()
const ready = computed(() => props.hasList && !props.paused)
const comparison = computed(() =>
  baseline.value && ready.value ? compareChecks(baseline.value, props.summary) : null,
)
const groups = ['open', 'resolved', 'stable'] as const
type Group = (typeof groups)[number]
const names = computed(() => ({
  open: l('仍需核对', 'To review'),
  resolved: l('清单新增一致', 'New list matches'),
  stable: l('仍然一致', 'Still matched'),
}))
const group = ref<Group>('open')
const page = ref(0)
const pageSize = 8
const rows = computed(() => comparison.value?.[group.value] ?? [])
const pages = computed(() => Math.ceil(rows.value.length / pageSize))
const visible = computed(() => rows.value.slice(page.value * pageSize, (page.value + 1) * pageSize))
const panel = ref<HTMLElement>()
const list = ref<HTMLElement>()
const startButton = ref<HTMLButtonElement>()
const endButton = ref<HTMLButtonElement>()
const container = ref<HTMLElement>()

// Replacing a list passes through a loading state. Keep the starting point
// through that transition, but never show results for a partial/failed read.
// Changing the selection or inspecting again unmounts this whole component.
watch(comparison, (next) => {
  if (next) {
    page.value = 0
    group.value = groups.find((key) => next[key].length) ?? 'open'
  } else if (
    baseline.value &&
    panel.value?.contains(document.activeElement) &&
    document.activeElement !== endButton.value
  ) {
    // A refresh can hide the focused row before the user moves on.
    panel.value.focus({ preventScroll: true })
  }
})
onDeactivated(() => {
  baseline.value = undefined
})

function start() {
  if (!ready.value || baseline.value) return
  emit('leave')
  baseline.value = rememberChecks(props.summary)
  nextTick(() => panel.value?.focus())
}
function end() {
  emit('leave')
  baseline.value = undefined
  nextTick(() => {
    if (startButton.value && !startButton.value.disabled) startButton.value.focus()
    else container.value?.closest('details')?.querySelector('summary')?.focus()
  })
}
function show(key: Group) {
  if (key === group.value || !comparison.value?.[key].length) return
  emit('leave')
  page.value = 0
  group.value = key
}
function turnPage(by: number) {
  const next = page.value + by
  if (next < 0 || next >= pages.value) return
  emit('leave')
  page.value = next
  nextTick(() => list.value?.querySelector('button')?.focus())
}
</script>

<template>
  <div ref="container" class="compare">
    <section
      v-if="baseline"
      ref="panel"
      class="panel"
      data-test="delivery-comparison"
      :aria-label="title"
      tabindex="-1"
    >
      <div class="row wrap">
        <GitCompareArrows :size="18" class="accent" aria-hidden="true" />
        <h4>{{ title }}</h4>
        <button
          ref="endButton"
          type="button"
          class="btn sm ghost"
          data-test="delivery-compare-end"
          @click="end"
        >
          <X :size="15" aria-hidden="true" />{{ l('结束对照', 'End comparison') }}
        </button>
      </div>
      <template v-if="comparison">
        <div class="context">
          <p>
            {{
              l(
                '按文件编号对照清单与本页实测值。更换清单不会重读文件。',
                'Compare list entries with checksums measured here. Replacing the list does not reread files.',
              )
            }}
          </p>
          <strong data-test="delivery-compare-issues" :class="{ warn: summary.flagged }">
            {{ l('清单问题行', 'Flagged lines') }}
            <span>{{ baseline.flagged }} → {{ summary.flagged }}</span>
          </strong>
        </div>
        <p v-if="comparison.lost" class="alert" role="status" data-test="delivery-compare-lost">
          <TriangleAlert :size="16" aria-hidden="true" />
          {{
            l(
              '原本一致的文件中有 ' + comparison.lost + ' 份需复核，已排在「仍需核对」最前面。',
              comparison.lost +
                (comparison.lost === 1 ? ' earlier match needs' : ' earlier matches need') +
                ' attention. Check the top of “To review”.',
            )
          }}
        </p>
        <div class="filters" role="group" :aria-label="l('按文件核对结果查看', 'Show files by result')">
          <button
            v-for="key in groups"
            :key="key"
            type="button"
            :data-test="'delivery-compare-' + key"
            :aria-pressed="group === key"
            :disabled="!comparison[key].length"
            @click="show(key)"
          >
            {{ names[key] }} <span>{{ comparison[key].length }}</span>
          </button>
        </div>
        <div class="row wrap">
          <p role="status">
            {{ names[group] }} · {{ rows.length }} {{ l('份文件', rows.length === 1 ? 'file' : 'files') }}
          </p>
          <div v-if="pages > 1" class="row pager">
            <button
              class="btn sm"
              type="button"
              data-test="delivery-compare-prev"
              :disabled="!page"
              :aria-label="l('上一页对照', 'Previous comparisons')"
              @click="turnPage(-1)"
            >
              <ChevronLeft :size="16" aria-hidden="true" />
            </button>
            <span aria-live="polite">{{ page + 1 }} / {{ pages }}</span>
            <button
              class="btn sm"
              type="button"
              data-test="delivery-compare-next"
              :disabled="page + 1 >= pages"
              :aria-label="l('下一页对照', 'Next comparisons')"
              @click="turnPage(1)"
            >
              <ChevronRight :size="16" aria-hidden="true" />
            </button>
          </div>
        </div>
        <ul ref="list" :aria-label="names[group]">
          <li
            v-for="{ before, after } in visible"
            :key="after.number"
            data-test="delivery-compare-row"
            :data-number="after.number"
            :data-before="before.state"
            :data-after="after.state"
          >
            <button
              type="button"
              class="result"
              data-test="delivery-compare-jump"
              :data-number="after.number"
              @click="emit('jump', after.number, $event.currentTarget)"
            >
              <b class="number">#{{ after.number }}</b>
              <span class="pair">
                <span v-for="(check, i) in [before, after]" :key="i" class="side">
                  <small>{{ i ? l('当前', 'Now') : l('记录时', 'Before') }}</small>
                  <strong :class="manualMatch(check) ? 'warn' : check.state">
                    {{
                      manualMatch(check) ? l('仅手填一致', 'Manual match only') : labels.status[check.state]
                    }}
                  </strong>
                  {{ manualMatch(check) ? source.missing : source[check.reason] }}
                </span>
              </span>
              <span class="go">{{ l('查看', 'View') }} <ArrowRight :size="14" aria-hidden="true" /></span>
            </button>
          </li>
        </ul>
        <p class="foot">
          {{
            l(
              '仅手填一致仍需核对清单。对照记录只在本页保留，导出时只用当前结果。',
              'Manual matches alone still need review. Only current results appear in the download.',
            )
          }}
        </p>
      </template>
      <p v-else role="status">
        {{
          l(
            '已保留记录。清单可用且核对恢复后继续对照。',
            'Previous results kept. Comparison resumes with a valid list when checks are ready.',
          )
        }}
      </p>
    </section>
    <div v-else-if="hasList" class="row wrap prompt">
      <button
        ref="startButton"
        class="btn sm"
        type="button"
        data-test="delivery-compare-start"
        :disabled="!ready"
        @click="start"
      >
        <BookmarkPlus :size="16" aria-hidden="true" />{{ l('记录当前状态', 'Keep current results') }}
      </button>
      <p>
        {{ l('换清单前先记录，便于对照更正前后的结果。', 'Compare with a corrected list in this view.') }}
      </p>
    </div>
  </div>
</template>

<style scoped>
.compare:empty {
  display: none;
}
.compare {
  container-type: inline-size;
  overflow-wrap: anywhere;
  font-size: 0.83rem;
  font-variant-numeric: tabular-nums;
  line-height: 1.5;
}
button {
  font: inherit;
  cursor: pointer;
}
.btn.sm {
  height: auto;
  min-height: 32px;
  padding-block: 5px;
  max-width: 100%;
  font-size: 0.82rem;
  white-space: normal;
}
.btn svg {
  flex: none;
}
p,
ul {
  margin: 0;
}
.prompt {
  gap: 8px 12px;
}
.prompt p {
  flex: 1 1 14rem;
}
.accent,
.prompt button,
.number,
.go,
.pending {
  color: var(--primary);
}
.panel,
ul {
  display: grid;
  grid-template-columns: minmax(0, 1fr);
  gap: 10px;
}
.panel {
  background: linear-gradient(150deg, var(--primary-soft), var(--card-2) 54%);
  border-radius: var(--radius);
  border: 1px solid var(--border);
  padding: 14px;
  scroll-margin-block-start: 12px;
}
.panel:focus-visible,
button:focus-visible {
  outline: 2px solid var(--primary);
  outline-offset: 2px;
}
h4 {
  font-size: 0.96rem;
  color: var(--text);
  flex: 1 1 auto;
}
.context {
  display: flex;
  align-items: baseline;
  flex-wrap: wrap;
  gap: 6px 16px;
}
.context p {
  flex: 1 1 16rem;
}
.context strong span {
  display: inline-block;
}
.context strong {
  color: var(--text);
}
.alert {
  display: flex;
  align-items: flex-start;
  gap: 7px;
  padding: 8px 10px;
  background: var(--warning-soft);
  border-radius: 8px;
  color: var(--warning);
}
.alert svg {
  flex: none;
  margin-top: 2px;
}
.filters {
  display: grid;
  grid-template-columns: repeat(3, minmax(0, 1fr));
  gap: 8px;
}
.filters button,
.result {
  border: 1px solid var(--border);
  background: var(--card);
  border-radius: 10px;
  color: var(--text-2);
  padding: 10px 12px;
  text-align: left;
  overflow-wrap: anywhere;
}
.filters button {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  justify-content: space-between;
  gap: 4px;
  font-weight: 600;
  min-height: 40px;
}
.filters button span {
  border-radius: 6px;
  padding-inline: 7px;
  background: var(--card-2);
  color: var(--text);
  font-weight: 700;
  font-size: 0.95rem;
}
.filters button[aria-pressed='true'] {
  color: var(--primary-ink);
  background: var(--primary);
  border-color: var(--primary);
}
.filters button[aria-pressed='true'] span {
  background: var(--card);
  color: var(--primary);
}
.filters button:disabled {
  background: transparent;
  cursor: default;
}
.result:hover,
.filters button:enabled:hover {
  border-color: var(--primary);
}
.pager {
  margin-inline-start: auto;
  flex-wrap: wrap;
}
ul {
  list-style: none;
  padding: 0;
  gap: 6px;
}
.result {
  width: 100%;
  display: grid;
  grid-template-columns: auto minmax(0, 1fr) auto;
  gap: 8px 14px;
  align-items: center;
}
.number {
  font-size: 0.95rem;
}
.pair {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 14px;
}
.side {
  font-size: 0.79rem;
}
.side + .side {
  border-inline-start: 1px solid var(--border);
  padding-inline-start: 14px;
}
.side small {
  font-size: inherit;
}
.side strong {
  display: block;
  font-size: 0.9rem;
  margin-block: 1px;
}
.match {
  color: var(--success);
}
.mismatch {
  color: var(--danger);
}
.warn,
.context .warn,
.review {
  color: var(--warning);
}
.go {
  display: inline-flex;
  align-items: center;
  justify-self: end;
  font-weight: 600;
  gap: 4px;
}
.foot {
  font-size: 0.79rem;
}
@container (max-width: 36rem) {
  .panel {
    padding: 10px;
    gap: 8px;
  }
  .filters button,
  .result {
    padding: 8px 10px;
  }
  .result {
    grid-template-columns: minmax(0, 1fr) auto;
  }
  .pair {
    grid-row: 2;
    grid-column: 1 / -1;
    gap: 8px;
  }
  .side + .side {
    padding-inline-start: 8px;
  }
}
@container (max-width: 27rem) {
  .filters {
    grid-template-columns: minmax(0, 1fr);
    gap: 5px;
  }
  .panel .ghost {
    padding-inline: 2px;
  }
}
@container (max-width: 14rem) {
  .pair {
    grid-template-columns: minmax(0, 1fr);
  }
  .side + .side {
    padding-inline-start: 0;
    border-inline-start: 0;
    padding-top: 6px;
    border-top: 1px solid var(--border);
  }
}
</style>
