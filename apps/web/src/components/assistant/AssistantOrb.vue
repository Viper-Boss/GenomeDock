<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { useId } from 'vue'
const id = useId()
const points: { x: number; y: number; r: number; o: number; back: boolean }[] = []
for (let n = 0; n < 68; n++) {
  const a = (n / 68) * Math.PI * 2
  const wave = Math.cos(a * 3 + 0.6)
  const distance = 40 + 8 * wave
  points.push({
    x: 70 + distance * Math.cos(a),
    y: 69 + distance * Math.sin(a) * 0.88,
    r: 1 + 1.8 * (0.5 + 0.5 * Math.sin(3 * a + 0.6)),
    o: 0.4 + 0.5 * (0.5 + 0.5 * Math.sin(3 * a + 0.6)),
    back: Math.sin(3 * a + 0.6) < 0,
  })
}
</script>
<template>
  <svg viewBox="0 0 140 140" class="orb" aria-hidden="true" fill="none">
    <defs>
      <linearGradient :id="id + 's'" x1="0%" y1="12%" x2="100%" y2="80%">
        <stop stop-color="#19d9c2" />
        <stop offset=".45" stop-color="#367df6" />
        <stop offset=".9" stop-color="#9266f5" />
      </linearGradient>
      <radialGradient :id="id + 'a'" cx="28%" cy="21%" r="80%">
        <stop stop-color="#ecffff" />
        <stop offset=".21" stop-color="#8bf5f6" />
        <stop offset=".48" stop-color="#3dbeed" />
        <stop offset=".76" stop-color="#4966ee" />
        <stop offset=".93" stop-color="#855bfd" />
        <stop offset="1" stop-color="#b3a3ff" />
      </radialGradient>
      <radialGradient :id="id + 'b'" cx="64%" cy="83%" r="69%">
        <stop stop-color="#e2e8ff" stop-opacity=".82" />
        <stop offset=".4" stop-color="#ecefff" stop-opacity=".28" />
        <stop offset="1" stop-color="white" stop-opacity="0" />
      </radialGradient>
    </defs>
    <g class="orbit" :fill="'url(#' + id + 's)'">
      <circle v-for="(p, i) in points" :key="i" :cx="p.x" :cy="p.y" :r="p.r" :opacity="p.o" />
    </g>
    <g class="orbit2" :stroke="'url(#' + id + 's)'" stroke-linecap="round">
      <ellipse
        cx="70"
        cy="70"
        rx="62"
        ry="27"
        stroke-width=".9"
        transform="rotate(-48 70 70)"
        opacity=".65"
      />
      <ellipse cx="70" cy="70" rx="56" ry="37" transform="rotate(28 70 70)" opacity=".4" />
      <path d="M24 105 C16 83 63 18 108 27" stroke-width="2.8" />
    </g>
    <circle cx="70" cy="70" r="31" :fill="'url(#' + id + 'a)'" />
    <circle cx="70" cy="70" r="30" :fill="'url(#' + id + 'b)'" />
    <g
      transform="translate(70 70) rotate(34)"
      fill="none"
      stroke="white"
      stroke-width="3"
      stroke-linecap="round"
    >
      <path d="M-11 -17C-11 0 11 0 11 17M11 -17C11 0 -11 0 -11 17" />
      <path d="M-10 -13H10M-6 -7H6M-6 7H6M-10 13H10" opacity=".83" stroke-width="2" />
    </g>
    <path d="M40 79C50 90 83 96 115 87" stroke="#e7fbff" stroke-opacity=".62" stroke-width="1.2" />
    <circle cx="111" cy="88" r="3" fill="#9c70fe" />
  </svg>
</template>
<style scoped>
.orb {
  display: block;
  overflow: visible;
  filter: drop-shadow(0 10px 19px #6385fb26);
}
.orbit,
.orbit2 {
  transform-origin: center;
  animation: orbit 32s linear infinite;
}
.orbit2 {
  animation-duration: 22s;
  animation-direction: reverse;
}
@keyframes orbit {
  to {
    transform: rotate(360deg);
  }
}
@media (prefers-reduced-motion: reduce) {
  .orbit,
  .orbit2 {
    animation: none;
  }
}
</style>
