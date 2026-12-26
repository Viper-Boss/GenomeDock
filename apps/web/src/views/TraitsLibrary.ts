// SPDX-License-Identifier: AGPL-3.0-only
// Bundled educational text only. No genotype-to-phenotype rules.
export type Bilingual = [zh: string, en: string]

interface Topic {
  id: 'blood' | 'hair' | 'eyes' | 'texture' | 'earwax' | 'lactose' | 'height' | 'skin' | 'alcohol'
  label: Bilingual
  title: Bilingual
  explanation: Bilingual
  limit: Bilingual
  genes: string[]
  examples: { name: Bilingual; detail: Bilingual; tint?: string; markers?: string }[]
  quiz: { question: Bilingual; correct: boolean; why: Bilingual }
  sources: { title: string; url: string }[]
}

const medline = (subject: string, slug: string) => ({
  title: 'MedlinePlus Genetics · ' + subject,
  url: 'https://medlineplus.gov/genetics/understanding/traits/' + slug + '/',
})

export const topics: Topic[] = [
  {
    id: 'blood',
    label: ['血型', 'Blood group'],
    title: ['A、B、AB 和 O 有什么区别？', 'What sets A, B, AB and O apart?'],
    explanation: [
      '看看红细胞表面的标记。ABO 基因影响 A、B 抗原的形成。它们通常需要一种叫 H 抗原的底物，FUT1 基因参与生成这种底物。',
      'Look at the markers on red cells. The ABO gene affects the formation of A and B antigens. Both normally need a starting material called H antigen, which FUT1 helps produce.',
    ],
    limit: [
      '这里只演示常见类型。稀有亚型和 H 抗原缺失等情况会让判断更复杂。单个位点不能定血型，临床血型须经专业检测确认。请勿用于输血或亲缘判断。',
      'These examples cover common groups. Rare subgroups and missing H antigen complicate typing. A single variant cannot establish a blood group. Clinical typing requires lab confirmation. Do not use this for transfusion or parentage decisions.',
    ],
    genes: ['ABO', 'FUT1'],
    examples: [
      {
        name: ['AB 型', 'AB'],
        markers: 'AB',
        detail: ['同时带有 A 和 B 两种抗原。', 'Both A and B antigens are present.'],
      },
      {
        name: ['A 型', 'A'],
        markers: 'A',
        detail: ['带有 A 抗原，没有 B 抗原。', 'A antigen is present and B is absent.'],
      },
      {
        name: ['B 型', 'B'],
        markers: 'B',
        detail: ['带有 B 抗原，没有 A 抗原。', 'B antigen is present and A is absent.'],
      },
      {
        name: ['O 型', 'O'],
        markers: '',
        detail: [
          '没有 A 或 B 抗原，仍可有其他抗原。',
          'Neither A nor B is present. Other antigens can still be present.',
        ],
      },
    ],
    quiz: {
      question: ['知道是 O 型，就能确定 RhD 阴性吗？', 'Does group O always mean RhD negative?'],
      correct: false,
      why: [
        'RhD 取决于另一种抗原 D。O 型也分 RhD 阳性和阴性。',
        'RhD depends on a different antigen, D. Group O can be RhD positive or negative.',
      ],
    },
    sources: [
      { title: 'NCBI Bookshelf · The ABO blood group', url: 'https://www.ncbi.nlm.nih.gov/sites/books/NBK2267/' },
      { title: 'NHS · Blood groups', url: 'https://www.nhs.uk/tests-and-treatments/blood-groups/' },
    ],
  },
  {
    id: 'hair',
    label: ['发色', 'Hair colour'],
    title: ['为什么发色有深浅和冷暖之分？', 'What gives hair its range of shades?'],
    explanation: [
      '头发里两类色素的比例和总量会影响发色。真黑素带来棕黑色调，褐黑素带来偏红的色调。MC1R 参与调节色素类型，还有许多基因共同影响颜色。',
      'Hair colour depends on the amounts and balance of two pigments. Eumelanin contributes brown and black tones, while pheomelanin contributes red tones. MC1R helps regulate pigment type alongside many other genes.',
    ],
    limit: [
      '有些欧洲血统儿童的浅色头发在青春期会变深。年龄和压力等因素也可能影响白发出现的时间。单个基因无法可靠预告个人一生的发色。',
      'In some children of European ancestry, light hair darkens by adolescence. Age and factors such as stress can affect greying. One gene cannot reliably predict hair colour over a lifetime.',
    ],
    genes: ['MC1R', 'ASIP', 'OCA2', 'TYR'],
    examples: [
      { name: ['黑色', 'Black'], detail: ['真黑素含量高。', 'High levels of eumelanin.'], tint: '#26232a' },
      {
        name: ['棕色', 'Brown'],
        detail: ['真黑素含量通常比黑发少。', 'Usually less eumelanin than in black hair.'],
        tint: '#744129',
      },
      { name: ['金色', 'Blond'], detail: ['真黑素含量很少。', 'Very little eumelanin.'], tint: '#c59b49' },
      { name: ['红色', 'Red'], detail: ['褐黑素占比较高。', 'A higher share of pheomelanin.'], tint: '#b04925' },
    ],
    quiz: {
      question: ['同一个人的天然发色会随年龄变化吗？', 'Can natural hair colour change with age?'],
      correct: true,
      why: [
        '例如，毛囊逐渐减少色素生成时，头发可能变灰白。',
        'Hair can turn grey as the follicles produce less pigment.',
      ],
    },
    sources: [medline('Hair colour', 'haircolor')],
  },
  {
    id: 'eyes',
    label: ['眼睛颜色', 'Eye colour'],
    title: ['眼睛的颜色来自哪里？', 'Where does eye colour come from?'],
    explanation: [
      '瞳孔周围的彩色部分叫虹膜。它前层的黑色素含量影响眼睛颜色。OCA2 参与色素形成，附近 HERC2 的一段 DNA 能调节 OCA2 的活性。',
      'The iris is the coloured ring around the pupil. Melanin in its front layers affects eye colour. OCA2 helps produce pigment, and a nearby segment of HERC2 regulates OCA2 activity.',
    ],
    limit: [
      '虹膜色调连续变化，分成几类只是为了方便比较。多个基因共同作用，不能套用简单的显性、隐性规则推算孩子的眼睛颜色或判断亲缘。',
      'Iris shades form a continuum. The groups simply make comparison easier. Multiple genes contribute, so simple dominant and recessive rules cannot determine a child’s eye colour or parentage.',
    ],
    genes: ['OCA2', 'HERC2', 'TYR', 'IRF4'],
    examples: [
      {
        name: ['棕色', 'Brown'],
        detail: ['虹膜前层的黑色素通常较多。', 'Typically more melanin in the front of the iris.'],
        tint: '#905332',
      },
      {
        name: ['榛色', 'Hazel'],
        detail: ['榛色是连续色谱中的一组中间色调。', 'Hazel covers a range of intermediate shades.'],
        tint: '#888443',
      },
      {
        name: ['蓝色', 'Blue'],
        detail: [
          '与棕色相比，虹膜前层黑色素通常较少。',
          'Typically less melanin in the front of the iris than in brown eyes.',
        ],
        tint: '#4b8cb5',
      },
    ],
    quiz: {
      question: [
        '两位家长的眼睛都是蓝色，孩子就一定是蓝眼睛吗？',
        'Must two blue-eyed parents have a blue-eyed child?',
      ],
      correct: false,
      why: [
        '不同基因的组合可能产生少见的色调组合，孩子也可能有棕色眼睛。',
        'Several genes act together. Although unusual, a child could have brown eyes.',
      ],
    },
    sources: [medline('Eye colour', 'eyecolor')],
  },
  {
    id: 'texture',
    label: ['发质', 'Hair texture'],
    title: ['发丝粗细和卷曲程度是一回事吗？', 'Are thickness and curl the same trait?'],
    explanation: [
      '发丝直径和弯曲程度是两个不同的观察角度。在部分亚洲人群中，研究发现 EDAR 和 FGFR2 的变异与发丝粗细相关。北欧血统人群的研究则发现 TCHH 与发质相关。',
      'Diameter and curvature describe different aspects of hair. In some Asian populations, EDAR and FGFR2 variants have been associated with thickness. Studies in people of northern European ancestry found associations between TCHH and hair texture.',
    ],
    limit: [
      '研究人群不同，关联也可能不同。年龄、激素和烫发等外在处理都会影响发质。不能从发质推断祖源，也不能把人群关联直接套用到个人。',
      'Associations may differ by population. Age, hormones and treatments such as perms can change texture. Hair texture cannot establish ancestry, and population associations do not determine an individual’s traits.',
    ],
    genes: ['EDAR', 'FGFR2', 'TCHH'],
    examples: [
      { name: ['直发', 'Straight'], detail: ['发丝弯曲程度较小。', 'The strand has little curvature.'] },
      { name: ['波浪发', 'Wavy'], detail: ['发丝呈舒展的波浪形。', 'The strand forms broad waves.'] },
      {
        name: ['卷发', 'Curly'],
        detail: ['发丝在较短距离内反复弯曲。', 'The strand bends more often over the same length.'],
      },
    ],
    quiz: {
      question: [
        '只改变发丝的粗细，卷曲程度可以保持不变吗？',
        'Can strands of different thickness have the same curl?',
      ],
      correct: true,
      why: [
        '粗细描述直径，卷曲程度描述形状。示意图只改变了形状。',
        'Thickness describes diameter, curl describes shape. The illustration varies only the shape.',
      ],
    },
    sources: [medline('Hair texture', 'hairtexture')],
  },
  {
    id: 'earwax',
    label: ['耳垢类型', 'Earwax'],
    title: ['为什么耳垢有干湿之分？', 'Why can earwax be dry or wet?'],
    explanation: [
      '耳道分泌物的成分影响耳垢质地。ABCC11 的一种常见变异与干型或湿型有关。',
      'Ear canal secretions influence wax consistency. A common ABCC11 variant is associated with dry or wet wax.',
    ],
    limit: [
      '这里只看一种常见变异，未覆盖稀有缺失。干湿类型不能用来判断健康或祖源。',
      'This check covers a common variant and misses rare deletions. Wax type cannot establish health or ancestry.',
    ],
    genes: ['ABCC11'],
    examples: [
      { name: ['干型', 'Dry'], detail: ['示意为较松散的浅色薄片。', 'Shown as scattered pale flakes.'] },
      { name: ['湿型', 'Wet'], detail: ['示意为较黏稠的琥珀色分泌物。', 'Shown as thicker amber deposits.'] },
    ],
    quiz: {
      question: ['只凭干湿类型能确定一个人的祖源吗？', 'Can earwax type alone determine ancestry?'],
      correct: false,
      why: [
        '不同群体之间存在重叠，单一特征不足以判断祖源。',
        'Populations overlap. A single trait cannot establish ancestry.',
      ],
    },
    sources: [{ title: 'Yoshiura et al. · ABCC11', url: 'https://pubmed.ncbi.nlm.nih.gov/16444273/' }],
  },
  {
    id: 'lactose',
    label: ['乳糖耐受', 'Lactose'],
    title: ['乳糖酶和乳糖耐受有什么关系？', 'How does lactase relate to lactose tolerance?'],
    explanation: [
      '乳糖酶能把乳糖分解成葡萄糖和半乳糖。MCM6 内的调控区域会影响邻近的 LCT 基因在成年后的表达。',
      'Lactase splits lactose into glucose and galactose. A regulatory region in MCM6 affects expression of the nearby LCT gene in adulthood.',
    ],
    limit: [
      '乳糖酶活性、乳糖吸收和进食后是否出现症状是不同问题。本页不能诊断或排除乳糖不耐受，也不用于判断牛奶过敏或制定饮食方案。',
      'Lactase activity, lactose absorption and digestive symptoms are distinct. This page cannot diagnose or exclude intolerance, assess milk allergy or guide a diet.',
    ],
    genes: ['MCM6', 'LCT'],
    examples: [
      { name: ['分解前', 'Before'], detail: ['乳糖由相连的两部分组成。', 'Lactose consists of two linked sugars.'] },
      {
        name: ['分解后', 'After'],
        detail: ['乳糖酶分开这两部分，形成葡萄糖和半乳糖。', 'Lactase separates them into glucose and galactose.'],
      },
    ],
    quiz: {
      question: ['乳糖吸收不良的人一定会有症状吗？', 'Does lactose malabsorption always cause symptoms?'],
      correct: false,
      why: [
        '吸收不良的人也可能没有症状。遗传标记不足以预测实际反应。',
        'Some people with malabsorption have no symptoms. A marker alone cannot predict a reaction.',
      ],
    },
    sources: [
      {
        title: 'NIDDK · Lactose intolerance',
        url: 'https://www.niddk.nih.gov/health-information/digestive-diseases/lactose-intolerance/definition-facts',
      },
      { title: 'Enattah et al. · LCT', url: 'https://pubmed.ncbi.nlm.nih.gov/11788828/' },
      { title: 'Tishkoff et al. · Lactase persistence', url: 'https://pubmed.ncbi.nlm.nih.gov/17159977/' },
    ],
  },
  {
    id: 'height',
    label: ['身高', 'Height'],
    title: ['一个标记能说明长多高吗？', 'How much can one marker tell us about height?'],
    explanation: [
      'HMGA2 附近一个常见位点与研究人群的平均身高有关。同一分型的人身高仍有很大差别。',
      'A common marker near HMGA2 is associated with mean height in research cohorts. People with the same genotype still vary widely.',
    ],
    limit: [
      '身高受许多基因、成长阶段、营养和健康状况影响。不推算个人厘米数或儿童成年身高。',
      'Many genes, age, nutrition and health contribute. No estimates in centimetres or projections of adult height for children.',
    ],
    genes: ['HMGA2'],
    examples: [
      {
        name: ['个体差异', 'Individuals'],
        detail: ['柱高表示虚构示例，展示同组内的差异。', 'Illustrative bars show variation within one group.'],
      },
      {
        name: ['群体均值', 'Group mean'],
        detail: [
          '虚线表示这组示例的均值，个体可以高于或低于均值。',
          'The dashed line shows the average of these examples. Individuals can fall above or below it.',
        ],
      },
    ],
    quiz: {
      question: ['一个位点能确定最终身高吗？', 'Does one site determine final height?'],
      correct: false,
      why: ['一个位点只能解释很小一部分群体差异。', 'One site explains very little variation.'],
    },
    sources: [
      { title: 'Lettre 2008 · Table 1', url: 'https://pmc.ncbi.nlm.nih.gov/articles/PMC2687076/' },
      { title: 'Weedon et al. · HMGA2', url: 'https://pubmed.ncbi.nlm.nih.gov/17767157/' },
    ],
  },
  {
    id: 'skin',
    label: ['肤色', 'Skin pigmentation'],
    title: ['黑色素指数测量什么？', 'What does the melanin index measure?'],
    explanation: [
      '皮肤中的黑色素会影响光的反射。研究人员用仪器测量色素水平，再比较不同分型组的统计差异。',
      'Melanin affects the light reflected by skin. Researchers measure pigmentation and compare results between groups.',
    ],
    limit: [
      '两处关联来自巴西研究。其他基因、日晒与测量部位也会影响结果。不生成个人色卡，不推断族群或祖源。',
      'These two associations come from Brazilian samples. Other genes, sun exposure and measurement site matter. No personal colour swatch or ancestry inference.',
    ],
    genes: ['SLC24A5', 'SLC45A2'],
    examples: [
      {
        name: ['较少颗粒', 'Fewer granules'],
        detail: [
          '圆点示意色素颗粒分布，和个人样本无关。',
          'Dots illustrate pigment granules independently of any sample.',
        ],
      },
      {
        name: ['较多颗粒', 'More granules'],
        detail: [
          '示意图只改变颗粒数量，不对应任何人的皮肤颜色。',
          'Only the illustrative granule count changes. No skin colour is assigned.',
        ],
      },
    ],
    quiz: {
      question: ['两个标记能确定肤色吗？', 'Can two markers establish skin tone?'],
      correct: false,
      why: ['不同基因和环境的影响相互重叠。', 'Many genetic and environmental influences overlap.'],
    },
    sources: [
      { title: 'Valenzuela 2011 · Table 3', url: 'https://doi.org/10.4172/2157-7145.1000139' },
      { title: 'Skin pigmentation in Brazil · Table 2', url: 'https://pmc.ncbi.nlm.nih.gov/articles/PMC4014568/' },
    ],
  },
  {
    id: 'alcohol',
    label: ['酒精代谢', 'Alcohol metabolism'],
    title: ['乙醇和乙醛分别怎样分解？', 'What happens to ethanol and acetaldehyde?'],
    explanation: [
      'ADH1B 参与把乙醇转为乙醛，ALDH2 参与把乙醛转为乙酸。两种酶参与不同步骤。',
      'ADH1B helps convert ethanol into acetaldehyde. ALDH2 helps convert acetaldehyde into acetate. The enzymes act at different steps.',
    ],
    limit: [
      '体外酶活性不能直接代表体内代谢速度。不能由分型推断个人酒量、饮酒安全性或建议饮酒量。',
      'Lab enzyme activity does not establish personal clearance rates. Genotypes cannot tell you your tolerance or how much is safe to drink.',
    ],
    genes: ['ADH1B', 'ALDH2'],
    examples: [
      {
        name: ['ADH1B', 'ADH1B'],
        detail: ['第一步将乙醇转为乙醛。', 'The first step produces acetaldehyde from ethanol.'],
      },
      {
        name: ['ALDH2', 'ALDH2'],
        detail: ['第二步将乙醛转为乙酸。', 'The next step converts acetaldehyde into acetate.'],
      },
    ],
    quiz: {
      question: ['分型能决定一个人的安全饮酒量吗？', 'Can genotype establish safe intake?'],
      correct: false,
      why: ['酶活性相关标记无法回答饮酒是否安全。', 'These markers cannot establish safety.'],
    },
    sources: [
      { title: 'ALDH2 · Liver activity', url: 'https://pubmed.ncbi.nlm.nih.gov/23909789/' },
      { title: 'ADH1B · Enzyme kinetics', url: 'https://pubmed.ncbi.nlm.nih.gov/3885259/' },
    ],
  },
]
