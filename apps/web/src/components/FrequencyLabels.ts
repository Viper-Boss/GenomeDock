// SPDX-License-Identifier: AGPL-3.0-only
// Sampling labels from IGSR Phase 3, https://www.internationalgenome.org/data-portal/population
// These labels describe the cohorts, not the user.
const cohorts: Record<string, [string, string]> = {
  AFR: ['非洲 · 合并样本', 'African · pooled'],
  AMR: ['美洲 · 合并样本', 'Admixed American · pooled'],
  EAS: ['东亚 · 合并样本', 'East Asian · pooled'],
  EUR: ['欧洲 · 合并样本', 'European · pooled'],
  SAS: ['南亚 · 合并样本', 'South Asian · pooled'],
  ACB: ['巴巴多斯非洲裔', 'African Caribbean in Barbados'],
  ASW: ['美国西南部非洲裔', 'African ancestry in the southwestern US'],
  BEB: ['孟加拉国孟加拉人', 'Bengali in Bangladesh'],
  CDX: ['中国西双版纳傣族', 'Dai in Xishuangbanna, China'],
  CEU: ['美国犹他州西北欧祖源样本', 'Utah residents with northern and western European ancestry'],
  CHB: ['中国北京汉族', 'Han Chinese in Beijing'],
  CHS: ['中国南方汉族', 'Southern Han Chinese'],
  CLM: ['哥伦比亚麦德林', 'Colombians in Medellín'],
  ESN: ['尼日利亚埃桑人', 'Esan in Nigeria'],
  FIN: ['芬兰', 'Finnish in Finland'],
  GBR: ['英格兰及苏格兰', 'British in England and Scotland'],
  GIH: ['美国休斯敦古吉拉特裔', 'Gujarati Indian in Houston'],
  GWD: ['冈比亚西部地区', 'Gambian in Western Divisions'],
  IBS: ['西班牙伊比利亚人群', 'Iberian population in Spain'],
  ITU: ['英国泰卢固裔', 'Indian Telugu in the UK'],
  JPT: ['日本东京', 'Japanese in Tokyo'],
  KHV: ['越南胡志明市京族', 'Kinh in Ho Chi Minh City'],
  LWK: ['肯尼亚韦布耶卢希亚人', 'Luhya in Webuye, Kenya'],
  MSL: ['塞拉利昂门德人', 'Mende in Sierra Leone'],
  MXL: ['美国洛杉矶墨西哥裔', 'Mexican ancestry in Los Angeles'],
  PEL: ['秘鲁利马', 'Peruvians in Lima'],
  PJL: ['巴基斯坦拉合尔旁遮普人', 'Punjabi in Lahore, Pakistan'],
  PUR: ['波多黎各', 'Puerto Ricans in Puerto Rico'],
  STU: ['英国斯里兰卡泰米尔裔', 'Sri Lankan Tamil in the UK'],
  TSI: ['意大利托斯卡纳', 'Toscani in Italy'],
  YRI: ['尼日利亚伊巴丹约鲁巴人', 'Yoruba in Ibadan, Nigeria'],
}
const pooled = new Set(['AFR', 'AMR', 'EAS', 'EUR', 'SAS'])
export function isPooled(code: string) {
  return pooled.has(code)
}
export function samplingLabel(code: string, en: boolean) {
  return Object.prototype.hasOwnProperty.call(cohorts, code) ? code + ' · ' + cohorts[code][en ? 1 : 0] : code
}
