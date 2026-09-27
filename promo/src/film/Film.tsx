// SPDX-License-Identifier: AGPL-3.0-only
import React, { useEffect, useState } from 'react'
import { AbsoluteFill, Audio, Sequence, continueRender, delayRender, interpolate, staticFile, useCurrentFrame } from 'remotion'
import '@fontsource/noto-sans-sc/400.css'
import '@fontsource/eb-garamond/400.css'
import '@fontsource/eb-garamond/400-italic.css'
import '@fontsource/jetbrains-mono/400.css'
import { BAR, SCENES, TOTAL_FRAMES, allText } from './copy'
import { Flash, Grain, Letterbox } from './hud'
import { lerpc } from './lib'
import { Counter, FirstLight, FourLetters, Helix } from './scenes1'
import { Card, Constellation, Outro, Road, StepOne } from './scenes2'

export type FilmProps = { music: boolean }

const at = (k: keyof typeof SCENES) => ({ from: SCENES[k][0] * BAR, durationInFrames: (SCENES[k][1] - SCENES[k][0]) * BAR })
const dur = (k: keyof typeof SCENES) => (SCENES[k][1] - SCENES[k][0]) * BAR

/** Render nothing until every glyph is loaded, so canvases draw with the right fonts. */
const useFonts = () => {
  const [handle] = useState(() => delayRender('fonts'))
  const [ready, setReady] = useState(false)
  useEffect(() => {
    const text = allText()
    Promise.all([
      document.fonts.load('400 40px "Noto Sans SC"', text),
      document.fonts.load('400 40px "EB Garamond"', text),
      document.fonts.load('italic 400 40px "EB Garamond"', text),
      document.fonts.load('400 20px "JetBrains Mono"', 'ATGC' + text),
    ])
      .then(() => document.fonts.ready)
      .finally(() => {
        setReady(true)
        continueRender(handle)
      })
  }, [handle])
  return ready
}

export const Film: React.FC<FilmProps> = ({ music }) => {
  const ready = useFonts()
  const f = useCurrentFrame()
  const cardFrom = SCENES.card[0] * BAR
  const cardTo = SCENES.card[1] * BAR
  const letterbox = f >= cardFrom + 2 && f < cardTo ? 0 : 1
  const vol = interpolate(f, [0, 8, TOTAL_FRAMES - 60, TOTAL_FRAMES], [0, 1, 1, 0], { extrapolateLeft: 'clamp', extrapolateRight: 'clamp' })
  if (!ready) return <AbsoluteFill style={{ background: '#000' }} />
  return (
    <AbsoluteFill style={{ background: '#000' }}>
      {music && <Audio src={staticFile('score.m4a')} volume={vol} />}
      <Sequence {...at('light')}><FirstLight dur={dur('light')} /></Sequence>
      <Sequence {...at('letters')}><FourLetters dur={dur('letters')} /></Sequence>
      <Sequence {...at('helix')}><Helix dur={dur('helix')} /></Sequence>
      <Sequence {...at('counter')}><Counter dur={dur('counter')} /></Sequence>
      <Sequence {...at('step')}><StepOne dur={dur('step')} /></Sequence>
      <Sequence {...at('road')}><Road dur={dur('road')} /></Sequence>
      <Sequence {...at('stars')}><Constellation dur={dur('stars')} /></Sequence>
      <Sequence {...at('card')}><Card dur={dur('card')} /></Sequence>
      <Sequence {...at('outro')}><Outro dur={dur('outro')} /></Sequence>
      {/* white carried over from the bloom / dive into the next scene */}
      <Flash at={SCENES.letters[0] * BAR} hold={2} release={20} />
      <Flash at={SCENES.step[0] * BAR} hold={3} release={26} />
      <AbsoluteFill style={{ opacity: letterbox }}><Letterbox /></AbsoluteFill>
      <Grain strength={lerpc(f, cardFrom, cardFrom + 10, 0.07, 0.05)} vignette={letterbox} />
    </AbsoluteFill>
  )
}
