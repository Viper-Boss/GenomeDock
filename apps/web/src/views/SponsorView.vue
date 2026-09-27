<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<!-- Sponsor page: the story, the roadmap and the ask. Deliberately dark in both themes; all assets are local. -->
<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, type Component } from 'vue'
import { useI18n } from 'vue-i18n'
import {
  ArrowDown, Check, Copy, Cpu, Dna, Droplet, Gift, Heart, HeartPulse, Infinity as InfinityIcon, Mail, Orbit, Rocket, ScanFace,
  ShieldCheck, Sparkles, Sprout, Globe, Wallet,
} from 'lucide-vue-next'
import qrcode from 'qrcode-generator'
import HelixCanvas from '../components/HelixCanvas.vue'
import { SPONSOR_CRYPTO, SPONSOR_INTL_URL } from '../sponsor.config'
import { openExternal } from '../utils/desktop'

const { t, tm, rt } = useI18n()
type Msg = Parameters<typeof rt>[0]
const list = (key: string) => (tm(key) as Msg[]).map((m) => rt(m))

// payment QR codes (optional image files)
const qrFiles = import.meta.glob('../assets/sponsor/*.{png,jpg,jpeg,webp}', { eager: true, import: 'default' }) as Record<string, string>
const qrImg = (name: string) => Object.entries(qrFiles).find(([k]) => k.split('/').pop()?.startsWith(name + '.'))?.[1]
const pays = computed(() => [
  { key: 'alipay', name: t('sponsor.alipay'), hint: t('sponsor.alipayHint'), img: qrImg('alipay'), mark: '支' },
  { key: 'wechat', name: t('sponsor.wechat'), hint: t('sponsor.wechatHint'), img: qrImg('wechat'), mark: '微' },
])

// crypto
const crypto = SPONSOR_CRYPTO.map((c) => {
  let svg = ''
  if (c.address) {
    const q = qrcode(0, 'M')
    q.addData(c.address)
    q.make()
    svg = q.createSvgTag({ cellSize: 4, margin: 2, scalable: true })
  }
  return { ...c, svg }
})
const copied = ref('')
async function copy(addr: string) {
  try {
    await navigator.clipboard.writeText(addr)
    copied.value = addr
    setTimeout(() => (copied.value = ''), 1600)
  } catch {
    /* clipboard unavailable */
  }
}

// story content
const letter = computed(() => list('sponsor.letter'))
const chapters = computed(() => list('sponsor.chapters'))
const icons: Component[] = [Dna, ScanFace, HeartPulse, Droplet, Sprout, Sparkles, InfinityIcon, Rocket]
const status = ['done', 'next', 'plan', 'dream', 'dream', 'dream', 'dream', 'dream'] as const
const chapterOf = [0, 0, 0, 1, 1, 2, 2, 3]
const stages = computed(() =>
  (tm('sponsor.stages') as { t: Msg; d: Msg }[]).map((s, i) => ({
    t: rt(s.t), d: rt(s.d), icon: icons[i], status: status[i], n: String(i + 1).padStart(2, '0'), chapter: chapterOf[i],
  })),
)
const byChapter = computed(() => chapters.value.map((title, c) => ({ title, items: stages.value.map((s, i) => ({ ...s, i })).filter((s) => s.chapter === c) })))
const afterIcons: Component[] = [Cpu, Gift, Globe]
const after = computed(() => (tm('sponsor.after') as { t: Msg; d: Msg }[]).map((s, i) => ({ t: rt(s.t), d: rt(s.d), icon: afterIcons[i] })))

// scroll effects: reveal, roadmap progress
const root = ref<HTMLElement | null>(null)
const tl = ref<HTMLElement | null>(null)
const progress = ref(0)
const lit = ref(-1)
let io: IntersectionObserver | null = null
function onScroll() {
  const el = tl.value
  if (!el) return
  const vh = window.innerHeight
  const r = el.getBoundingClientRect()
  progress.value = Math.max(0, Math.min(1, (vh * 0.62 - r.top) / r.height))
  let last = -1
  el.querySelectorAll<HTMLElement>('.ms').forEach((m) => {
    const b = m.getBoundingClientRect()
    if (b.top + b.height / 2 < vh * 0.62) last = Number(m.dataset.i)
  })
  lit.value = last
}
onMounted(() => {
  io = new IntersectionObserver(
    (entries) => entries.forEach((e) => { if (e.isIntersecting) { e.target.classList.add('in'); io?.unobserve(e.target) } }),
    { threshold: 0.15, rootMargin: '0px 0px -40px 0px' },
  )
  root.value?.querySelectorAll('.reveal').forEach((el) => io?.observe(el))
  window.addEventListener('scroll', onScroll, { capture: true, passive: true })
  window.addEventListener('resize', onScroll, { passive: true })
  onScroll()
})
onBeforeUnmount(() => {
  io?.disconnect()
  window.removeEventListener('scroll', onScroll, { capture: true })
  window.removeEventListener('resize', onScroll)
})

function go(id: string) {
  root.value?.querySelector('#' + id)?.scrollIntoView({ behavior: 'smooth', block: 'start' })
}

// gentle 3D tilt on the payment cards
function tilt(e: MouseEvent) {
  const el = e.currentTarget as HTMLElement
  const r = el.getBoundingClientRect()
  const x = (e.clientX - r.left) / r.width - 0.5
  const y = (e.clientY - r.top) / r.height - 0.5
  el.style.setProperty('--rx', `${(-y * 8).toFixed(2)}deg`)
  el.style.setProperty('--ry', `${(x * 10).toFixed(2)}deg`)
  el.style.setProperty('--gx', `${(x + 0.5) * 100}%`)
  el.style.setProperty('--gy', `${(y + 0.5) * 100}%`)
}
function untilt(e: MouseEvent) {
  const el = e.currentTarget as HTMLElement
  el.style.setProperty('--rx', '0deg')
  el.style.setProperty('--ry', '0deg')
}
</script>

<template>
  <div ref="root" class="sp">
    <!-- ============================== hero -->
    <section class="hero">
      <div class="aurora" aria-hidden="true"><i class="a1" /><i class="a2" /><i class="a3" /></div>
      <div class="gridbg" aria-hidden="true" />
      <HelixCanvas class="hero-helix" />
      <div class="hero-inner">
        <span class="eyebrow"><i class="live" />{{ t('sponsor.heroKicker') }}</span>
        <h1>
          <span class="l1">{{ t('sponsor.heroTitle1') }}</span>
          <span class="l2 grad-text">{{ t('sponsor.heroTitle2') }}</span>
        </h1>
        <p class="lead">{{ t('sponsor.heroSub') }}</p>
        <div class="cta">
          <button class="btn-primary" @click="go('ask')">
            <Heart :size="17" fill="currentColor" />{{ t('sponsor.heroCta') }}<span class="amt">{{ t('sponsor.askAmount') }}</span>
          </button>
          <button class="btn-ghost" @click="go('letter')">{{ t('sponsor.heroMore') }}<ArrowDown :size="16" /></button>
        </div>
      </div>
      <div class="scroll-hint" aria-hidden="true"><span /></div>
    </section>

    <!-- ============================== letter -->
    <section id="letter" class="sec letter">
      <div class="wrap narrow">
        <span class="eyebrow reveal">{{ t('sponsor.letterKicker') }}</span>
        <h2 class="reveal">{{ t('sponsor.letterTitle') }}</h2>
        <article class="paper reveal">
          <svg class="quote" viewBox="0 0 48 36" aria-hidden="true"><path d="M0 36V20C0 8 7 1 19 0l2 5C13 7 10 12 10 18h9v18H0Zm27 0V20C27 8 34 1 46 0l2 5c-8 2-11 7-11 13h9v18H27Z" /></svg>
          <p v-for="(p, i) in letter" :key="i" class="reveal" :class="{ first: i === 0, invite: i === 3 }" :style="{ transitionDelay: 0.08 * i + 's' }">{{ p }}</p>
          <footer class="sign">
            <span class="sig-line" />
            <Dna :size="16" />
            <span>{{ t('sponsor.letterSign') }}</span>
          </footer>
        </article>
      </div>
    </section>

    <!-- ============================== roadmap -->
    <section class="sec road">
      <div class="wrap">
        <header class="sec-head">
          <span class="eyebrow reveal">{{ t('sponsor.roadKicker') }}</span>
          <h2 class="reveal">{{ t('sponsor.roadTitle') }}</h2>
          <p class="reveal">{{ t('sponsor.roadSub') }}</p>
        </header>
        <div ref="tl" class="tl">
          <div class="rail" aria-hidden="true"><div class="rail-fill" :style="{ height: progress * 100 + '%' }"><i class="spark" /></div></div>
          <template v-for="(ch, c) in byChapter" :key="c">
            <div class="chapter reveal"><span>{{ ch.title }}</span></div>
            <div
              v-for="s in ch.items"
              :key="s.i"
              class="ms reveal"
              :class="[s.status, s.i % 2 ? 'right' : 'left', { lit: s.i <= lit }]"
              :data-i="s.i"
            >
              <div class="node"><component :is="s.icon" :size="20" /></div>
              <div class="mcard">
                <div class="meta">
                  <span class="no">{{ s.n }}</span>
                  <span class="pill" :class="s.status">{{ t('sponsor.status.' + s.status) }}</span>
                </div>
                <h3>{{ s.t }}</h3>
                <p>{{ s.d }}</p>
              </div>
            </div>
          </template>
          <div class="finale-node reveal" aria-hidden="true"><Orbit :size="22" /></div>
        </div>
        <p class="road-note reveal"><ShieldCheck :size="16" />{{ t('sponsor.roadNote') }}</p>
      </div>
    </section>

    <!-- ============================== ask -->
    <section id="ask" class="sec ask">
      <div class="ask-glow" aria-hidden="true" />
      <div class="wrap">
        <header class="ask-head">
          <span class="eyebrow gold reveal">{{ t('sponsor.askKicker') }}</span>
          <h2 class="reveal">{{ t('sponsor.askTitle') }}</h2>
          <div class="amount reveal"><span class="shine">{{ t('sponsor.askAmount') }}</span></div>
          <p class="ask-sub reveal">{{ t('sponsor.askSub') }}</p>
          <p class="ask-sub2 reveal">{{ t('sponsor.askSub2') }}</p>
        </header>

        <div class="pay">
          <div
            v-for="(p, i) in pays"
            :key="p.key"
            class="paycard reveal"
            :class="p.key"
            :style="{ transitionDelay: i * 0.1 + 's' }"
            @mousemove="tilt"
            @mouseleave="untilt"
          >
            <div class="pc-head">
              <span class="mark">{{ p.mark }}</span>
              <b>{{ p.name }}</b>
            </div>
            <div class="qr-frame">
              <img v-if="p.img" :src="p.img" :alt="p.name" draggable="false" />
              <div v-else class="qr-missing">{{ t('sponsor.qrMissing') }}</div>
            </div>
            <div class="pc-hint">{{ p.hint }}</div>
            <i class="sheen" aria-hidden="true" />
          </div>
        </div>
        <p class="paynote reveal"><Mail :size="16" />{{ t('sponsor.note') }}</p>

        <div class="crypto reveal">
          <div class="crypto-head">
            <div class="ch-ic"><Wallet :size="20" /></div>
            <div>
              <b>{{ t('sponsor.cryptoTitle') }}</b>
              <p>{{ t('sponsor.cryptoSub') }}</p>
            </div>
          </div>
          <div class="chains">
            <div v-for="c in crypto" :key="c.symbol + c.network" class="chain" :class="{ soon: !c.address }" :style="{ '--c': c.color }">
              <div class="chain-top">
                <span class="coin">{{ c.symbol.slice(0, 1) }}</span>
                <div>
                  <b>{{ c.symbol }}</b>
                  <small>{{ c.network }}</small>
                </div>
              </div>
              <template v-if="c.address">
                <div class="cqr" v-html="c.svg" />
                <code class="addr">{{ c.address }}</code>
                <button class="copy" @click="copy(c.address)">
                  <component :is="copied === c.address ? Check : Copy" :size="14" />{{ copied === c.address ? t('sponsor.copied') : t('sponsor.copyAddr') }}
                </button>
              </template>
              <div v-else class="soon-box">{{ t('sponsor.cryptoSoon') }}</div>
            </div>
          </div>
          <p class="crypto-warn"><ShieldCheck :size="15" />{{ t('sponsor.cryptoWarn') }}</p>
        </div>
        <div v-if="SPONSOR_INTL_URL" class="intl-row reveal">
          <button class="btn-ghost" @click="openExternal(SPONSOR_INTL_URL)"><Globe :size="16" />{{ t('sponsor.intl') }}</button>
        </div>
      </div>
    </section>

    <!-- ============================== promise -->
    <section class="sec after">
      <div class="wrap">
        <header class="sec-head">
          <span class="eyebrow reveal">{{ t('sponsor.afterKicker') }}</span>
          <h2 class="reveal">{{ t('sponsor.afterTitle') }}</h2>
        </header>
        <div class="after-grid">
          <div v-for="(a, i) in after" :key="i" class="acard reveal" :style="{ transitionDelay: i * 0.1 + 's' }">
            <span class="aidx">0{{ i + 1 }}</span>
            <div class="aic"><component :is="a.icon" :size="22" /></div>
            <h3>{{ a.t }}</h3>
            <p>{{ a.d }}</p>
          </div>
        </div>
      </div>
    </section>

    <!-- ============================== close -->
    <section class="closing">
      <div class="beat reveal"><Heart :size="26" fill="currentColor" /></div>
      <p class="reveal">{{ t('sponsor.thanks') }}</p>
    </section>
  </div>
</template>

<style scoped>
.sp {
  --ink: #f2f5ff; --ink-2: #aeb9d4; --ink-3: #7481a0; --line: rgba(255, 255, 255, .08); --glass: rgba(255, 255, 255, .035);
  --cyan: #5ee1ff; --violet: #a48bff; --pink: #ff78b4; --gold: #ffd27a; --green: #43e0a0;
  background: #05070f; color: var(--ink); min-height: 100%; overflow: hidden; position: relative;
  font-feature-settings: "palt";
}
h1, h2, h3, p { margin: 0; }
button { font: inherit; }
.wrap { max-width: 1080px; margin: 0 auto; padding: 0 28px; position: relative; }
.narrow { max-width: 760px; }
.sec { position: relative; padding: 120px 0; }
.sec-head { text-align: center; display: flex; flex-direction: column; align-items: center; gap: 14px; margin-bottom: 64px; }
.sec-head h2, .letter h2, .ask h2 { font-size: clamp(30px, 4.2vw, 48px); font-weight: 800; letter-spacing: .01em; line-height: 1.2; }
.sec-head p { color: var(--ink-2); font-size: 17px; max-width: 560px; line-height: 1.8; }
.eyebrow {
  display: inline-flex; align-items: center; gap: 8px; font-size: 12.5px; font-weight: 650; letter-spacing: .22em; text-transform: uppercase;
  color: var(--cyan); padding: 6px 14px; border-radius: 99px; border: 1px solid rgba(94, 225, 255, .25); background: rgba(94, 225, 255, .06);
}
.eyebrow.gold { color: var(--gold); border-color: rgba(255, 210, 122, .3); background: rgba(255, 210, 122, .07); }
.grad-text { background: linear-gradient(100deg, #fff 0%, var(--cyan) 35%, var(--violet) 65%, var(--pink) 100%); -webkit-background-clip: text; background-clip: text; color: transparent; }

/* ------------------------------------------------------------ hero */
.hero { position: relative; min-height: min(92vh, 820px); display: flex; align-items: center; padding: 80px 0 120px; isolation: isolate; }
.aurora i { position: absolute; border-radius: 50%; filter: blur(90px); opacity: .55; z-index: -2; }
.aurora .a1 { width: 620px; height: 620px; background: #3b2a9a; top: -220px; right: -120px; animation: float1 18s ease-in-out infinite; }
.aurora .a2 { width: 520px; height: 520px; background: #0d5b86; bottom: -240px; left: -160px; animation: float2 22s ease-in-out infinite; }
.aurora .a3 { width: 360px; height: 360px; background: #8a1f5c; top: 30%; left: 40%; opacity: .28; animation: float1 26s ease-in-out infinite reverse; }
.gridbg {
  position: absolute; inset: 0; z-index: -1; opacity: .35;
  background-image: linear-gradient(var(--line) 1px, transparent 1px), linear-gradient(90deg, var(--line) 1px, transparent 1px);
  background-size: 56px 56px; mask-image: radial-gradient(ellipse 70% 60% at 60% 40%, #000 20%, transparent 75%);
}
.hero-helix { position: absolute !important; right: 0; top: 0; width: 56%; height: 100%; z-index: -1; }
.hero-inner { position: relative; width: 100%; max-width: 1080px; margin: 0 auto; padding: 0 28px; display: flex; flex-direction: column; align-items: flex-start; gap: 26px; }
.hero h1 { display: flex; flex-direction: column; gap: 6px; font-weight: 850; line-height: 1.08; letter-spacing: -.005em; max-width: 640px; }
.hero .l1 { font-size: clamp(34px, 5vw, 60px); color: var(--ink); animation: rise .9s cubic-bezier(.2, .8, .2, 1) both; }
.hero .l2 { font-size: clamp(38px, 6vw, 72px); animation: rise .9s .12s cubic-bezier(.2, .8, .2, 1) both; padding-bottom: 6px; }
.lead { color: var(--ink-2); font-size: 17.5px; line-height: 1.85; max-width: 540px; animation: rise .9s .24s cubic-bezier(.2, .8, .2, 1) both; }
.cta { display: flex; gap: 14px; flex-wrap: wrap; animation: rise .9s .36s cubic-bezier(.2, .8, .2, 1) both; }
.btn-primary {
  display: inline-flex; align-items: center; gap: 10px; border: 0; cursor: pointer; color: #1b0f24; font-weight: 750; font-size: 15.5px;
  padding: 14px 22px; border-radius: 99px; background: linear-gradient(100deg, #ffe39a, var(--gold) 40%, #ff9fc8);
  box-shadow: 0 10px 40px rgba(255, 170, 120, .35), inset 0 1px 0 rgba(255, 255, 255, .6); transition: transform .2s, box-shadow .2s;
}
.btn-primary:hover { transform: translateY(-2px); box-shadow: 0 16px 50px rgba(255, 170, 120, .5), inset 0 1px 0 rgba(255, 255, 255, .6); }
.btn-primary .amt { background: rgba(27, 15, 36, .12); border-radius: 99px; padding: 2px 10px; font-size: 13.5px; }
.btn-ghost {
  display: inline-flex; align-items: center; gap: 8px; cursor: pointer; color: var(--ink); font-weight: 600; font-size: 15px;
  padding: 13px 20px; border-radius: 99px; background: rgba(255, 255, 255, .05); border: 1px solid rgba(255, 255, 255, .14); backdrop-filter: blur(8px);
  transition: background .2s, border-color .2s;
}
.btn-ghost:hover { background: rgba(255, 255, 255, .1); border-color: rgba(255, 255, 255, .28); }
.live { width: 7px; height: 7px; border-radius: 50%; background: var(--cyan); box-shadow: 0 0 0 0 rgba(94, 225, 255, .6); animation: live 2s infinite; }
.scroll-hint { position: absolute; left: 50%; bottom: 32px; width: 24px; height: 38px; border: 2px solid rgba(255, 255, 255, .25); border-radius: 14px; transform: translateX(-50%); }
.scroll-hint span { position: absolute; left: 50%; top: 7px; width: 4px; height: 8px; border-radius: 4px; background: var(--ink-2); transform: translateX(-50%); animation: wheel 1.8s ease-in-out infinite; }

/* ------------------------------------------------------------ letter */
.letter { background: linear-gradient(180deg, transparent, rgba(164, 139, 255, .04) 50%, transparent); }
.letter .narrow { display: flex; flex-direction: column; align-items: center; gap: 16px; }
.paper {
  position: relative; margin-top: 30px; padding: 56px 56px 44px; border-radius: 28px; width: 100%;
  background: linear-gradient(160deg, rgba(255, 255, 255, .06), rgba(255, 255, 255, .02)); border: 1px solid var(--line);
  box-shadow: 0 30px 80px rgba(0, 0, 0, .45), inset 0 1px 0 rgba(255, 255, 255, .06); display: flex; flex-direction: column; gap: 20px;
}
.quote { position: absolute; top: -18px; left: 44px; width: 52px; fill: var(--violet); opacity: .9; filter: drop-shadow(0 6px 20px rgba(164, 139, 255, .5)); }
.paper p { font-size: 17.5px; line-height: 2; color: #d7def0; }
.paper p.first { font-size: 21px; color: var(--ink); font-weight: 650; }
.paper p.invite { font-size: 20px; font-weight: 700; color: var(--ink); padding: 14px 20px; border-left: 3px solid var(--gold); background: linear-gradient(90deg, rgba(255, 210, 122, .1), transparent); border-radius: 0 12px 12px 0; }
.sign { display: flex; align-items: center; gap: 10px; justify-content: flex-end; color: var(--ink-2); font-size: 15px; margin-top: 6px; }
.sig-line { width: 48px; height: 1px; background: linear-gradient(90deg, transparent, var(--ink-3)); }
.sign svg { color: var(--cyan); }

/* ------------------------------------------------------------ roadmap */
.tl { position: relative; padding: 10px 0 40px; }
.rail { position: absolute; left: 50%; top: 0; bottom: 0; width: 2px; transform: translateX(-50%); background: rgba(255, 255, 255, .07); border-radius: 2px; }
.rail-fill { position: relative; width: 100%; background: linear-gradient(180deg, var(--green), var(--cyan) 25%, var(--violet) 55%, var(--pink) 80%, var(--gold)); border-radius: 2px; box-shadow: 0 0 18px rgba(94, 225, 255, .6); transition: height .15s linear; }
.spark { position: absolute; left: 50%; bottom: -6px; width: 12px; height: 12px; border-radius: 50%; background: #fff; transform: translateX(-50%); box-shadow: 0 0 20px 6px rgba(255, 255, 255, .6), 0 0 40px 14px rgba(94, 225, 255, .4); }
.chapter { position: relative; display: flex; justify-content: center; margin: 56px 0 26px; }
.chapter:first-of-type { margin-top: 0; }
.chapter span {
  position: relative; z-index: 1; font-size: 13px; font-weight: 700; letter-spacing: .2em; color: var(--ink); padding: 8px 18px; border-radius: 99px;
  background: #0b0f1d; border: 1px solid rgba(255, 255, 255, .14); box-shadow: 0 0 0 6px #05070f;
}
.ms { position: relative; display: grid; grid-template-columns: 1fr 64px 1fr; align-items: center; margin: 18px 0; }
.ms .node {
  grid-column: 2; justify-self: center; width: 48px; height: 48px; border-radius: 50%; display: grid; place-items: center; z-index: 1;
  background: #0b0f1d; border: 1.5px solid rgba(255, 255, 255, .16); color: var(--ink-3); transition: all .5s;
}
.ms.left .mcard { grid-column: 1; grid-row: 1; text-align: right; }
.ms.right .mcard { grid-column: 3; grid-row: 1; }
.ms .node { grid-row: 1; }
.mcard {
  position: relative; padding: 22px 24px; border-radius: 20px; background: var(--glass); border: 1px solid var(--line);
  transition: border-color .5s, background .5s, box-shadow .5s, transform .5s;
}
.ms.left .mcard { margin-right: 10px; }
.ms.right .mcard { margin-left: 10px; }
.meta { display: flex; align-items: center; gap: 10px; }
.ms.left .meta { justify-content: flex-end; }
.no { font-family: var(--mono); font-size: 12.5px; color: var(--ink-3); letter-spacing: .1em; }
.pill { font-size: 11.5px; font-weight: 700; padding: 2px 10px; border-radius: 99px; letter-spacing: .06em; }
.pill.done { color: var(--green); background: rgba(67, 224, 160, .12); }
.pill.next { color: var(--cyan); background: rgba(94, 225, 255, .12); }
.pill.plan { color: var(--violet); background: rgba(164, 139, 255, .14); }
.pill.dream { color: #f0a8ff; background: linear-gradient(90deg, rgba(164, 139, 255, .16), rgba(255, 120, 180, .16)); }
.mcard h3 { font-size: 21px; font-weight: 750; margin: 10px 0 8px; letter-spacing: .01em; }
.mcard p { color: var(--ink-2); line-height: 1.8; font-size: 15px; }
/* lit state as the rail passes */
.ms.lit .node { color: #fff; border-color: transparent; background: linear-gradient(135deg, var(--cyan), var(--violet)); box-shadow: 0 0 0 6px rgba(94, 225, 255, .12), 0 0 30px rgba(94, 225, 255, .5); }
.ms.lit.done .node { background: linear-gradient(135deg, var(--green), var(--cyan)); }
.ms.lit.dream .node { background: linear-gradient(135deg, var(--violet), var(--pink)); box-shadow: 0 0 0 6px rgba(255, 120, 180, .1), 0 0 30px rgba(255, 120, 180, .45); }
.ms.lit .mcard { background: rgba(255, 255, 255, .055); border-color: rgba(255, 255, 255, .16); box-shadow: 0 20px 60px rgba(0, 0, 0, .35); }
.ms.next .mcard::after {
  content: ''; position: absolute; inset: -1px; border-radius: 20px; padding: 1px; pointer-events: none;
  background: linear-gradient(120deg, var(--cyan), transparent 40%, transparent 60%, var(--violet));
  -webkit-mask: linear-gradient(#000 0 0) content-box, linear-gradient(#000 0 0); -webkit-mask-composite: xor; mask-composite: exclude;
}
.finale-node { display: grid; place-items: center; margin: 30px auto 0; width: 60px; height: 60px; border-radius: 50%; color: var(--gold); position: relative; z-index: 1; background: #0b0f1d; border: 1.5px solid rgba(255, 210, 122, .4); box-shadow: 0 0 40px rgba(255, 210, 122, .35); }
.finale-node svg { animation: spin 14s linear infinite; }
.road-note { display: flex; gap: 10px; align-items: flex-start; max-width: 760px; margin: 30px auto 0; color: var(--ink-3); font-size: 13.5px; line-height: 1.8; padding: 16px 20px; border-radius: 14px; border: 1px dashed rgba(255, 255, 255, .12); }
.road-note svg { flex: none; margin-top: 3px; color: var(--ink-2); }

/* ------------------------------------------------------------ ask */
.ask { padding-top: 140px; }
.ask-glow { position: absolute; left: 50%; top: 40px; width: 900px; height: 700px; transform: translateX(-50%); background: radial-gradient(closest-side, rgba(255, 190, 90, .16), transparent); pointer-events: none; }
.ask-head { text-align: center; display: flex; flex-direction: column; align-items: center; gap: 12px; }
.amount { line-height: .95; margin: 6px 0 2px; }
.shine {
  display: inline-block; font-size: clamp(110px, 18vw, 200px); font-weight: 900; letter-spacing: -.03em;
  background: linear-gradient(110deg, #fff4cf 0%, var(--gold) 30%, #ff9b52 50%, var(--gold) 70%, #fff4cf 100%); background-size: 250% 100%;
  -webkit-background-clip: text; background-clip: text; color: transparent; filter: drop-shadow(0 18px 50px rgba(255, 170, 70, .4));
  animation: shimmer 6s linear infinite;
}
.ask-sub { font-size: 24px; font-weight: 750; }
.ask-sub2 { color: var(--ink-2); font-size: 16px; }
.pay { display: flex; justify-content: center; gap: 34px; flex-wrap: wrap; margin-top: 56px; perspective: 1000px; }
.paycard {
  --rx: 0deg; --ry: 0deg; --gx: 50%; --gy: 0%; --brand: #1677ff;
  position: relative; width: 300px; padding: 18px 18px 20px; border-radius: 26px; overflow: hidden;
  background: linear-gradient(170deg, color-mix(in srgb, var(--brand) 32%, #0b0f1d), #0b0f1d 55%);
  border: 1px solid color-mix(in srgb, var(--brand) 45%, transparent);
  box-shadow: 0 30px 80px color-mix(in srgb, var(--brand) 22%, transparent), 0 0 0 1px rgba(255, 255, 255, .03) inset;
  transform: rotateX(var(--rx)) rotateY(var(--ry)); transform-style: preserve-3d; transition: transform .25s ease-out, box-shadow .25s;
}
.paycard.in { transition: transform .25s ease-out, opacity .8s, box-shadow .25s; }
.paycard.wechat { --brand: #07c160; }
.paycard:hover { box-shadow: 0 40px 100px color-mix(in srgb, var(--brand) 35%, transparent); }
.pc-head { display: flex; align-items: center; gap: 10px; padding: 4px 6px 14px; }
.pc-head b { font-size: 17px; letter-spacing: .02em; }
.mark { width: 30px; height: 30px; border-radius: 9px; display: grid; place-items: center; font-weight: 800; font-size: 16px; color: #fff; background: var(--brand); box-shadow: 0 4px 14px color-mix(in srgb, var(--brand) 60%, transparent); }
.qr-frame { background: #fff; border-radius: 18px; padding: 10px; aspect-ratio: 1 / 1.08; display: grid; place-items: center; overflow: hidden; }
.qr-frame img { width: 100%; height: 100%; object-fit: contain; border-radius: 10px; user-select: none; }
.qr-missing { color: #8b98ab; font-size: 13px; border: 2px dashed #d6dde8; border-radius: 12px; width: 100%; height: 100%; display: grid; place-items: center; }
.pc-hint { text-align: center; color: var(--ink-2); font-size: 13.5px; margin-top: 14px; letter-spacing: .04em; }
.sheen { position: absolute; inset: 0; pointer-events: none; background: radial-gradient(420px circle at var(--gx) var(--gy), rgba(255, 255, 255, .12), transparent 45%); opacity: 0; transition: opacity .3s; }
.paycard:hover .sheen { opacity: 1; }
.paynote { display: flex; align-items: center; justify-content: center; gap: 8px; text-align: center; color: var(--ink-2); font-size: 14.5px; margin: 30px auto 0; max-width: 620px; }
.paynote svg { flex: none; color: var(--gold); }

.crypto { margin: 64px auto 0; max-width: 1000px; padding: 26px; border-radius: 24px; background: var(--glass); border: 1px solid var(--line); }
.crypto-head { display: flex; align-items: center; gap: 14px; margin-bottom: 20px; }
.crypto-head b { font-size: 18px; }
.crypto-head p { color: var(--ink-3); font-size: 13.5px; margin-top: 3px; }
.ch-ic { width: 42px; height: 42px; border-radius: 12px; display: grid; place-items: center; color: #fff; background: linear-gradient(135deg, #f7931a, #8a92b2 60%, #26a17b); }
.chains { display: grid; grid-template-columns: repeat(auto-fit, minmax(190px, 1fr)); gap: 14px; align-items: start; }
.crypto-warn { display: flex; gap: 8px; align-items: flex-start; margin-top: 16px; color: var(--ink-3); font-size: 13px; line-height: 1.7; }
.crypto-warn svg { flex: none; margin-top: 3px; color: var(--gold); }
.chain { padding: 16px; border-radius: 18px; background: rgba(255, 255, 255, .03); border: 1px solid var(--line); display: flex; flex-direction: column; gap: 12px; min-width: 0; }
.chain-top { display: flex; align-items: center; gap: 10px; }
.chain-top b { display: block; font-size: 15px; }
.chain-top small { color: var(--ink-3); font-size: 12px; }
.coin { width: 34px; height: 34px; border-radius: 50%; display: grid; place-items: center; font-weight: 800; color: #fff; background: var(--c); box-shadow: 0 0 20px color-mix(in srgb, var(--c) 50%, transparent); }
.soon-box { display: grid; place-items: center; min-height: 64px; border-radius: 12px; border: 1px dashed rgba(255, 255, 255, .14); color: var(--ink-3); font-size: 13px; background: repeating-linear-gradient(135deg, transparent 0 10px, rgba(255, 255, 255, .02) 10px 20px); }
.cqr { background: #fff; border-radius: 12px; padding: 8px; width: 140px; align-self: center; }
.cqr :deep(svg) { display: block; width: 100%; height: auto; }
.addr { font-family: var(--mono); font-size: 12px; color: var(--ink-2); word-break: break-all; background: rgba(0, 0, 0, .3); padding: 8px 10px; border-radius: 8px; }
.copy { align-self: flex-start; display: inline-flex; gap: 6px; align-items: center; cursor: pointer; font-size: 13px; color: var(--ink); background: rgba(255, 255, 255, .06); border: 1px solid rgba(255, 255, 255, .14); padding: 6px 12px; border-radius: 99px; }
.copy:hover { background: rgba(255, 255, 255, .12); }
.intl-row { display: flex; justify-content: center; margin-top: 24px; }

/* ------------------------------------------------------------ promise */
.after-grid { display: grid; grid-template-columns: repeat(3, minmax(0, 1fr)); gap: 18px; }
.acard { position: relative; padding: 30px 26px; border-radius: 22px; background: var(--glass); border: 1px solid var(--line); overflow: hidden; transition: transform .3s, border-color .3s; }
.acard:hover { transform: translateY(-4px); border-color: rgba(255, 255, 255, .16); }
.aidx { position: absolute; right: 18px; top: 8px; font-size: 64px; font-weight: 900; color: rgba(255, 255, 255, .04); }
.aic { width: 46px; height: 46px; border-radius: 14px; display: grid; place-items: center; color: #fff; background: linear-gradient(135deg, var(--cyan), var(--violet)); box-shadow: 0 10px 30px rgba(94, 225, 255, .25); }
.acard:nth-child(2) .aic { background: linear-gradient(135deg, var(--gold), var(--pink)); box-shadow: 0 10px 30px rgba(255, 170, 120, .25); }
.acard:nth-child(3) .aic { background: linear-gradient(135deg, var(--green), var(--cyan)); box-shadow: 0 10px 30px rgba(67, 224, 160, .25); }
.acard h3 { font-size: 18.5px; margin: 20px 0 10px; }
.acard p { color: var(--ink-2); line-height: 1.8; font-size: 14.5px; }

/* ------------------------------------------------------------ closing */
.closing { text-align: center; padding: 40px 28px 110px; display: flex; flex-direction: column; align-items: center; gap: 16px; }
.beat { color: var(--pink); filter: drop-shadow(0 0 16px rgba(255, 120, 180, .7)); }
.beat.in svg { animation: beat 1.6s ease-in-out infinite; }
.closing p { color: var(--ink-2); font-size: 16px; }

/* ------------------------------------------------------------ reveal & keyframes */
.reveal { opacity: 0; transform: translateY(28px); transition: opacity .8s ease, transform .8s cubic-bezier(.2, .8, .2, 1); }
.reveal.in { opacity: 1; transform: none; }
.paycard.reveal.in { transform: rotateX(var(--rx)) rotateY(var(--ry)); }
@keyframes rise { from { opacity: 0; transform: translateY(26px); } to { opacity: 1; transform: none; } }
@keyframes float1 { 50% { transform: translate(-60px, 40px) scale(1.08); } }
@keyframes float2 { 50% { transform: translate(70px, -30px) scale(1.1); } }
@keyframes live { 70% { box-shadow: 0 0 0 10px rgba(94, 225, 255, 0); } 100% { box-shadow: 0 0 0 0 rgba(94, 225, 255, 0); } }
@keyframes wheel { 0% { opacity: 0; transform: translate(-50%, 0); } 40% { opacity: 1; } 100% { opacity: 0; transform: translate(-50%, 12px); } }
@keyframes shimmer { to { background-position: -250% 0; } }
@keyframes spin { to { transform: rotate(360deg); } }
@keyframes beat { 0%, 60%, 100% { transform: scale(1); } 20% { transform: scale(1.2); } 40% { transform: scale(.94); } }

/* ------------------------------------------------------------ responsive */
@media (max-width: 860px) {
  .sec { padding: 88px 0; }
  .hero { min-height: auto; padding: 64px 0 110px; }
  .hero-helix { width: 100%; opacity: .35; }
  .rail { left: 24px; }
  .ms { grid-template-columns: 48px 1fr; }
  .ms .node { grid-column: 1; }
  .ms.left .mcard, .ms.right .mcard { grid-column: 2; text-align: left; margin: 0 0 0 14px; }
  .ms.left .meta { justify-content: flex-start; }
  .chapter { justify-content: flex-start; padding-left: 0; }
  .finale-node { margin-left: -6px; }
  .chains, .after-grid { grid-template-columns: minmax(0, 1fr); }
  .paper { padding: 44px 24px 32px; }
}
@media (max-width: 520px) {
  .wrap { padding: 0 16px; }
  .hero-inner { padding: 0 16px; }
  .paycard { width: 100%; max-width: 320px; }
}
@media (prefers-reduced-motion: reduce) {
  .reveal { opacity: 1; transform: none; transition: none; }
  .aurora i, .shine, .live, .scroll-hint span, .finale-node svg, .beat.in svg, .hero .l1, .hero .l2, .lead, .cta { animation: none; }
  .paycard { transform: none !important; }
}
</style>
