<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<!-- Sponsor page: the story, the roadmap and the ask. Everything is local (no remote assets). -->
<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, type Component } from 'vue'
import { useI18n } from 'vue-i18n'
import {
  Bus, ChevronDown, Dna, Droplet, Gift, Globe, Heart, HeartPulse, Infinity as InfinityIcon, PersonStanding, Rocket, ScanFace, Sparkles, Zap,
} from 'lucide-vue-next'
import { SPONSOR_INTL_URL } from '../sponsor.config'
import { openExternal } from '../utils/desktop'

const { t, tm, rt } = useI18n()

const qrFiles = import.meta.glob('../assets/sponsor/*.{png,jpg,jpeg,webp}', { eager: true, import: 'default' }) as Record<string, string>
const qr = (name: string) => Object.entries(qrFiles).find(([k]) => k.split('/').pop()?.startsWith(name + '.'))?.[1]
const alipay = qr('alipay')
const wechat = qr('wechat')

type Msg = Parameters<typeof rt>[0]
const letter = computed(() => (tm('sponsor.letter') as Msg[]).map((m) => rt(m)))
const icons: Component[] = [Dna, ScanFace, HeartPulse, Droplet, Heart, PersonStanding, InfinityIcon, Rocket]
const status = ['done', 'next', 'plan', 'dream', 'dream', 'dream', 'dream', 'dream'] as const
const stages = computed(() =>
  (tm('sponsor.stages') as { t: Msg; d: Msg }[]).map((s, i) => ({ t: rt(s.t), d: rt(s.d), icon: icons[i], status: status[i], n: String(i + 1).padStart(2, '0') })),
)
const afterIcons: Component[] = [Zap, Gift, Globe]
const after = computed(() => (tm('sponsor.after') as { t: Msg; d: Msg }[]).map((s, i) => ({ t: rt(s.t), d: rt(s.d), icon: afterIcons[i] })))

// helix: 18 rungs, staggered
const rungs = Array.from({ length: 18 }, (_, i) => i)
// stars: fixed pseudo-random layout
const stars = Array.from({ length: 70 }, (_, i) => {
  const r = (n: number) => ((Math.sin(i * 97.13 + n * 13.7) + 1) / 2)
  return { left: r(1) * 100, top: r(2) * 100, size: 1 + r(3) * 2, delay: r(4) * 4 }
})

const root = ref<HTMLElement | null>(null)
let io: IntersectionObserver | null = null
onMounted(() => {
  io = new IntersectionObserver(
    (entries) => entries.forEach((e) => { if (e.isIntersecting) { e.target.classList.add('in'); io?.unobserve(e.target) } }),
    { threshold: 0.18 },
  )
  root.value?.querySelectorAll('.reveal').forEach((el) => io?.observe(el))
})
onBeforeUnmount(() => io?.disconnect())

function next() {
  root.value?.querySelector('#letter')?.scrollIntoView({ behavior: 'smooth', block: 'start' })
}
</script>

<template>
  <div ref="root" class="page sponsor">
    <!-- 1. hero -->
    <section class="stage hero">
      <div class="stars" aria-hidden="true">
        <i v-for="(s, i) in stars" :key="i" :style="{ left: s.left + '%', top: s.top + '%', width: s.size + 'px', height: s.size + 'px', animationDelay: s.delay + 's' }" />
      </div>
      <div class="helix" aria-hidden="true">
        <div v-for="i in rungs" :key="i" class="rung" :style="{ animationDelay: -i * 0.18 + 's' }"><b /><b /></div>
      </div>
      <div class="hero-text">
        <span class="kicker"><Heart :size="14" /> {{ t('sponsor.heroKicker') }}</span>
        <h1>{{ t('sponsor.heroTitle') }}</h1>
        <p class="pre">{{ t('sponsor.heroSub') }}</p>
        <button class="down" @click="next"><span>{{ t('sponsor.scroll') }}</span><ChevronDown :size="18" /></button>
      </div>
    </section>

    <!-- 2. letter -->
    <section id="letter" class="card letter reveal">
      <h2>{{ t('sponsor.letterTitle') }}</h2>
      <p v-for="(p, i) in letter" :key="i" class="reveal line" :style="{ transitionDelay: i * 0.12 + 's' }">{{ p }}</p>
      <p class="sign">{{ t('sponsor.letterSign') }}</p>
    </section>

    <!-- 3. roadmap -->
    <section class="card road">
      <div class="road-head reveal">
        <h2><Sparkles :size="20" class="glow-ic" /> {{ t('sponsor.roadTitle') }}</h2>
        <p class="muted">{{ t('sponsor.roadSub') }}</p>
      </div>
      <ol class="timeline">
        <li v-for="(s, i) in stages" :key="i" class="step reveal" :class="s.status" :style="{ transitionDelay: '0.05s' }">
          <div class="dot"><component :is="s.icon" :size="20" /></div>
          <div class="body">
            <div class="row gap">
              <span class="num">{{ s.n }}</span>
              <span class="chip" :class="s.status">{{ t('sponsor.status.' + s.status) }}</span>
            </div>
            <h3>{{ s.t }}</h3>
            <p>{{ s.d }}</p>
          </div>
        </li>
      </ol>
      <p class="note reveal">{{ t('sponsor.roadNote') }}</p>
    </section>

    <!-- 4. the ask -->
    <section class="stage ask reveal">
      <div class="road-lane" aria-hidden="true"><Bus class="bus" :size="44" /></div>
      <span class="kicker">{{ t('sponsor.askKicker') }}</span>
      <h2>{{ t('sponsor.askTitle') }}</h2>
      <div class="amount"><span>{{ t('sponsor.askAmount') }}</span></div>
      <p class="big">{{ t('sponsor.askSub') }}</p>
      <p class="soft">{{ t('sponsor.askSub2') }}</p>
      <div class="qrs">
        <figure class="qr alipay">
          <img v-if="alipay" :src="alipay" :alt="t('sponsor.alipay')" />
          <div v-else class="qr-missing">{{ t('sponsor.qrMissing') }}</div>
          <figcaption>{{ t('sponsor.alipay') }}</figcaption>
        </figure>
        <figure class="qr wechat">
          <img v-if="wechat" :src="wechat" :alt="t('sponsor.wechat')" />
          <div v-else class="qr-missing">{{ t('sponsor.qrMissing') }}</div>
          <figcaption>{{ t('sponsor.wechat') }}</figcaption>
        </figure>
      </div>
      <button v-if="SPONSOR_INTL_URL" class="btn intl" @click="openExternal(SPONSOR_INTL_URL)"><Globe :size="16" />{{ t('sponsor.intl') }}</button>
    </section>

    <!-- 5. what happens next -->
    <section class="card">
      <h2 class="reveal">{{ t('sponsor.afterTitle') }}</h2>
      <div class="after">
        <div v-for="(a, i) in after" :key="i" class="after-card reveal" :style="{ transitionDelay: i * 0.1 + 's' }">
          <component :is="a.icon" :size="22" class="ic" />
          <h3>{{ a.t }}</h3>
          <p>{{ a.d }}</p>
        </div>
      </div>
    </section>

    <p class="thanks reveal"><Heart :size="16" /> {{ t('sponsor.thanks') }}</p>
  </div>
</template>

<style scoped>
.sponsor { max-width: 980px; margin: 0 auto; width: 100%; gap: 20px; }
h1, h2, h3 { margin: 0; }
.pre { white-space: pre-line; }

/* dark "stage" panels look the same in both themes on purpose */
.stage {
  --s-text: #eaf1ff; --s-soft: #a9b8d6; --s-cyan: #4fd8ff; --s-violet: #9b7bff; --s-pink: #ff6fae; --s-gold: #ffd166;
  position: relative; overflow: hidden; border-radius: 22px; color: var(--s-text);
  background: radial-gradient(1200px 500px at 80% -10%, #2b1e6b 0%, transparent 60%), radial-gradient(900px 500px at 0% 110%, #0c4a6e 0%, transparent 60%), #070b18;
  box-shadow: var(--shadow-lg);
}
.kicker { display: inline-flex; align-items: center; gap: 6px; font-size: 13px; letter-spacing: .08em; color: var(--s-cyan); text-transform: uppercase; }

/* hero */
.hero { min-height: 520px; display: flex; align-items: center; padding: 48px; }
.hero-text { position: relative; z-index: 2; max-width: 520px; display: flex; flex-direction: column; gap: 14px; }
.hero h1 {
  font-size: clamp(38px, 6vw, 64px); line-height: 1.05; font-weight: 850;
  background: linear-gradient(90deg, #fff 0%, var(--s-cyan) 45%, var(--s-pink) 100%); -webkit-background-clip: text; background-clip: text; color: transparent;
}
.hero p { color: var(--s-soft); font-size: 16.5px; line-height: 1.75; margin: 0; }
.down { align-self: flex-start; margin-top: 8px; display: inline-flex; align-items: center; gap: 8px; border: 1px solid rgba(255,255,255,.18); background: rgba(255,255,255,.06); color: var(--s-text); padding: 10px 16px; border-radius: 99px; cursor: pointer; font: inherit; }
.down:hover { background: rgba(255,255,255,.12); }
.down svg { animation: bob 1.6s ease-in-out infinite; }

.stars i { position: absolute; border-radius: 50%; background: #fff; opacity: .2; animation: twinkle 4s ease-in-out infinite; }
.helix { position: absolute; right: 8%; top: 50%; transform: translateY(-50%) rotate(18deg); display: flex; flex-direction: column; gap: 14px; z-index: 1; }
.rung { position: relative; width: 190px; height: 10px; animation: spin3d 3.2s linear infinite; }
.rung::before { content: ''; position: absolute; left: 10px; right: 10px; top: 4px; height: 2px; background: linear-gradient(90deg, var(--s-cyan), var(--s-violet)); opacity: .35; }
.rung b { position: absolute; top: 0; width: 12px; height: 12px; border-radius: 50%; }
.rung b:first-child { left: 0; background: var(--s-cyan); box-shadow: 0 0 14px var(--s-cyan); }
.rung b:last-child { right: 0; background: var(--s-pink); box-shadow: 0 0 14px var(--s-pink); }

/* letter */
.letter { padding: 36px 40px; display: flex; flex-direction: column; gap: 14px; font-size: 16.5px; line-height: 1.9; }
.letter h2 { font-size: 24px; margin-bottom: 4px; }
.letter p { margin: 0; color: var(--text); }
.letter .sign { text-align: right; color: var(--text-2); font-style: italic; }

/* roadmap */
.road { padding: 32px 36px; }
.road-head h2 { font-size: 24px; display: flex; align-items: center; gap: 8px; }
.road-head p { margin: 6px 0 0; }
.glow-ic { color: var(--violet); }
.timeline { list-style: none; margin: 26px 0 8px; padding: 0; position: relative; }
.timeline::before { content: ''; position: absolute; left: 23px; top: 8px; bottom: 8px; width: 2px; background: linear-gradient(var(--primary), var(--violet) 40%, #ff6fae 75%, #ffd166); opacity: .5; }
.step { position: relative; display: flex; gap: 18px; padding: 12px 0; }
.dot { flex: none; width: 48px; height: 48px; border-radius: 50%; display: grid; place-items: center; background: var(--card); border: 2px solid var(--border-strong); color: var(--text-2); position: relative; z-index: 1; }
.step.done .dot { border-color: var(--success); color: var(--success); box-shadow: 0 0 0 6px var(--success-soft); }
.step.next .dot { border-color: var(--primary); color: var(--primary); box-shadow: 0 0 0 6px var(--primary-soft); animation: pulse 2s ease-in-out infinite; }
.step.plan .dot { border-color: var(--violet); color: var(--violet); }
.step.dream .dot { border-style: dashed; border-color: #d7a2ff; color: #b77cff; }
.body { padding-top: 2px; min-width: 0; }
.body h3 { font-size: 18px; margin: 4px 0 2px; }
.body p { margin: 0; color: var(--text-2); line-height: 1.7; }
.num { font-family: var(--mono); color: var(--text-3); font-size: 13px; }
.gap { gap: 8px; align-items: center; }
.chip { font-size: 11.5px; padding: 1px 8px; border-radius: 99px; font-weight: 600; }
.chip.done { background: var(--success-soft); color: var(--success); }
.chip.next { background: var(--primary-soft); color: var(--primary); }
.chip.plan { background: var(--violet-soft); color: var(--violet); }
.chip.dream { background: linear-gradient(90deg, rgba(155,123,255,.15), rgba(255,111,174,.15)); color: #b060e0; }
.note { margin: 16px 0 0; padding: 12px 14px; border-radius: 10px; background: var(--card-2); border: 1px dashed var(--border-strong); color: var(--text-2); font-size: 13.5px; line-height: 1.7; }

/* ask */
.ask { padding: 56px 32px 40px; text-align: center; display: flex; flex-direction: column; align-items: center; gap: 8px; }
.ask h2 { font-size: clamp(24px, 4vw, 34px); font-weight: 750; }
.amount { position: relative; margin: 4px 0; }
.amount span {
  display: inline-block; font-size: clamp(88px, 16vw, 150px); font-weight: 900; line-height: 1; letter-spacing: -.02em;
  background: linear-gradient(180deg, #fff3b0, var(--s-gold) 55%, #ff9f43); -webkit-background-clip: text; background-clip: text; color: transparent;
  filter: drop-shadow(0 8px 30px rgba(255, 190, 70, .35));
}
.ask.in .amount span { animation: drop 1s cubic-bezier(.2, 1.6, .4, 1) both; }
.ask .big { font-size: 20px; margin: 0; font-weight: 650; }
.ask .soft { color: var(--s-soft); margin: 0 0 18px; }
.road-lane { position: absolute; left: 0; right: 0; top: 14px; height: 50px; }
.bus { position: absolute; color: var(--s-gold); animation: drive 9s linear infinite; filter: drop-shadow(0 0 10px rgba(255, 209, 102, .5)); }
.qrs { display: flex; gap: 22px; flex-wrap: wrap; justify-content: center; }
.qr { margin: 0; padding: 14px 14px 10px; border-radius: 18px; background: #fff; color: #17243a; width: 220px; display: flex; flex-direction: column; gap: 8px; align-items: center; }
.qr.alipay { box-shadow: 0 0 0 3px #1677ff, 0 10px 40px rgba(22, 119, 255, .35); }
.qr.wechat { box-shadow: 0 0 0 3px #07c160, 0 10px 40px rgba(7, 193, 96, .35); }
.qr img { width: 190px; height: 190px; object-fit: contain; border-radius: 8px; }
.qr-missing { width: 190px; height: 190px; display: grid; place-items: center; border: 2px dashed #cfd8e6; border-radius: 8px; color: #8b98ab; font-size: 13px; padding: 12px; }
.qr figcaption { font-weight: 700; }
.intl { margin-top: 18px; background: rgba(255,255,255,.08); color: var(--s-text); border-color: rgba(255,255,255,.2); }

/* after */
.after { display: grid; grid-template-columns: repeat(3, 1fr); gap: 14px; margin-top: 14px; }
.after-card { border: 1px solid var(--border); border-radius: 14px; padding: 18px; background: var(--card-2); }
.after-card .ic { color: var(--primary); }
.after-card h3 { font-size: 16px; margin: 10px 0 6px; }
.after-card p { margin: 0; color: var(--text-2); line-height: 1.7; font-size: 14px; }
.thanks { text-align: center; color: var(--text-2); display: flex; align-items: center; justify-content: center; gap: 6px; margin: 4px 0 12px; }
.thanks svg { color: #ff6fae; }

/* reveal on scroll */
.reveal { opacity: 0; transform: translateY(24px); transition: opacity .7s ease, transform .7s cubic-bezier(.2, .8, .2, 1); }
.reveal.in { opacity: 1; transform: none; }

@keyframes twinkle { 50% { opacity: .9; } }
@keyframes spin3d { 0% { transform: scaleX(1); } 50% { transform: scaleX(-1); } 100% { transform: scaleX(1); } }
@keyframes bob { 50% { transform: translateY(3px); } }
@keyframes pulse { 50% { box-shadow: 0 0 0 12px var(--primary-soft); } }
@keyframes drop { 0% { transform: translateY(-80px) scale(.6); opacity: 0; } 100% { transform: none; opacity: 1; } }
@keyframes drive { from { left: -60px; } to { left: 100%; } }

@media (max-width: 760px) {
  .hero { padding: 32px 22px; min-height: 460px; align-items: flex-end; }
  .helix { right: 50%; top: 22%; transform: translate(50%, -50%) rotate(72deg) scale(.75); opacity: .3; }
  .letter, .road { padding: 24px 20px; }
  .after { grid-template-columns: minmax(0, 1fr); }
}
@media (prefers-reduced-motion: reduce) {
  .reveal { opacity: 1; transform: none; transition: none; }
  .rung, .stars i, .bus, .down svg, .step.next .dot, .ask.in .amount span { animation: none; }
}
</style>
