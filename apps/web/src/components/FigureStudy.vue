<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<script setup lang="ts">
import { ref, watchEffect } from 'vue'
import { useI18n } from 'vue-i18n'
const { locale } = useI18n()
const l = (zh:string,en:string) => locale.value === 'en' ? en : zh
const canvas = ref<HTMLCanvasElement>()
const angle = ref(32), age = ref(1), bone = ref(false), tint = ref('#4386e5')
type Point = [number,number,number]
watchEffect(() => {
  const ctx = canvas.value?.getContext('2d')
  if (!ctx) return
  const a = angle.value * Math.PI/180
  const project = ([x,y,z]:Point) => {
    const depth = z*Math.cos(a)-x*Math.sin(a)
    const scale = 720/(720-depth)
    return { x: 200+(x*Math.cos(a)+z*Math.sin(a))*scale, y: 194+(y-194)*scale, depth, scale }
  }
  ctx.setTransform(2,0,0,2,0,0)
  ctx.clearRect(0,0,400,400)
  const parts: {start:Point,end:Point,r:number}[] = []
  function link(start:Point,end:Point,r:number){parts.push({start,end,r})}
  const stretch=[0.77,1,0.94][age.value] ?? 1
  const h=350-142*stretch, s=h-105*stretch, lean=age.value === 2 ? 22 : 0
  link([0,h,0],[0,s,lean],35)
  link([0,s,lean],[0,s-24,lean+3],13)
  link([0,s-43,lean+5],[0,s-54,lean+5],30)
  for(const side of [-1,1]){
    const shoulder:Point=[side*45,s,lean], elbow:Point=[side*63,s+58*stretch,lean-5]
    link([0,s,lean],shoulder,19)
    link(shoulder,elbow,13)
    link(elbow,[side*75,s+118*stretch,lean+20],10)
    const hip:Point=[side*20,h,0], knee:Point=[side*23,h+69*stretch,6], ankle:Point=[side*24,350,-4]
    link([0,h,0],hip,18)
    link(hip,knee,18)
    link(knee,ankle,13)
    link(ankle,[side*24,354,22],10)
  }
  ctx.fillStyle='rgba(67,134,229,0.12)'
  ctx.beginPath();ctx.ellipse(200,365,105,14,0,0,Math.PI*2);ctx.fill()
  const pieces=parts.map(p=>({...p,u:project(p.start),v:project(p.end)}))
  for(const {u,v,r} of pieces.sort((p,q)=>p.u.depth+p.v.depth-q.u.depth-q.v.depth)){
    const radius=(bone.value && r<30 ? 4 : bone.value && r===35 ? 6 : r)*u.scale
    const dx=v.x-u.x,dy=v.y-u.y,len=Math.hypot(dx,dy)||1
    const nx=dy/len*radius,ny=-dx/len*radius
    const gradient=ctx.createLinearGradient(u.x-nx,u.y-ny,u.x+nx,u.y+ny)
    gradient.addColorStop(0,'#152d53');gradient.addColorStop(.55,tint.value);gradient.addColorStop(1,'#b4e5fa')
    ctx.strokeStyle=gradient;ctx.lineWidth=2*radius;ctx.lineCap='round'
    ctx.beginPath();ctx.moveTo(u.x,u.y);ctx.lineTo(v.x,v.y);ctx.stroke()
    if(bone.value){ctx.fillStyle=tint.value;ctx.beginPath();ctx.arc(v.x,v.y,7,0,Math.PI*2);ctx.fill()}
  }
})
</script>
<template>
  <article class="card stack figure">
    <strong>{{ l('手动 3D 人偶','Manual 3D figure') }}</strong>
    <div class="notice warn small">{{ l('艺术化示意，不是基因推断、真实长相或成长预测','Artistic illustration only. No genetic inference, likeness or growth prediction.') }}</div>
    <canvas ref="canvas" width="800" height="800" role="img" :aria-label="l('合成人偶','Synthetic figure')"/>
    <label>{{ l('旋转','Rotation') }} {{ angle }}° <input type="range" min="-180" max="180" v-model.number="angle"/></label>
    <label>{{ l('示意比例','Proportions') }}
      <select v-model.number="age" class="select"><option :value="0">{{ l('少年','Youth') }}</option><option :value="1">{{ l('成人','Adult') }}</option><option :value="2">{{ l('老年','Older adult') }}</option></select>
    </label>
    <label>{{ l('材质色','Surface colour') }}<input type="color" v-model="tint"/></label>
    <label>{{ l('骨架示意','Skeleton') }}<input type="checkbox" v-model="bone"/></label>
  </article>
</template>
<style scoped>
.figure {padding:20px}
canvas {width:100%;max-width:340px;margin:auto;background:radial-gradient(ellipse,var(--primary-soft),transparent 72%)}
label {display:flex;justify-content:space-between;align-items:center;gap:10px;font-size:14px}
label input[type=range], label select {width:55%}
</style>
