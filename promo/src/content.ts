// SPDX-License-Identifier: AGPL-3.0-only
// Video text. `**word**` is highlighted in gold.

export type Lang = 'zh' | 'en'

export interface Stage {
  t: string
  d: string[]
  status: 'next' | 'plan' | 'dream'
}

export interface Copy {
  hook: string[]
  dev1: string
  dev2: string
  tokenLabel: string
  tokenLow: string
  dev3: string[]
  step1Kicker: string
  step1Sub: string
  step1Chips: string[]
  done: string
  status: Record<Stage['status'], string>
  stages: Stage[]
  ask1: string
  ask2: string
  amount: string
  ask3: string
  end1: string[]
  endOpen: string
  endOr: string
  sponsorNav: string
  navItems: string[]
  perks: string[]
  alipay: string
  wechat: string
  disclaimer: string
}

export const REPO = 'github.com/Viper-Boss/GenomeDock'

export const COPY: Record<Lang, Copy> = {
  zh: {
    hook: ['如果有一天', '**衰老**不再是终点？'],
    dev1: '我是一个独立开发者',
    dev2: '为爱发电',
    tokenLabel: 'AI TOKEN 余额',
    tokenLow: '余额不足',
    dev3: ['很多个深夜，下一个功能就在脑子里', '却只能看着额度见底，**停下来**'],
    step1Kicker: '第一步 · 已经做到了',
    step1Sub: '个人基因组数据工具',
    step1Chips: ['开源', '免费', '数据不出本机'],
    done: '已完成',
    status: { next: '下一步', plan: '规划中', dream: '远景' },
    stages: [
      { t: '看基因，猜长相', d: ['用 AI 读懂基因组', '预测一个人**长什么样**'], status: 'next' },
      { t: '遗传疾病风险预测', d: ['提前知道风险', '才有机会**提前预防**'], status: 'plan' },
      { t: '个人基因组人造血液', d: ['手术不再因为**缺血**而等待', '不再只能依靠献血'], status: 'dream' },
      { t: '在猪身上培育人体器官', d: ['按你的基因组培育可移植器官', '告别漫长的**等待名单**'], status: 'dream' },
      { t: '全身再生', d: ['为衰老的大脑，准备一副年轻的身体', '让她重返 **18 岁**', '让他更高、更帅、更有力量'], status: 'dream' },
      { t: '挣脱死亡的束缚', d: ['衰老不再是终点', '告别不再是**必然**'], status: 'dream' },
      { t: '飞向星辰大海', d: ['当生命不再短暂', '宇宙就不再**遥远**'], status: 'dream' },
    ],
    ask1: '而这一切的起点',
    ask2: '只需要你的',
    amount: '¥2',
    ask3: '一次公交车的钱',
    end1: ['你的 **2 块钱**', '就是这条路的第一步'],
    endOpen: '打开 GenomeDock → 左侧「赞助作者」',
    endOr: '或者：打开 GenomeDock → 左侧「赞助作者」',
    sponsorNav: '赞助作者',
    navItems: ['首页', '基因组文件', '格式转换', '参考基因组', '系统设置'],
    perks: ['赞助者优先内测新功能', '软件永远开源免费'],
    alipay: '支付宝',
    wechat: '微信',
    disclaimer: '路线图为长期愿景，需科研突破及伦理、法律许可，不构成承诺',
  },
  en: {
    hook: ['What if one day', '**ageing** was no longer the end?'],
    dev1: "I'm an indie developer",
    dev2: 'Built for love',
    tokenLabel: 'AI TOKEN BALANCE',
    tokenLow: 'LOW BALANCE',
    dev3: ['Many nights, the next feature is right there in my head', '— and I have to **stop** when the credits run out'],
    step1Kicker: 'Step 1 · Done',
    step1Sub: 'Personal genome data toolkit',
    step1Chips: ['Open source', 'Free', 'Data stays on your device'],
    done: 'DONE',
    status: { next: 'Next', plan: 'Planned', dream: 'Vision' },
    stages: [
      { t: 'A face from your genes', d: ['AI reads a genome', 'and predicts **what you look like**'], status: 'next' },
      { t: 'Genetic disease risk', d: ['Know the risk early', 'so you can **act early**'], status: 'plan' },
      { t: 'Blood from your own genome', d: ['No surgery waits for **blood**', 'no more relying on donors'], status: 'dream' },
      { t: 'Human organs grown in pigs', d: ['Transplantable organs from your genome', 'no more **waiting lists**'], status: 'dream' },
      { t: 'A whole new body', d: ['A young body for an ageing mind', 'back to **18**', 'taller, stronger, healthier'], status: 'dream' },
      { t: 'Beyond death', d: ['Ageing is no longer the end', 'goodbye is no longer **inevitable**'], status: 'dream' },
      { t: 'To the stars', d: ['When life is no longer short', 'the universe is no longer **far**'], status: 'dream' },
    ],
    ask1: 'And where it all begins',
    ask2: 'All it takes is',
    amount: '$1',
    ask3: 'the price of a bus ride',
    end1: ['Your **$1**', 'is the first step on this road'],
    endOpen: 'Open GenomeDock → Sponsor',
    endOr: 'or open GenomeDock → Sponsor',
    sponsorNav: 'Sponsor',
    navItems: ['Home', 'Genome files', 'Convert', 'References', 'Settings'],
    perks: ['Sponsors try new features first', 'Free and open source, forever'],
    alipay: 'Alipay',
    wechat: 'WeChat Pay',
    disclaimer: 'The roadmap is a long-term vision that needs scientific breakthroughs, ethical review and legal approval. It is not a promise.',
  },
}

export function allText(c: Copy): string {
  return JSON.stringify(c) + REPO + 'GenomeDock0123456789%'
}
