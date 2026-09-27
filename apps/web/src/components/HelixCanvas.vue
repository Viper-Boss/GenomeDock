<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<!-- Rotating DNA double helix made of glowing particles (canvas). Pauses when off screen. -->
<script setup lang="ts">
import { onBeforeUnmount, onMounted, ref } from 'vue'

const props = withDefaults(defineProps<{ tilt?: number; pairs?: number }>(), { tilt: -22, pairs: 44 })
const canvas = ref<HTMLCanvasElement | null>(null)

let raf = 0
let visible = true
let io: IntersectionObserver | null = null
let ro: ResizeObserver | null = null
const still = typeof matchMedia !== 'undefined' && matchMedia('(prefers-reduced-motion: reduce)').matches

function sprite(color: string, size: number): HTMLCanvasElement {
  const c = document.createElement('canvas')
  c.width = c.height = size
  const g = c.getContext('2d')!
  const grd = g.createRadialGradient(size / 2, size / 2, 0, size / 2, size / 2, size / 2)
  grd.addColorStop(0, '#ffffff')
  grd.addColorStop(0.18, color)
  grd.addColorStop(0.5, color + '55')
  grd.addColorStop(1, color + '00')
  g.fillStyle = grd
  g.fillRect(0, 0, size, size)
  return c
}

onMounted(() => {
  const cv = canvas.value!
  const ctx = cv.getContext('2d')!
  const cyan = sprite('#4fd8ff', 64)
  const pink = sprite('#ff6fae', 64)
  const violet = sprite('#9b7bff', 64)
  const dust = Array.from({ length: 70 }, (_, i) => ({
    x: (Math.sin(i * 91.7) + 1) / 2, y: (Math.cos(i * 37.3) + 1) / 2, s: 0.4 + ((Math.sin(i * 13.1) + 1) / 2) * 1.2, v: 0.004 + ((i * 7) % 10) / 3000,
  }))
  let w = 0, h = 0, dpr = 1
  const resize = () => {
    dpr = Math.min(2, window.devicePixelRatio || 1)
    w = cv.clientWidth
    h = cv.clientHeight
    cv.width = Math.round(w * dpr)
    cv.height = Math.round(h * dpr)
  }
  resize()
  ro = new ResizeObserver(resize)
  ro.observe(cv)

  const draw = (ms: number) => {
    const t = ms / 1000
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0)
    ctx.clearRect(0, 0, w, h)
    ctx.globalCompositeOperation = 'lighter'
    // drifting dust
    for (const d of dust) {
      const y = ((d.y - t * d.v) % 1 + 1) % 1
      ctx.globalAlpha = 0.25 + 0.35 * Math.abs(Math.sin(t * 0.8 + d.x * 10))
      ctx.drawImage(violet, d.x * w - d.s * 4, y * h - d.s * 4, d.s * 8, d.s * 8)
    }
    ctx.save()
    ctx.translate(w / 2, h / 2)
    ctx.rotate((props.tilt * Math.PI) / 180)
    const len = Math.hypot(w, h) * 0.95
    const R = Math.min(w, h) * 0.2
    const n = props.pairs
    for (let i = 0; i < n; i++) {
      const y = -len / 2 + (i / (n - 1)) * len
      const a = i * 0.36 + t * 0.7
      const x1 = Math.sin(a) * R, z1 = Math.cos(a)
      const x2 = -x1, z2 = -z1
      const fade = Math.sin((i / (n - 1)) * Math.PI) // fade at both ends
      // rung
      if (i % 2 === 0) {
        const grd = ctx.createLinearGradient(x1, y, x2, y)
        grd.addColorStop(0, '#4fd8ff')
        grd.addColorStop(0.5, '#9b7bff')
        grd.addColorStop(1, '#ff6fae')
        ctx.globalAlpha = 0.18 * fade
        ctx.strokeStyle = grd
        ctx.lineWidth = 1.5
        ctx.beginPath()
        ctx.moveTo(x1, y)
        ctx.lineTo(x2, y)
        ctx.stroke()
      }
      // backbone particles (with a few in-between points for a continuous strand)
      for (let k = 0; k < 3; k++) {
        const a2 = a + k * 0.12
        const yy = y + (k * len) / (n - 1) / 3
        for (const [sx, sz, img] of [
          [Math.sin(a2) * R, Math.cos(a2), cyan],
          [-Math.sin(a2) * R, -Math.cos(a2), pink],
        ] as [number, number, HTMLCanvasElement][]) {
          const depth = (sz + 1) / 2
          const size = (k === 0 ? 20 : 10) * (0.55 + depth * 0.75)
          ctx.globalAlpha = (0.25 + depth * 0.75) * fade * (k === 0 ? 1 : 0.55)
          ctx.drawImage(img, sx - size / 2, yy - size / 2, size, size)
        }
      }
      void z2
    }
    ctx.restore()
    ctx.globalAlpha = 1
    ctx.globalCompositeOperation = 'source-over'
    if (!still && visible) raf = requestAnimationFrame(draw)
  }
  io = new IntersectionObserver(([e]) => {
    const was = visible
    visible = e.isIntersecting
    if (visible && !was && !still) raf = requestAnimationFrame(draw)
  })
  io.observe(cv)
  raf = requestAnimationFrame(draw)
})

onBeforeUnmount(() => {
  cancelAnimationFrame(raf)
  io?.disconnect()
  ro?.disconnect()
})
</script>

<template>
  <canvas ref="canvas" class="helix-canvas" aria-hidden="true" />
</template>

<style scoped>
.helix-canvas { width: 100%; height: 100%; display: block; }
</style>
