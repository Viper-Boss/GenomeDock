<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
// Decorative, deterministic projection. No data or network input.
import { onMounted, ref } from 'vue'
const canvas = ref<HTMLCanvasElement>()
onMounted(() => {
  const c = canvas.value?.getContext('2d')
  if (!c) return
  c.scale(2, 2)
  let seed = 670
  const random = () => (seed = (seed * 16807) % 2147483647) / 2147483647
  function dot(x: number, y: number, r: number, color: string, alpha: number) {
    c!.globalAlpha = alpha
    c!.fillStyle = color
    c!.beginPath()
    c!.arc(x, y, r, 0, Math.PI * 2)
    c!.fill()
  }
  for (let i = 0; i < 440; i++)
    dot(random() * 720, random() * 240, random() ** 4 * 2 + 0.35, '#a0ebff', random() * 0.46)
  c.translate(366, 124)
  c.rotate(-0.285)
  const point = (x: number, ang: number, offset = 0) => {
    const a = x / 43 + ang + 0.2
    const r = 85 + offset
    return [x + Math.cos(a) * 16, Math.sin(a) * r, Math.cos(a)] as const
  }
  const beads = []
  for (let x = -420; x < 420; x += 10) {
    const [x1, y1, z] = point(x, 0),
      [x2, y2] = point(x, Math.PI)
    for (let i = 1; i < 31; i++) {
      const t = i / 31
      const d = z * (1 - 2 * t)
      dot(x1 + (x2 - x1) * t, y1 + (y2 - y1) * t, 1.48 + d * 0.48, t < 0.5 ? '#86f8ff' : '#adafff', 0.57 + 0.34 * d)
    }
  }
  for (const angle of [0, Math.PI]) {
    for (let x = -425; x < 425; x += 2.8)
      for (let i = -4; i <= 4; i++) {
        const [xx, y, z] = point(x, angle + i * 0.019, i * 2.03)
        const hue = angle === 0 ? 185 + 13 * z : 233 - 19 * z
        beads.push({ x: xx + random() * 0.9, y: y + random(), z, hue, edge: Math.abs(i) })
      }
  }
  for (const b of beads.sort((a, b) => a.z - b.z)) {
    const alpha = 0.53 + b.z * 0.29 + (4 - b.edge) * 0.038
    const col = 'hsl(' + b.hue + ' 100% ' + (64 + 12 * b.z + random() * 11) + '%)'
    if (random() < 0.09) dot(b.x, b.y, 7, col, alpha * 0.15)
    dot(b.x, b.y, 1.25 + 0.46 * b.z + 0.6 * random(), col, alpha)
  }
})
</script>
<template><canvas ref="canvas" width="1440" height="480" aria-hidden="true" /></template>
<style scoped>
canvas {
  position: absolute;
  right: -5%;
  width: min(73%, 810px);
  height: 100%;
  object-fit: cover;
  pointer-events: none;
  mask-image: linear-gradient(90deg, transparent 3%, black 38%);
}
@media (max-width: 700px) {
  canvas {
    width: 86%;
    right: -27%;
    opacity: 0.66;
  }
}
</style>
