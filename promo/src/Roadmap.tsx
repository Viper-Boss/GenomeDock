// SPDX-License-Identifier: AGPL-3.0-only
import React, { useEffect, useState } from 'react'
import { AbsoluteFill, continueRender, delayRender, Sequence } from 'remotion'
import '@fontsource/noto-sans-sc/400.css'
import '@fontsource/noto-sans-sc/700.css'
import '@fontsource/noto-sans-sc/900.css'
import { allText, COPY, type Lang } from './content'
import { Ask, Developer, End, Hook, StageScene, StepOne } from './scenes'

export type RoadmapProps = {
  lang: Lang
  /** Show public/alipay.png and public/wechat.png on the end card. */
  qr: boolean
}

export const DUR = { hook: 120, dev: 240, one: 150, stage: 120, ask: 210, end: 300 }
export const TOTAL = DUR.hook + DUR.dev + DUR.one + DUR.stage * 7 + DUR.ask + DUR.end

/** Wait until every glyph used in the video is loaded. */
const useFonts = (text: string) => {
  const [handle] = useState(() => delayRender('fonts'))
  useEffect(() => {
    Promise.all(['400', '700', '900'].map((w) => document.fonts.load(`${w} 40px "Noto Sans SC"`, text)))
      .then(() => document.fonts.ready)
      .finally(() => continueRender(handle))
  }, [handle, text])
}

export const Roadmap: React.FC<RoadmapProps> = ({ lang, qr }) => {
  const c = COPY[lang]
  useFonts(allText(c))
  let t = 0
  const at = (d: number) => {
    const from = t
    t += d
    return { from, durationInFrames: d }
  }
  return (
    <AbsoluteFill style={{ background: '#04060e' }}>
      <Sequence {...at(DUR.hook)}><Hook c={c} dur={DUR.hook} /></Sequence>
      <Sequence {...at(DUR.dev)}><Developer c={c} dur={DUR.dev} /></Sequence>
      <Sequence {...at(DUR.one)}><StepOne c={c} dur={DUR.one} /></Sequence>
      {c.stages.map((_, i) => (
        <Sequence key={i} {...at(DUR.stage)}><StageScene c={c} i={i} dur={DUR.stage} /></Sequence>
      ))}
      <Sequence {...at(DUR.ask)}><Ask c={c} dur={DUR.ask} /></Sequence>
      <Sequence {...at(DUR.end)}><End c={c} dur={DUR.end} qr={qr} /></Sequence>
    </AbsoluteFill>
  )
}
