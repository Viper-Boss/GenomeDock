<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { computed, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRouter } from 'vue-router'
import {
  ArrowRight,
  BookOpen,
  Check,
  Dna,
  Droplet,
  Eye,
  Palette,
  Waves,
  Ear,
  Milk,
  Ruler,
  Sun,
  FlaskConical,
  FileDown,
} from 'lucide-vue-next'
import TraitReport from '../components/TraitReport.vue'
import TraitAnalysis from '../components/TraitAnalysis.vue'
import { topics, type Bilingual } from './TraitsLibrary'

const { locale } = useI18n()
const router = useRouter()
const l = (zh: string, en: string) => (locale.value === 'en' ? en : zh)
const translate = (pair: Bilingual) => l(...pair)
const icons = {
  blood: Droplet,
  hair: Palette,
  eyes: Eye,
  texture: Waves,
  earwax: Ear,
  lactose: Milk,
  height: Ruler,
  skin: Sun,
  alcohol: FlaskConical,
}
const topic = ref(topics[0])
const index = ref(0)
const reporting = ref(false)
const answer = ref<boolean | null>(null)
const sample = computed(() => topic.value.examples[index.value])

function select(item: (typeof topics)[number]) {
  reporting.value = false
  if (item.id === topic.value.id) return
  topic.value = item
  index.value = 0
  answer.value = null
}
</script>

<template>
  <div class="page traits">
    <header class="page-head">
      <div>
        <h1 class="row wrap">
          <BookOpen class="icon" aria-hidden="true" />{{ l('遗传特征探索', 'Inherited traits') }}
          <span class="tag gray">{{ l('本地研究', 'Local research') }}</span>
        </h1>
        <p>
          {{
            l(
              '选择一个特征，对照图例了解遗传和环境的影响。默认不读取个人样本。单项分析和九项综合报告分别授权。',
              'Choose a trait to explore how genes and environment interact. Personal marker analysis is optional and requires an authorized profile.',
            )
          }}
        </p>
      </div>
      <button id="traits-report" class="btn primary" :aria-expanded="reporting" @click="reporting = !reporting">
        <FileDown :size="17" />{{ reporting ? l('关闭并清空', 'Close and clear') : l('综合 PDF 报告', 'Combined PDF') }}
      </button>
    </header>
    <div class="choices" role="group" :aria-label="l('选择特征', 'Choose a trait')">
      <button
        v-for="item in topics"
        :key="item.id"
        class="btn trait-choice"
        :data-trait="item.id"
        :aria-pressed="topic.id === item.id"
        @click="select(item)"
      >
        <component :is="icons[item.id]" :size="19" aria-hidden="true" />{{ translate(item.label) }}
      </button>
    </div>
    <TraitReport v-if="reporting" />
    <TraitAnalysis v-else :key="topic.id" :topic="topic.id" :title="translate(topic.label)" />
    <div class="grid content">
      <article class="card stack">
        <h2 aria-live="polite">{{ translate(topic.title) }}</h2>
        <p>{{ translate(topic.explanation) }}</p>
        <div class="illustration">
          <svg viewBox="0 0 210 150" width="210" aria-hidden="true">
            <g v-if="topic.id === 'blood'">
              <ellipse cx="105" cy="75" rx="70" ry="49" fill="#c73d55" />
              <ellipse cx="105" cy="71" rx="68" ry="46" fill="#fa6572" />
              <ellipse cx="105" cy="69" rx="41" ry="24" fill="#ce3b52" />
              <ellipse cx="105" cy="76" rx="34" ry="17" fill="#e75368" />
              <g
                v-for="i in 10"
                :key="i"
                :transform="`translate(${105 + 70 * Math.cos((i * Math.PI) / 5)}, ${73 + 48 * Math.sin((i * Math.PI) / 5)})`"
              >
                <g v-if="sample.markers?.includes(i % 2 ? 'A' : 'B')">
                  <rect
                    x="-11"
                    y="-11"
                    width="22"
                    height="22"
                    :rx="i % 2 ? 11 : 4"
                    :fill="i % 2 ? '#294aa2' : '#147963'"
                    stroke="#fff"
                    stroke-width="1.5"
                  />
                  <text text-anchor="middle" y="4.5" font-size="12" font-weight="700" fill="white">
                    {{ i % 2 ? 'A' : 'B' }}
                  </text>
                </g>
              </g>
            </g>
            <g v-else-if="topic.id === 'eyes'">
              <circle cx="105" cy="75" r="63" :fill="sample.tint" stroke="#222c40" stroke-width="4" />
              <path
                v-for="n in 84"
                :key="n"
                :transform="`rotate(${(n * 360) / 84} 105 75)`"
                :d="`M105 14 l2 ${18 + (n % 7) * 3}`"
                :stroke="n % 3 ? '#fff' : '#222c40'"
                opacity=".32"
                stroke-width="2"
              />
              <circle cx="105" cy="75" r="27" fill="#16212f" />
              <circle cx="83" cy="51" r="10" fill="#fff" opacity=".8" />
            </g>
            <g v-else-if="topic.id === 'earwax'">
              <circle cx="105" cy="75" r="64" fill="#e2b268" opacity=".14" />
              <g v-if="index === 0" fill="#ddba7a" stroke="#ac8540">
                <path
                  v-for="i in 8"
                  :key="i"
                  :transform="`rotate(${45 * i} 105 75) translate(0 ${(i % 2) * 17})`"
                  d="M86 31 l18 -8 5 10 -6 6 -13 5Z"
                />
              </g>
              <g v-else fill="#bb742c">
                <path d="M105 25C92 47 67 74 76 96a33 33 0 0 0 62-7Q140 70 105 25Z" />
                <path d="M86 88q1 13 13 15" fill="none" stroke="#ffdb97" stroke-width="6" stroke-linecap="round" />
              </g>
            </g>
            <g v-else-if="topic.id === 'lactose'">
              <path v-if="!index" d="M94 75H116" stroke="var(--deep)" stroke-width="6" />
              <g :transform="index ? 'translate(-22 0)' : ''">
                <path d="M31 75l17-29h34l17 29-17 29H48Z" fill="#4c88df" />
              </g>
              <g :transform="index ? 'translate(22 0)' : ''">
                <path d="M111 75l17-29h34l17 29-17 29h-34Z" fill="#20a798" />
              </g>
              <path v-if="index" d="M95 75h20m-10-10v20" stroke="var(--deep)" stroke-width="3" />
            </g>
            <g v-else-if="topic.id === 'height'">
              <rect
                v-for="(h, i) in [59, 76, 93, 71, 101]"
                :key="i"
                :x="26 + 34 * i"
                :y="130 - h"
                width="22"
                :height="h"
                rx="5"
                :fill="i % 2 ? '#16a394' : '#5387db'"
              />
              <path v-if="index" d="M10 50H200" stroke="var(--deep)" stroke-width="3" stroke-dasharray="6 4" />
            </g>
            <g v-else-if="topic.id === 'skin'">
              <rect x="16" y="29" width="178" height="96" rx="22" fill="#ecb69b" opacity="0.55" />
              <circle
                v-for="i in index ? 48 : 14"
                :key="i"
                :cx="30 + ((i * 53) % 148)"
                :cy="42 + ((i * 37) % 69)"
                r="4"
                fill="#975435"
              />
            </g>
            <g v-else-if="topic.id === 'alcohol'">
              <path d="M30 76H180" stroke="#8a9bbb" stroke-width="4" />
              <path
                :d="index ? 'M127 69l9 7-9 7' : 'M55 69l9 7-9 7'"
                fill="none"
                stroke="var(--deep)"
                stroke-width="4"
              />
              <circle
                v-for="i in [0, 1, 2]"
                :key="i"
                :cx="32 + i * 73"
                cy="76"
                r="20"
                :fill="i === index + 1 ? '#0a968b' : '#5683d3'"
                :opacity="i === index || i === index + 1 ? 1 : 0.35"
              />
              <text :x="index ? 141 : 68" y="42" text-anchor="middle" fill="var(--deep)" font-weight="600">
                {{ index ? 'ALDH2' : 'ADH1B' }}
              </text>
            </g>
            <g v-else :stroke="sample.tint ?? 'var(--deep)'" stroke-linecap="round" fill="none">
              <path
                v-for="i in 9"
                :key="i"
                :transform="`translate(${i * 13 + 40} 14)`"
                :stroke-width="topic.id === 'hair' ? 9 : 4"
                :d="
                  topic.id === 'hair'
                    ? 'M18 0 C18 65 -18 55 -18 122'
                    : ['M0 0 V122', 'M0 0 C-32 35 32 87 0 122', 'M0 0 q-15 15 0 30 t0 30 t0 30 t0 30'][index]
                "
              />
            </g>
          </svg>
          <div class="stack">
            <span class="small muted">{{ l('切换示意图', 'Compare illustrations') }}</span>
            <div class="row wrap">
              <button
                class="btn trait-example"
                v-for="(item, i) in topic.examples"
                :key="i"
                :aria-pressed="i === index"
                @click="index = i"
              >
                {{ translate(item.name) }}
              </button>
            </div>
            <p aria-live="polite">{{ translate(sample.detail) }}</p>
          </div>
        </div>
        <section class="limits">
          <h3>{{ l('解读边界', 'Limits of interpretation') }}</h3>
          <p>{{ translate(topic.limit) }}</p>
        </section>
      </article>

      <aside class="stack">
        <section class="card stack">
          <h3 class="row">
            <Dna class="icon" :size="19" aria-hidden="true" />{{
              l('在本地档案中查看基因', 'Find genes in local profiles')
            }}
          </h3>
          <div class="row wrap">
            <button
              v-for="gene in topic.genes"
              :key="gene"
              class="btn trait-gene"
              @click="router.push({ path: '/profiles', state: { gene } })"
            >
              {{ gene }} <ArrowRight :size="14" aria-hidden="true" />
            </button>
          </div>
          <p class="small muted">
            {{
              l(
                '仅查看已获授权的档案。检索不到记录时，个人情况未知。人群研究结果不能直接用来判断个人特征。',
                'Use authorised profiles only. Missing records leave the result unknown. Population findings cannot determine individual traits.',
              )
            }}
          </p>
        </section>
        <section class="card stack">
          <h3>{{ l('一分钟自测', 'Quick quiz') }}</h3>
          <p>{{ translate(topic.quiz.question) }}</p>
          <div class="row">
            <button
              class="btn trait-answer"
              v-for="option in [true, false]"
              :key="String(option)"
              :aria-pressed="answer === option"
              @click="answer = option"
            >
              <Check v-if="answer === option" :size="15" aria-hidden="true" />{{
                option ? l('是', 'Yes') : l('否', 'No')
              }}
            </button>
          </div>
          <div role="status">
            <p v-if="answer !== null" class="feedback">
              <b>{{ answer === topic.quiz.correct ? l('答对了。', 'Correct. ') : l('再想想。', 'Try again. ') }}</b
              >{{ translate(topic.quiz.why) }}
            </p>
          </div>
        </section>
      </aside>
    </div>
    <details class="card" :key="topic.id">
      <summary>
        {{ l('资料出处', 'Sources') }} · {{ translate(topic.label) }}
        <span class="muted small">{{ l('本地资料版 1', 'Local edition 1') }}</span>
      </summary>
      <p class="small muted">
        {{
          l(
            '仅展示可复制的网址，本页不会连接外部网站。',
            'Addresses are shown for copying. This page does not connect to external sites.',
          )
        }}
      </p>
      <p v-for="source in topic.sources" :key="source.url">
        {{ source.title }}<br /><code>{{ source.url }}</code>
      </p>
    </details>
  </div>
</template>

<style scoped>
.traits {
  line-height: 1.65;
  overflow-wrap: anywhere;
}
.icon,
.trait-gene {
  color: var(--primary);
}
p {
  margin: 0;
}
h2 {
  font-size: 19px;
}
h3 {
  font-size: 16px;
}
.choices {
  display: grid;
  grid-template-columns: repeat(3, minmax(0, 1fr));
  gap: 10px;
}
.trait-choice {
  height: auto;
  min-height: 48px;
  white-space: normal;
  padding: 8px;
}
.trait-choice {
  justify-content: flex-start;
  gap: 12px;
  padding: 10px 16px;
  border-color: var(--border);
}
.trait-choice svg {
  color: var(--primary);
  width: 32px;
  height: 32px;
  padding: 6px;
  background: var(--primary-soft);
  border-radius: 10px;
}
.trait-choice:nth-child(3n + 2) svg {
  color: var(--violet);
  background: var(--violet-soft);
}
.trait-choice:nth-child(3n + 3) svg {
  color: var(--success);
  background: var(--success-soft);
}
.trait-choice[aria-pressed='true'] svg {
  color: var(--primary-ink);
  background: var(--primary);
}
.page-head > div:first-child {
  flex: 1 1 420px;
}
@media (max-width: 680px) {
  .trait-choice {
    flex-direction: column;
    gap: 4px;
    font-size: 13px;
    padding: 8px 4px;
  }
  .choices {
    gap: 6px;
  }
}
.trait-choice svg {
  flex: none;
}
.btn[aria-pressed='true'] {
  border-color: var(--primary);
  background: var(--primary-soft);
  color: var(--deep);
  font-weight: 650;
}
.content {
  grid-template-columns: minmax(0, 2fr) minmax(300px, 1fr);
  align-items: start;
}
.illustration {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 16px;
  background: var(--card-2);
  border: 1px solid var(--border);
  padding: 18px;
  border-radius: var(--radius-sm);
}
.illustration svg {
  max-width: 100%;
  margin: auto;
}
.illustration .stack {
  flex: 1 1 220px;
}
.limits h3 {
  margin-bottom: 4px;
}
.feedback {
  color: var(--deep);
}
details p {
  margin-top: 10px;
}
summary {
  cursor: pointer;
}
summary span {
  margin-left: 12px;
}
code {
  user-select: all;
  color: var(--deep);
}
@media (max-width: 1120px) {
  .content {
    grid-template-columns: minmax(0, 1fr);
  }
}
@media (max-width: 359px) {
  .choices {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }
}
</style>
