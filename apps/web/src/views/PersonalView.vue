<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { computed, nextTick, ref, shallowRef, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRoute, useRouter } from 'vue-router'
import {
  ClipboardCheck,
  ScanSearch,
  GitCompareArrows,
  ShieldCheck,
  Eraser,
  BookmarkCheck,
  CalendarDays,
  ChartNoAxesColumn,
} from 'lucide-vue-next'
import WatchReview from '../components/personal/WatchReview.vue'
import CoverageGaps from '../components/personal/CoverageGaps.vue'
import YearReview from '../components/personal/YearReview.vue'
import DeliveryCheck from '../components/personal/DeliveryCheck.vue'
import LocusCard from '../components/personal/LocusCard.vue'
import EvidenceChanges from '../components/personal/EvidenceChanges.vue'
import type { EvidenceLocus } from '../components/personal/evidenceChanges'
const { locale, t } = useI18n()
const l = (zh: string, en: string) => (locale.value === 'en' ? en : zh)
const route = useRoute(),
  router = useRouter()
const tab = computed(() => tabs.value.find((x) => x.id === route.query.tab)?.id ?? 'delivery')
const tabs = computed(() => [
  {
    id: 'delivery',
    icon: ClipboardCheck,
    title: t('nav.delivery'),
    desc: l('核对交付清单与文件完整性', 'Check deliveries and integrity'),
  },
  {
    id: 'coverage',
    icon: ChartNoAxesColumn,
    title: t('nav.gaps'),
    desc: l('逐位置检查低覆盖区间', 'Find low-depth intervals'),
  },
  {
    id: 'locus',
    icon: ScanSearch,
    title: t('nav.locus'),
    desc: l('从个人档案查看测序证据', 'Review a call in your profile'),
  },
  {
    id: 'changes',
    icon: GitCompareArrows,
    title: t('nav.changes'),
    desc: l('对比两个 ClinVar 版本', 'Compare two ClinVar snapshots'),
  },
  {
    id: 'watch',
    icon: BookmarkCheck,
    title: t('nav.watch'),
    desc: l('批量复查收藏的变异', 'Recheck favorite variants'),
  },
  {
    id: 'annual',
    icon: CalendarDays,
    title: t('nav.annual'),
    desc: l('回顾文件和任务趋势', 'Explore workspace activity'),
  },
])
const locus = shallowRef<EvidenceLocus>()
const revision = ref(0)
const target = ref<HTMLAnchorElement>()
function clear() {
  locus.value = undefined
  revision.value++
}
watch(tab, (next) => {
  if (next !== 'changes') locus.value = undefined
})
async function compare({ assembly, chr, pos, reference, alt }: EvidenceLocus) {
  locus.value = { assembly, chr, pos, reference, alt }
  const failure = await router.replace('/personal?tab=changes')
  if (failure) {
    locus.value = undefined
    return
  }
  await nextTick()
  target.value?.focus()
  target.value?.scrollIntoView?.({ block: 'nearest' })
}
// Decorative traces are independent of any sample.
const trace = Array.from({ length: 63 }, (_, i) => {
  const x = i * 8
  const mid = 89 + Math.sin(x / 88) * 30 - x * 0.064
  const height = Math.cos(x / 42) * 44
  return { x, a: mid - height, b: mid + height }
})
</script>
<template>
  <div class="page personal">
    <header class="banner">
      <svg class="trace" viewBox="0 0 490 160" aria-hidden="true" preserveAspectRatio="xMaxYMid slice">
        <defs>
          <linearGradient id="trace-color">
            <stop stop-color="#79e4fa" stop-opacity="0" />
            <stop offset=".46" stop-color="#81f5e3" />
            <stop offset="1" stop-color="#e2dcff" />
          </linearGradient>
          <pattern id="trace-grid" width="17" height="17" patternUnits="userSpaceOnUse">
            <circle cx="2" cy="2" r="1" fill="white" opacity=".18" />
          </pattern>
        </defs>
        <rect width="100%" height="100%" fill="url(#trace-grid)" />
        <g v-for="p in trace" :key="p.x" :opacity="Math.min(1, p.x / 235)">
          <line :x1="p.x" :x2="p.x" :y1="p.a" :y2="p.b" stroke="#b6e8ff" stroke-width="1.6" opacity=".39" />
          <circle :cx="p.x" :cy="p.a" :r="p.x % 40 === 0 ? 4 : 1.8" fill="#9affed" />
          <circle :cx="p.x" :cy="p.b" :r="p.x % 56 === 0 ? 4 : 1.8" fill="#d7c3ff" />
        </g>
        <polyline
          v-for="y in ['a', 'b'] as const"
          :key="y"
          :points="trace.map((p) => p.x + ',' + p[y]).join(' ')"
          stroke="url(#trace-color)"
          stroke-width="1.4"
          fill="none"
        />
      </svg>
      <div class="copy">
        <span><ShieldCheck :size="15" />{{ l('本地分析 · 按需查询', 'Local analysis · On demand') }}</span>
        <h1>{{ t('nav.personal') }}</h1>
        <p>
          {{
            l(
              '拿到测序文件后，从验收开始。已有档案可以直接查看位点。',
              'Start by checking your files, or go straight to a locus in your profile.',
            )
          }}
        </p>
      </div>
      <button id="personal-clear" class="clear" @click="clear">
        <Eraser :size="15" />{{ l('重置本页', 'Reset view') }}
      </button>
    </header>
    <nav :aria-label="t('nav.personal')">
      <router-link
        v-for="x in tabs"
        :key="x.id"
        custom
        :to="x.id === 'delivery' ? '/personal' : '/personal?tab=' + x.id"
        replace
        v-slot="{ href, navigate }"
      >
        <a
          :id="'personal-' + x.id"
          :ref="
            (el) => {
              if (x.id === 'changes') target = el as HTMLAnchorElement
            }
          "
          :href="href"
          :aria-current="tab === x.id ? 'page' : undefined"
          @click="navigate"
        >
          <span><component :is="x.icon" :size="20" /></span>
          <div>
            <strong>{{ x.title }}</strong
            ><small>{{ x.desc }}</small>
          </div>
        </a>
      </router-link>
    </nav>
    <div :key="revision" class="panel">
      <DeliveryCheck v-if="tab === 'delivery'" />
      <LocusCard v-else-if="tab === 'locus'" @compare="compare" />
      <EvidenceChanges v-else-if="tab === 'changes'" :locus="locus" />
      <CoverageGaps v-else-if="tab === 'coverage'" />
      <WatchReview v-else-if="tab === 'watch'" />
      <YearReview v-else />
    </div>
  </div>
</template>
<style scoped>
.personal {
  width: 100%;
  max-width: 1460px;
  margin: 0 auto;
  container-type: inline-size;
}
.banner {
  background:
    radial-gradient(ellipse at 78% 135%, #307e9d, transparent 50%),
    linear-gradient(112deg, #142848, #223c7b 54%, #513e97);
  border-radius: 18px;
  position: relative;
  overflow: hidden;
  padding: 22px 26px;
  color: white;
  isolation: isolate;
}
.trace {
  position: absolute;
  right: 0;
  top: 0;
  height: 100%;
  width: 46%;
  z-index: -1;
  mask-image: linear-gradient(90deg, transparent, #000 40%);
}
.copy {
  max-width: 60%;
}
.copy span,
.clear {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  font-size: 12px;
  font-weight: 600;
  color: #99f6e4;
}
h1 {
  font-size: clamp(24px, 3cqw, 31px);
  color: #fff;
  line-height: 1.35;
  margin: 5px 0;
  letter-spacing: -0.02em;
}
p {
  color: #deebff;
  margin: 0;
  font-size: 14px;
  line-height: 1.6;
}
.clear {
  position: absolute;
  right: 16px;
  bottom: 14px;
  border: 1px solid #ffffff52;
  border-radius: 9px;
  background: #112450aa;
  color: #fff;
  padding: 7px 11px;
  cursor: pointer;
}
.clear:hover {
  background: #12264c;
}
nav {
  display: grid;
  grid-template-columns: repeat(3, minmax(0, 1fr));
  gap: 12px;
}
nav a {
  display: flex;
  align-items: center;
  gap: 12px;
  padding: 14px 16px;
  border: 1px solid var(--border);
  border-radius: 14px;
  color: var(--text);
  text-decoration: none;
  background: var(--card);
}
nav a:hover,
nav a[aria-current] {
  border-color: var(--primary);
}
nav a[aria-current] {
  box-shadow: inset 0 0 0 1px var(--primary);
  background: var(--primary-soft);
  color: var(--primary);
}
nav span {
  display: grid;
  place-items: center;
  border-radius: 11px;
  background: var(--primary-soft);
  color: var(--primary);
  flex: none;
  width: 38px;
  height: 38px;
}
nav a[aria-current] span {
  background: var(--primary);
  color: var(--primary-ink);
}
small {
  display: block;
  color: var(--text-2);
  font-size: 12px;
  margin-top: 3px;
}
.panel {
  min-width: 0;
}
@container (min-width: 1160px) {
  nav {
    grid-template-columns: repeat(6, minmax(0, 1fr));
    gap: 10px;
  }
  nav a {
    padding: 13px 10px;
    gap: 8px;
    align-items: center;
  }
  nav span {
    width: 33px;
    height: 33px;
  }
  nav small {
    font-size: 11.5px;
    line-height: 1.4;
  }
}
@container (max-width:760px) {
  nav {
    gap: 6px;
  }
  nav a {
    flex-direction: column;
    padding: 10px 4px;
    text-align: center;
    font-size: 13px;
    gap: 5px;
  }
  nav span {
    width: 30px;
    height: 30px;
  }
  small {
    display: none;
  }
  .copy {
    max-width: 80%;
  }
  .banner {
    padding: 18px;
  }
  .trace {
    opacity: 0.45;
  }
  .clear {
    top: 12px;
    right: 12px;
    bottom: auto;
  }
}
@container (max-width:510px) {
  .copy {
    max-width: none;
  }
  .copy span {
    font-size: 11px;
  }
  p {
    font-size: 13px;
  }
  .banner {
    padding: 14px;
  }
  .clear {
    padding: 5px 7px;
  }
  .trace {
    opacity: 0.23;
  }
  .copy span {
    max-width: calc(100% - 83px);
    line-height: 1.3;
  }
  nav a {
    font-size: 12px;
  }
}
</style>
