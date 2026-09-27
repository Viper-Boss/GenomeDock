// SPDX-License-Identifier: AGPL-3.0-only
import React from 'react'
import { Composition } from 'remotion'
import { Roadmap, TOTAL, type RoadmapProps } from './Roadmap'

// Vertical 1080×1920 @ 30 fps for Douyin / TikTok / Reels / Shorts.
export const Root: React.FC = () => (
  <>
    <Composition id="RoadmapZH" component={Roadmap} durationInFrames={TOTAL} fps={30} width={1080} height={1920} defaultProps={{ lang: 'zh', qr: false } satisfies RoadmapProps} />
    <Composition id="RoadmapEN" component={Roadmap} durationInFrames={TOTAL} fps={30} width={1080} height={1920} defaultProps={{ lang: 'en', qr: false } satisfies RoadmapProps} />
  </>
)
