// SPDX-License-Identifier: AGPL-3.0-only
import type { Step } from './intent'

// These menus must agree with Goal::menu in genome-service. Only this vocabulary
// can reach a model. User input and local workspace state never extend it.
export const menus = {
  first_steps: ['files', 'sha256', 'quickcheck', 'overview', 'run_qc'],
  preserve_files: ['sha256', 'reads_zip', 'instrument_zip', 'files'],
  save_space: ['overview', 'reads_cram', 'reads_zip', 'files'],
  inspect_quality: ['quickcheck', 'run_qc', 'qc_report', 'chart'],
  present_results: ['qc_report', 'chart', 'pdf', 'jobs'],
} as const satisfies Record<string, readonly Step[]>
export type Goal = keyof typeof menus
export const titles: Record<Goal, [string, string]> = {
  first_steps: ['刚拿到数据，先做什么？', 'Where do I start?'],
  preserve_files: ['如何保留原始文件？', 'How do I preserve the originals?'],
  save_space: ['怎样节省空间？', 'How can I save space?'],
  inspect_quality: ['怎样检查数据质量？', 'How do I check quality?'],
  present_results: ['怎样整理分析结果？', 'How do I present the results?'],
}
export const hints: Record<Step, [string, string]> = {
  files: [
    '先确认文件格式。没有记录时，回手动模式登记文件。',
    'Check the formats first. Register missing files in manual mode.',
  ],
  overview: ['核对可用空间和工作区中的记录数。', 'Check free space and workspace counts.'],
  jobs: ['确认任务是否已结束，再打开结果。', 'Check whether the job has finished before opening results.'],
  sha256: [
    '有交付清单时，先核对原件的 SHA-256。',
    'Compare the digest with your delivery manifest if available.',
  ],
  quickcheck: [
    '快速查看 BAM / CRAM 结构是否完整，不会检查每条记录。',
    'Screen a BAM or CRAM file. This does not check every record.',
  ],
  instrument_zip: [
    '打包仪器目录中支持的七类文件。其他配置需另行保管。',
    'Pack the seven supported instrument formats. Keep other run files separately.',
  ],
  reads_zip: [
    '保留 FASTQ 字节，已压缩文件打包后可能略大。',
    'Preserve FASTQ bytes. Compressed inputs can grow slightly.',
  ],
  reads_cram: [
    '短读段需要匹配的参考序列。顺序和头部可能变化，请保留原件。',
    'Use a matching reference for short reads. Keep originals as order and headers may change.',
  ],
  run_qc: [
    '用匹配的参考检查 BAM / CRAM。大文件会读取多次。',
    'Check BAM or CRAM against a matching reference. Large files need several passes.',
  ],
  qc_report: ['查看已有质控记录，无需重新计算。', 'Use a completed QC run without repeating the analysis.'],
  chart: [
    '选择一次质控，查看覆盖范围和深度分布。',
    'Select a QC run and examine coverage and depth distribution.',
  ],
  pdf: ['先核对报告来源和范围，再下载到私人目录。', 'Check the source and scope before saving privately.'],
}
export function nextSteps(goal: Goal) {
  return [...menus[goal]] as Step[]
}
export function checkedSuggestions(result: unknown, goal: Goal): Step[] | null {
  if (!result || typeof result !== 'object' || !('actions' in result) || Object.keys(result).length !== 1)
    return null
  const list: unknown = result.actions
  if (!Array.isArray(list) || list.length < 1 || list.length > 3 || new Set(list).size !== list.length)
    return null
  const options = nextSteps(goal)
  if (!list.every((id): id is Step => typeof id === 'string' && options.includes(id as Step))) return null
  return list.slice()
}
export function matchGoal(text: string): Goal | undefined {
  if (
    /怎么(?:样)?|怎样|应该|哪种|如何|先做什么|下一步|选下一步|建议|推荐|哪一步|怎么选|从哪|规划|帮我选|\b(?:advi[cs]e|recommend\w*|how (?:do|can|should|to)|what (?:next|should)|where (?:do|to)|which (?:one|format|step))\b/i.test(
      text,
    )
  ) {
    if (/保留原始|保留原件|存档|备份|保留原样|preserve|backup|back up|keep.*original/i.test(text))
      return 'preserve_files'
    if (
      /节省空间|省空间|省磁盘|空间不够|磁盘不足|空间小|省硬盘|save (?:disk )?space|less space|low on space/i.test(
        text,
      )
    )
      return 'save_space'
    if (/质量|质控|数据好不好|quality|\bqc\b/i.test(text)) return 'inspect_quality'
    if (/报告|结果|图表|展示|results?|charts?|reports?|present|pdf/i.test(text)) return 'present_results'
    if (
      /先做什么|下一步|哪一步|从哪|新手|拿到数据|刚收到|刚拿到|刚开始|建议|推荐一下|what (?:is )?next|where (?:do|to) (?:i )?(?:start|begin)|what should i do/i.test(
        text,
      )
    )
      return 'first_steps'
  }
  return undefined
}
