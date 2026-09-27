<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<!-- Home banner: low-contrast mountain/lake illustration (inline SVG, no photo). -->
<script setup lang="ts">
import { useI18n } from 'vue-i18n'
import { Lock, Package, ShieldCheck, Zap } from 'lucide-vue-next'
const { t } = useI18n()
</script>
<template>
  <section class="banner">
    <svg class="art" viewBox="0 0 1200 240" preserveAspectRatio="xMidYMid slice" aria-hidden="true">
      <defs>
        <linearGradient id="sky" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="var(--banner-from)" /><stop offset="1" stop-color="var(--banner-to)" /></linearGradient>
        <linearGradient id="lake" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#5d8fd6" stop-opacity=".35" /><stop offset="1" stop-color="#0b2147" stop-opacity=".6" /></linearGradient>
      </defs>
      <rect width="1200" height="240" fill="url(#sky)" />
      <path d="M420 170 L560 70 L610 110 L680 50 L790 150 L860 110 L980 175 Z" fill="#9db8e0" opacity=".28" />
      <path d="M600 60 l-14 18 10-2 4 12 6-14 8 4Z M680 50 l-12 16 9-1 3 10 5-12 7 3Z" fill="#fff" opacity=".45" />
      <path d="M360 190 L500 120 L600 170 L720 105 L860 180 L1000 120 L1200 170 L1200 200 L360 200Z" fill="#274f86" opacity=".55" />
      <rect y="186" width="1200" height="54" fill="url(#lake)" />
      <path d="M900 190 C950 150 1000 120 1060 100 C1120 80 1170 90 1200 60 L1200 200 L900 200Z" fill="#1c3f33" opacity=".75" />
      <path d="M1000 190 l8-40 8 40Z M1030 188 l10-52 10 52Z M1065 190 l9-44 9 44Z M1100 188 l11-58 11 58Z M1140 190 l9-46 9 46Z" fill="#12302a" opacity=".9" />
    </svg>
    <div class="content">
      <h1>GenomeDock</h1>
      <p>{{ t('app.slogan') }}</p>
      <div class="chips">
        <div><span class="ic"><ShieldCheck :size="20" /></span><b>{{ t('banner.local') }}</b><small>{{ t('banner.localSub') }}</small></div>
        <div><span class="ic"><Lock :size="20" /></span><b>{{ t('banner.privacy') }}</b><small>{{ t('banner.privacySub') }}</small></div>
        <div><span class="ic amber"><Zap :size="20" /></span><b>{{ t('banner.simple') }}</b><small>{{ t('banner.simpleSub') }}</small></div>
        <div><span class="ic"><Package :size="20" /></span><b>{{ t('banner.pro') }}</b><small>{{ t('banner.proSub') }}</small></div>
      </div>
      <div class="cta"><slot /></div>
    </div>
  </section>
</template>
<style scoped>
.banner { position: relative; border-radius: var(--radius); overflow: hidden; min-height: 180px; color: #fff; box-shadow: var(--shadow); }
.art { position: absolute; inset: 0; width: 100%; height: 100%; }
.content { position: relative; padding: 22px 28px; display: flex; flex-direction: column; gap: 8px; }
h1 { font-size: 34px; font-weight: 750; letter-spacing: .5px; }
p { margin: 0; opacity: .9; }
.chips { display: grid; grid-template-columns: repeat(4, max-content); gap: 10px 28px; margin-top: 8px; }
.chips > div { display: grid; grid-template-columns: 40px auto; grid-template-rows: auto auto; column-gap: 10px; align-items: center; }
.ic { grid-row: span 2; width: 40px; height: 40px; border-radius: 10px; background: rgba(255,255,255,.92); color: #2468e8; display: flex; align-items: center; justify-content: center; }
.ic.amber { color: #e59b26; }
.chips b { font-size: 14.5px; }
.chips small { opacity: .85; font-size: 12.5px; }
.cta { display: flex; gap: 8px; margin-top: 6px; flex-wrap: wrap; }
@media (max-width: 1100px) { .chips { grid-template-columns: repeat(2, max-content); } }
@media (max-width: 560px) { .chips { grid-template-columns: minmax(0, 1fr); } h1 { font-size: 26px; } .content { padding: 18px 16px; } }
</style>
