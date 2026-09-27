// SPDX-License-Identifier: AGPL-3.0-only
import React from 'react'
import { Composition } from 'remotion'
import { TOTAL_FRAMES } from './film/copy'
import { Film, type FilmProps } from './film/Film'

// 1920×1080 @ 30 fps, bilingual subtitles (Chinese + English).
export const Root: React.FC = () => (
  <Composition id="GenomeDockFilm" component={Film} durationInFrames={TOTAL_FRAMES} fps={30} width={1920} height={1080} defaultProps={{ music: true } satisfies FilmProps} />
)
