# GenomeDock roadmap video

A 62-second vertical video (1080×1920, 30 fps) for Douyin / TikTok / Reels / Shorts, made with
[Remotion](https://www.remotion.dev/). It tells the same story as the in-app **Sponsor** page:
the developer building for love, step 1 (GenomeDock, done), the long-term roadmap, and the ask.

Two versions: `RoadmapZH` (Chinese, ¥2) and `RoadmapEN` (English, $1).

## Render

```bash
cd promo
pnpm install
pnpm render          # → out/genomedock-roadmap-zh.mp4 and out/genomedock-roadmap-en.mp4
pnpm studio          # live preview / editing in the browser
```

Remotion downloads its own headless Chrome on first use. If that is blocked, point it at an installed
Chrome / Chromium: `pnpm render:zh -- --browser-executable="C:\Program Files\Google\Chrome\Application\chrome.exe"`.

## Payment QR codes on the end card

Put `alipay.png` and `wechat.png` into `promo/public/`, then render with `--props='{"qr":true}'`:

```bash
npx remotion render RoadmapZH out/genomedock-roadmap-zh.mp4 --props='{"lang":"zh","qr":true}'
npx remotion render RoadmapEN out/genomedock-roadmap-en.mp4 --props='{"lang":"en","qr":true}'
```

Without them the end card shows where the Sponsor button is in the app.

## Editing

- Text (both languages): `src/content.ts` — `**word**` is highlighted in gold.
- Scenes and timing: `src/scenes.tsx`, `src/Roadmap.tsx` (`DUR`).
- The video has no music: add a track in your editing app (e.g. 剪映 / CapCut) so the platform's music
  library handles the licence.

## Licences

Remotion is free for individuals and companies with up to 3 employees; larger companies need a
[Remotion company licence](https://www.remotion.dev/license). Noto Sans SC (via Fontsource) is under the
SIL Open Font License; icons are from Lucide (ISC).
