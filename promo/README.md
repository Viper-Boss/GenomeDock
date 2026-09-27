# GenomeDock film

A 66-second cinematic short (1920×1080, 30 fps, 2.39:1 letterbox) with bilingual subtitles
(Chinese line + English italic line) and an original score. Made with [Remotion](https://www.remotion.dev/).

| Time | Scene |
|---|---|
| 0:00 | A band of light; one point of it is *you* — three billion letters |
| 0:08 | Warp through a field of A / T / G / C; base pairing |
| 0:17 | A giant particle double helix — two metres of DNA in every cell |
| 0:28 | The cost of a genome: $2 700 000 000 → a few hundred dollars |
| 0:34 | Step one: GenomeDock (karyotype scan, open source, local-only) |
| 0:40 | The road ahead: a living cell, the roadmap orbiting it, biological age 80 → 18 |
| 0:51 | Supporters as stars, connected into a double-helix constellation |
| 0:55 | End card: GenomeDock, Alipay / WeChat QR codes, ¥2 |
| 1:04 | github.com/Viper-Boss/GenomeDock |

## Render

```bash
cd promo
pnpm install
pnpm render     # → out/genomedock-film.mp4
pnpm studio     # live preview / editing in the browser
```

Remotion downloads its own headless Chrome on first use. If that is blocked, pass an installed
Chrome: `pnpm render -- --browser-executable="C:\Program Files\Google\Chrome\Application\chrome.exe"`.

## Music

`music/score.py` synthesises the score from scratch (numpy/scipy, no samples): F minor, 112.5 bpm,
so one bar is exactly 64 video frames and every cut lands on a bar line (build at 0:28, drop at 0:34).

```bash
pip install numpy scipy
python music/score.py
ffmpeg -i music/score.wav -c:a aac -b:a 192k public/score.m4a
```

Render without music: `--props='{"music":false}'`.

## Editing

- Text and timeline: `src/film/copy.ts` (scenes are measured in bars of 64 frames).
- Scenes: `src/film/scenes1.tsx`, `src/film/scenes2.tsx`; subtitles and HUD: `src/film/hud.tsx`.
- QR codes: `public/alipay.png`, `public/wechat.png`.

## Licences

Remotion is free for individuals and companies with up to 3 employees; larger companies need a
[Remotion company licence](https://www.remotion.dev/license). Fonts (Noto Sans SC, EB Garamond,
JetBrains Mono via Fontsource) are under the SIL Open Font License. The score is original.
