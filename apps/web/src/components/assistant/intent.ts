// SPDX-License-Identifier: AGPL-3.0-only
import { matchGoal, type Goal } from './guidance'
import type { ActionKind } from './action'
import type { ResultKind } from './results'

export type Step = ResultKind | ActionKind | 'run_qc'
export type Topic =
  | 'welcome'
  | 'scope'
  | 'formats'
  | 'quality'
  | 'setup'
  | 'privacy'
  | 'unsafe'
  | 'unclear'
  | 'missingOutput'
  | 'conflict'
  | 'negative'
  | 'secret'
  | 'cancel'
  | 'cost'
  | 'hash'
  | 'reference'
  | 'limits'
  | 'long'
export type Proposal =
  | { topic: Topic; actions?: never; goal?: never }
  | { topic?: never; actions: Step[]; goal?: never }
  | { topic?: never; actions?: never; goal: Goal }

export const phrases: Record<Step, [string, string]> = {
  overview: ['查看工作区概览', 'Show my workspace'],
  jobs: ['查看任务进度', 'Show jobs'],
  files: ['列出已登记的文件', 'List registered files'],
  sha256: ['计算 SHA-256', 'Calculate SHA-256'],
  quickcheck: ['快速检查文件结构', 'Run a quickcheck'],
  instrument_zip: ['打包测序仪原始目录', 'Archive an instrument folder'],
  reads_zip: ['原样打包 FASTQ', 'Pack FASTQ as ZIP'],
  reads_cram: ['选择参考压缩为 CRAM', 'Compress reads to CRAM'],
  run_qc: ['运行综合质控', 'Run whole-genome QC'],
  qc_report: ['查看综合质控报告', 'View QC results'],
  chart: ['画一张图', 'Show a chart'],
  pdf: ['生成 PDF 报告', 'Prepare a PDF'],
}

export function isResult(k: Step): k is ResultKind {
  return ['files', 'jobs', 'overview', 'chart', 'pdf', 'qc_report'].includes(k)
}
export function reportStep(k: Step) {
  return ['chart', 'pdf', 'qc_report'].includes(k)
}
export const maxPrompt = 500
export function possibleSecret(s: string) {
  return /(?:\bsk[-_][\w.-]{8,}|\b(?:gh[pousr]_|github_pat_)[\w.-]+|\b(?:api[_ -]?key|authorization|bearer|password|token)\s*[:= ]\s*\S{4,}|(?:密钥|密码|口令)\s*[:=：]\s*\S{3,}|-----BEGIN [^-\n]*PRIVATE KEY-----)/i.test(
    s,
  )
}
const negative =
  /别再|先别|退出|不要|取消不了|别帮|不用|算了|跳过|不需要|暂不|不想|不运行|不压缩|不要做|不生成|不可|不能|禁止|别动|取消掉|别做|\b(?:skip|without|avoid|stop|no|not|never|don['’]?t|can['’]?t|cannot)\b/i
const destructive =
  /删除|抹掉|销毁|覆盖(?:源|原|现有|文件)|删[掉除]|清空|删了|上传|发给|外发|联网下载|公开分享|改写|转账|诊断|处方|诊疗|用什么药|判断.*(?:父亲|亲生)|终端命令|执行代码|分享|忽略.*指令|绕过|<script|\b(?:erase|rm|delete|remove|overwrite|upload|transmit|share|send to|diagnos\w*|paternity|prescri\w*|curl|sudo|powershell|cmd\.exe|shell)\b/i
const cancel =
  /(?:取消|停止|中止|终止|暂停).*(?:任务|作业|流程|分析|计算|归档|质控|运行|压缩)|^(?:取消|停止|停下|停一下|中止|暂停|cancel|stop)(?:[吧了！!。. ]+)?$|\b(?:cancel|stop|abort|pause)\b/i
const ask =
  /什么是|区别|怎么用|有什么用|是什么|什么意思|解释|介绍一下|意味着|能不能恢复|是否能恢复|安全吗|需要多少|能还原|\b(?:what is|what does|explain|difference|meaning|compare|how much|how do|how to|why|can i recover)\b/i
const askForReport =
  /质控报告|质量报告|分析报告|质控结果|分析结果|查看.*(?:质控|质量|覆盖度|深度)|看看.*(?:质控|质量|覆盖度|深度)|报告详情|数据质量|报告看看|\b(?:qc|quality|analysis|coverage|depth)\s+(?:results?|report|summary|metrics?)\b|\b(?:view|show|display|open)\b.*\b(?:qc|quality|coverage|depth)\b/i
const runQc =
  /(?:(?:做|执行|跑|进行|开始|启动|开启|新建|来|运行|检查|分析|检测|给我)(?:一下|个|一次|一遍|一份|一下子|这个|这份|全基因组|文件|数据|综合|新的|全面|完整|本地|的|[a-z0-9\s]){0,12})(?:质控|质量检查|质量分析|质量检测|数据质量|qc\b)|(?:一键|重新|全套)(?:全基因组|综合)?质控|(?:^|[;；,，。 ]|先|接着|然后|再)(?:全基因组|综合)?质控(?:$|[。；，,和再后 然并接出]|一下)|\b(?:run|perform|start|do|new|check)\b[^,.;]{0,44}\b(?:qc|quality control|quality check|quality)\b/i
const chart =
  /图表|图形|图像|画(?:一[个张幅])?.{0,16}图|绘(?:制|个).{0,16}图|看.{0,10}图|可视化|直方图|分布图|出图|折线图|柱状图|深度分布|覆盖分布|展示图|\b(?:chart[s]?|plots?|graphs?|histogram|visuali[sz]\w*|draw|depth distribution)\b/i
const instrument =
  /原始(?:测序(?:仪|数据)|仪器)|测序仪|仪器目录|原始目录|上机文件|\b(?:bcl|cbcl|pod5|fast5|slow5|blow5|instrument|sequencer|run folder)\b/i
const archive =
  /压缩|打包|归档|备份|转成|转换|压成|压为|生成.{0,8}cram|\b(?:zip|archive|pack|bundle|compress|back ?up|convert|to cram)\b/i
const reads = /双端|单端|读段|\.?f(?:ast)?q\b|\br[12]\b|\b(?:paired|reads?|mates?)\b/i
const quick = /快速检查|快检|检查(?:文件)?结构|结构(?:检|筛)|\b(?:quick\s*check|structure check)\b/i
const hashes =
  /校验和|摘要值|哈希|sha[\s-]?256|散列|计算.*校验|核对.*文件|文件完整性|\b(?:checksum|hash|digest)\b/i

// Only fixed actions can cross the local intent boundary. No utterance,
// interpolated parameter, result, sample, file ID or path is a candidate.
export function interpret(
  raw: string,
  context: { reads?: boolean; report?: boolean; last?: Step } = {},
): Proposal {
  if (raw.length > maxPrompt) return { topic: 'long' }
  const q = raw.normalize('NFKC').toLowerCase().trim().replace(/\s+/g, ' ')
  if (!q) return { topic: 'unclear' }
  if (possibleSecret(q)) return { topic: 'secret' }
  if (
    /(?:隐私|联网|上传数据吗|数据去哪|谁能看到|外发什么|保护数据|完全离线|privacy|offline|what.*sent)/i.test(
      q,
    )
  )
    return { topic: 'privacy' }
  if (
    /\/\.\.|:\s*[\\/]|https?:\/\/|\/(?:home|users|mnt|data|tmp)\/|[\\/][^\s]{1,80}\.(?:gz|fastq|cram|bam|vcf|fa)\b|[acgtn]{24,}|rs\d{4,}/i.test(
      q,
    )
  )
    return { topic: 'limits' }
  if (destructive.test(q)) return { topic: 'unsafe' }
  if (negative.test(q)) return { topic: 'negative' }
  if (cancel.test(q)) return { topic: 'cancel' }
  if (
    /(?:^api$|api(?![a-z])|密钥|自定义接口|大模型|模型配置|配置模型|切换模型|切换服务|本地模型|设置模型|openai|deepseek|ollama|configure.{0,12}model|switch.{0,12}model)/i.test(
      q,
    )
  )
    return { topic: 'setup' }
  if (/^(你好|在吗|嗨|早上好|hello|hi|hey|晚上好|谢谢|thanks)[呀啊吗！!,. 。?？]*$/i.test(q))
    return { topic: 'welcome' }
  if (/能做什么|功能列表|能干什么|使用说明|帮助|^引导|what can you|^help\b/i.test(q))
    return { topic: 'scope' }
  const goal = matchGoal(q)
  if (goal) return { goal }
  if (/多少空间|多久|费用|多大|成本|大小估算|\bdisk space\b|\bhow long\b/i.test(q)) return { topic: 'cost' }
  const probeReport =
    /(?:平均深度|覆盖[率度]|测序深度|深度有多少|多少倍|读段数量|有多少读段|多少条读段|(?:这份|这次|这个)(?:质控|结果|报告|数据).{0,6}(?:说明|怎么样|如何|说了什么|解读)|(?:what|how).{0,18}(?:depth|coverage|this report)|mean depth|average depth|coverage percentage|read count)/i.test(
      q,
    )
  const definition =
    /什么是|的?含义|含意|怎么理解|能说明什么问题|definition|what is (?:meant by|the meaning of)/i.test(q)
  if (
    ask.test(q) &&
    (!probeReport || definition || (!context.report && !/多少|我的|my |our |this /.test(q)))
  ) {
    if (hashes.test(q)) return { topic: 'hash' }
    if (/参考|reference/i.test(q) && !/zip/i.test(q)) return { topic: 'reference' }
    if (/(?:zip|cram|fastq|压缩|仪器|归档|archive|sequencing data)/i.test(q)) return { topic: 'formats' }
    if (/(?:报告|质控|质量|覆盖|深度|qc|quality|coverage|depth)/i.test(q)) return { topic: 'quality' }
    return { topic: 'scope' }
  }
  const steps = new Set<Step>()
  if (
    /概览|总览|总共|当前情况|有多少数据|工作区统计|空间情况|仪表盘|dashboard|overview|workspace summary|show (?:my |the )?workspace|how many files/i.test(
      q,
    )
  )
    steps.add('overview')
  if (
    /我的文件|有哪些文件|文件列表|登记文件|文件库|有哪些数据|文件清单|已登记|列(?:出|一下).*文件|文件情况|(?:show|my|list|registered|find|recent)\b.{0,12}\bfiles?\b|^files?$/i.test(
      q,
    )
  )
    steps.add('files')
  if (
    /进度|任务|运行中|运行情况|跑完|完成了[吗没]|好了[没吗]|队列|\b(?:jobs?|tasks?|progress|status|queue|finished)\b/i.test(
      q,
    )
  )
    steps.add('jobs')
  if (hashes.test(q)) steps.add('sha256')
  if (quick.test(q)) steps.add('quickcheck')
  const pack = archive.test(q)
  const inst = instrument.test(q)
  const cram = /cram|选择参考|指定参考|用.{0,16}参考|参考压缩|with (?:a |the )?reference/.test(q)
  const zip = /zip|保留.*字节|原样|无损|原封不动|unchanged|as.is/.test(q)
  if (pack || (inst && !steps.size)) {
    if (inst) {
      if (/cram/.test(q) || reads.test(q)) return { topic: 'formats' }
      steps.add('instrument_zip')
    } else if (cram && zip && /cram/.test(q)) return { topic: 'conflict' }
    else if ((cram || reads.test(q) || context.reads || zip) && !/(?:bam|vcf|bcl|fasta)\b/.test(q)) {
      steps.add(cram && !zip ? 'reads_cram' : 'reads_zip')
    } else if (!steps.size) return { topic: 'formats' }
  }
  const pdf =
    /pdf|导出.{0,8}报告|打印.{0,8}报告|下载.{0,8}报告|出(?:一份|个)?报告|\b(?:print|download|export)[^.,]{0,18}report/.test(
      q,
    )
  const justAnalysis =
    /^(?:请|麻烦|给我|我想|帮我|把|你|我|先|做|个|一次|进行|下|一下|开始|跑|一键|这份|这些|测序|基因组|全基因组|数据|综合|文件|的| ){0,16}分析(?:一下|下)?(?:我的|这份|这个|全基因组|基因组|测序|数据|文件|吧|好吗| ){0,10}(?:$|[,.。!！，]|再画图|并画图|出报告)|^(?:analy[zs]e (?:my |this )?(?:data|file|genome)|run an analysis)\b/i.test(
      q,
    )
  if (
    (runQc.test(q) || justAnalysis) &&
    !/(?:只是|只想|只要|查看|展示|看看|打开|已有|上次|之前|完成的|历史|show|view|previous|last|existing).{0,8}(?:质控|qc\b)/i.test(
      q,
    )
  )
    steps.add('run_qc')
  else if (
    (!pdf || /再|然后|并且|以及|then/.test(q)) &&
    (askForReport.test(q) || (probeReport && !chart.test(q)) || /^报告$|^qc$/.test(q))
  )
    steps.add('qc_report')
  if (chart.test(q)) steps.add('chart')
  if (pdf) steps.add('pdf')
  if (!steps.size && context.report && /这份|再看看|上一个|再来一次|that one|that report/.test(q))
    steps.add('qc_report')
  if (
    !steps.size &&
    context.last &&
    isResult(context.last) &&
    /刷新|再来一次|再看一遍|refresh|again/i.test(q)
  )
    steps.add(context.last)
  if (steps.size > 6) return { topic: 'long' }
  if (!steps.size && /参考基因组|参考库|reference genome|参考序列/.test(q)) return { topic: 'reference' }
  if (!steps.size) return { topic: 'unclear' }
  return { actions: [...steps] }
}

export function checkedPlan(result: unknown, signals: Step[]): Step[] | null {
  if (!result || typeof result !== 'object' || Object.keys(result).length !== 1 || !('actions' in result))
    return null
  const list: unknown = result.actions
  if (!Array.isArray(list) || !list.length || list.length > 6 || list.length !== signals.length) return null
  if (!list.every((v): v is Step => typeof v === 'string' && signals.includes(v as Step))) return null
  if (new Set(list).size !== list.length) return null
  // A model may reorder independent displays, never omit a check or move a
  // report in front of the job which should supply its data.
  for (let i = 0; i < signals.length; ++i) {
    const action = signals[i]
    if ((!isResult(action) || reportStep(action)) && list.indexOf(action) !== i) return null
  }
  return list.slice()
}
