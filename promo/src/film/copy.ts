// SPDX-License-Identifier: AGPL-3.0-only
// Bilingual copy (Chinese line + English line, as in film subtitles) and the timeline.

/** 112.5 bpm at 30 fps → one beat = 16 frames, one bar = 64 frames. */
export const BEAT = 16
export const BAR = 64

/** Scene boundaries in bars. */
export const SCENES = {
  light: [0, 4],
  letters: [4, 8],
  helix: [8, 13],
  counter: [13, 16],
  step: [16, 19],
  road: [19, 24],
  stars: [24, 26],
  card: [26, 30],
  outro: [30, 31],
} as const
export const TOTAL_FRAMES = 31 * BAR

export interface Line {
  zh: string
  en: string
}

export const COPY = {
  light: {
    eyebrow: 'THE HUMAN GENOME · 人类基因组',
    line: { zh: '三十一亿个字母，写成了一个你。', en: 'Three billion letters — and together they spell you.' },
    callout: ['YOU · 你', '3.1 × 10⁹ BASE PAIRS · 23 CHROMOSOME PAIRS'],
  },
  letters: {
    eyebrow: 'BASE PAIRING · 碱基互补配对',
    line: { zh: '生命的全部秘密，只用了四个字母写成。', en: "All of life's secrets, written in just four letters." },
    formula: 'A = T    G ≡ C',
    formulaNote: 'WATSON – CRICK · 1953',
  },
  helix: {
    eyebrow: 'DOUBLE HELIX · 双螺旋',
    line: { zh: '每个细胞里的 DNA，展开约有两米长。', en: 'Unwound, the DNA in a single cell is two metres long.' },
    callout: ['CHROMOSOME 1 · 1 号染色体', '248 956 422 BASE PAIRS'],
    arc: '≈ 2 M UNWOUND · 展开约两米',
  },
  counter: {
    eyebrow: 'COST OF A GENOME · 测序成本',
    label: 'COST PER HUMAN GENOME · 单个人类基因组',
    lines: [
      { zh: '第一份人类基因组，用了十三年，约二十七亿美元。', en: 'The first human genome took thirteen years and some $2.7 billion.' },
      { zh: '今天，只需要几百美元。', en: 'Today, it takes a few hundred dollars.' },
    ] as Line[],
  },
  step: {
    eyebrow: 'STEP 01 · 第一步 · COMPLETE',
    tags: 'OPEN SOURCE · FREE · LOCAL-ONLY',
    tagsZh: '开源 · 免费 · 数据不出本机',
    line: { zh: '第一步：让每个人，都能在自己的电脑上读懂自己的基因组。', en: 'Step one: anyone can read their own genome — on their own computer.' },
  },
  road: {
    eyebrow: 'THE ROAD AHEAD · 未来之路 · VISION',
    ring: 'A FACE FROM YOUR GENES — GENETIC RISK, EARLY — BLOOD FROM YOUR OWN CELLS — ORGANS REGROWN IN THE LAB — A BODY RENEWED — BEYOND THE LIMITS OF LIFESPAN — TO THE STARS — ',
    ageLabel: 'BIOLOGICAL AGE · 生理年龄',
    lines: [
      { zh: '看见容貌，预见疾病。', en: 'To see a face in a genome. To foresee a disease.' },
      { zh: '用自己的细胞造血，在实验室里再生器官——不伤害任何生命。', en: 'Blood from your own cells. Organs regrown in the lab — harming no life.' },
      { zh: '让身体焕新，让时间慢下来。', en: 'Renew the body. Slow down time.' },
    ] as Line[],
  },
  stars: {
    eyebrow: 'SUPPORTERS · 支持者',
    line: { zh: '每一份支持，都是一颗星；连起来，就是通往未来的路。', en: 'Every supporter is a star. Connected, they chart the road ahead.' },
  },
  card: {
    tagline: '以热爱，改写生命的边界',
    taglineEn: 'Built for love, to redraw the limits of life.',
    ask: '一次公交车的车费',
    askEn: 'The price of a bus ride',
    amount: '¥2',
    alipay: '支付宝 · Alipay',
    wechat: '微信 · WeChat Pay',
    perk: '赞助者优先体验新功能 · Sponsors try new features first',
  },
  outro: {
    repo: 'github.com/Viper-Boss/GenomeDock',
    note: '路线图为长期愿景，需科学突破与伦理、法律许可，并非承诺。 The roadmap is a long-term vision, not a promise.',
  },
}

export function allText(): string {
  return JSON.stringify(COPY) + '0123456789$,.→ '
}
