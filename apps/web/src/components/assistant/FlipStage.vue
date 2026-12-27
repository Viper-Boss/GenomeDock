<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { onBeforeUnmount, onMounted, ref } from 'vue'
const props = defineProps<{ reverse: boolean }>()
const canvas = ref<HTMLCanvasElement>()
let frame = 0

// An original, abstract double helix. No screenshots of the user's data
// are captured or copied to the canvas.
onMounted(() => {
  const el = canvas.value
  if (!el || window.matchMedia('(prefers-reduced-motion: reduce)').matches) return
  const ctx = el.getContext('2d')
  if (!ctx) return
  const width = window.innerWidth
  const height = window.innerHeight
  const ratio = Math.min(1.75, window.devicePixelRatio || 1)
  el.width = width * ratio
  el.height = height * ratio
  ctx.scale(ratio, ratio)
  const halo = ctx.createRadialGradient(0, 0, 0, 0, 0, 1)
  halo.addColorStop(0, '#efffff')
  halo.addColorStop(0.15, '#71e6ffb8')
  halo.addColorStop(0.48, '#5c91ff45')
  halo.addColorStop(1, '#7b5eff00')
  const started = performance.now()
  const radius = Math.min(width * 0.26, height * 0.24)
  function paint(g: CanvasRenderingContext2D, stamp: number) {
    const t = Math.max(0, Math.min(1, (stamp - started) / 940))
    const phase = props.reverse ? 1 - t : t
    const k = Math.sin(phase * Math.PI)
    g.clearRect(0, 0, width, height)
    g.save()
    g.translate(width / 2, height / 2)
    g.globalCompositeOperation = 'lighter'
    g.globalAlpha = 0.25 + 0.75 * k
    for (let n = 0; n < 200; n++) {
      const theta = n * 2.39996
      const v = 0.08 + ((((n * 137.301) % 1) + phase * 0.94) % 1)
      const r = v * v
      const x = Math.cos(theta) * width * 0.85
      const y = Math.sin(theta) * height * 0.89
      g.beginPath()
      g.moveTo(x * r, y * r)
      g.lineTo(x * (r + 0.003 + k * r * 0.054), y * (r + 0.003 + k * r * 0.054))
      g.strokeStyle = n % 2 ? '#6ef7ff85' : '#a392ffb8'
      g.lineWidth = 0.35 + v * 1.15
      g.stroke()
    }
    g.rotate(Math.cos(phase * Math.PI) * -0.35)
    const nodes = []
    const count = 58
    for (let i = -count; i <= count; i++) {
      const a = i * 0.16 + phase * 5.9
      const x = radius * (0.25 + k * 0.55) * Math.cos(a)
      const z = 0.5 + 0.5 * Math.sin(a)
      const y = (i * height * 0.61) / count
      if ((i + count) % 3 === 0) {
        g.beginPath()
        g.moveTo(-x, y - 8)
        g.lineTo(x, y + 8)
        g.strokeStyle = '#7794ff58'
        g.lineWidth = 1.4
        g.stroke()
      }
      nodes.push({ x, y: y + 8, z, first: true }, { x: -x, y: y - 8, z: 1 - z, first: false })
    }
    for (const p of nodes.sort((a, b) => a.z - b.z)) {
      const size = 1.4 + p.z * 3.2
      g.globalAlpha = 0.25 + 0.7 * p.z
      g.save()
      g.translate(p.x, p.y)
      g.scale(size * 4.6, size * 4.6)
      g.fillStyle = halo
      g.fillRect(-1, -1, 2, 2)
      g.restore()
      g.fillStyle = p.first ? '#63f3f0' : '#b6a3ff'
      g.beginPath()
      g.arc(p.x, p.y, size, 0, 2 * Math.PI)
      g.fill()
    }
    g.restore()
    if (t < 1) frame = requestAnimationFrame((ms) => paint(g, ms))
  }
  paint(ctx, started)
})
onBeforeUnmount(() => cancelAnimationFrame(frame))
</script>
<template>
  <div aria-hidden="true" class="flip-stage" :class="{ reverse }">
    <canvas ref="canvas" />
    <span />
  </div>
</template>
<style scoped>
.flip-stage {
  position: fixed;
  inset: 0;
  z-index: 79;
  pointer-events: none;
  background: radial-gradient(ellipse at 50% 55%, #163d82, #121836 50%, #070c1e 90%);
}
canvas {
  position: absolute;
  width: 100%;
  height: 100%;
}
span {
  position: absolute;
  inset: 0 49.88%;
  background: #e0fcff;
  box-shadow:
    0 0 20px 6px #4ce2ffcc,
    0 0 100px 32px #8265ff96;
  animation: seam 940ms both;
}
.reverse span {
  animation-direction: reverse;
}
@keyframes seam {
  0%,
  35%,
  65%,
  100% {
    opacity: 0;
    transform: scaleY(0.1);
  }
  50% {
    opacity: 0.85;
    transform: scaleY(1);
  }
}
@media (prefers-reduced-motion: reduce) {
  .flip-stage {
    display: none;
  }
}
</style>
