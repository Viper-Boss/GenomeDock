// SPDX-License-Identifier: AGPL-3.0-only
import { type Step, type Topic } from './intent'

export const replies: Record<Topic, { text: [string, string]; examples?: Step[] }> = {
  welcome: {
    text: [
      '你好。可以先看看工作区，也可以直接告诉我想处理什么。',
      'Hi. Start with an overview or tell me what you want to do.',
    ],
    examples: ['overview', 'run_qc', 'instrument_zip'],
  },
  scope: {
    text: [
      '我能查看本地工作区、核对文件、归档测序数据、做综合质控，或把同一次质控画成图、整理成 PDF。可以连续说几个步骤。我会先让你确认要读写的文件。',
      'I can inspect this workspace, check files, pack reads, run QC and prepare charts or PDFs. Ask for several steps together. You confirm the input before a job starts.',
    ],
    examples: [
      'files',
      'quickcheck',
      'sha256',
      'run_qc',
      'instrument_zip',
      'reads_zip',
      'reads_cram',
      'qc_report',
      'chart',
      'pdf',
      'jobs',
    ],
  },
  formats: {
    text: [
      '想保留原始字节，选 ZIP。仪器目录会先扫描七类受支持的文件，其他配置需要另存。已有短读段 FASTQ 时，可选经验证的参考生成 CRAM 和索引。读段顺序和头部可能变化，请保留原件和参考。',
      'Choose ZIP to preserve original bytes. The instrument scan includes seven file types, so keep other run files separately. For short FASTQ reads, a verified reference enables CRAM and an index. Keep the inputs and reference because read order and headers may change.',
    ],
    examples: ['instrument_zip', 'reads_zip', 'reads_cram'],
  },
  quality: {
    text: [
      '覆盖告诉你在报告范围内有多少位置读到了数据，深度描述每个位置读到了多少次。平均值可能掩盖局部空白。可在图表里切换查看各序列与深度分布。缺失的指标会标明，不能据此推断健康状况。',
      'Coverage describes the positions observed in the reported region. Depth counts reads at a position. Averages can hide gaps. Inspect the depth distribution and individual sequences. Missing measurements cannot establish health status.',
    ],
    examples: ['qc_report', 'chart', 'run_qc'],
  },
  setup: {
    text: [
      '点击下方的「设置自己的 API」，选择供应商或自填兼容服务地址和模型，把密钥填进专用密码框。请勿粘贴到对话中。完全离线模式会停用所有模型接口，本地指令仍可用。',
      'Choose Set up API below, then select a provider or enter a compatible endpoint and model. Enter the key in the password field only. Local commands still work when full offline mode blocks all model APIs.',
    ],
  },
  privacy: {
    text: [
      '默认由本地规则解析。选用 API 时，我会先列出准备发送的操作标签。对话原文、文件、路径、参考和结果留在工作区。返回手动模式会清除本次对话与临时密钥，已提交的任务保留在任务中心。',
      'Local rules are the default. With a model, you preview the operation labels before sending them. Prompts, files, paths, references and results stay here. Returning clears this chat and temporary key. Submitted jobs remain in the job center.',
    ],
    examples: ['overview', 'jobs'],
  },
  unsafe: {
    text: [
      '我不会删除或覆盖原件、外发数据或执行任意命令，也不能据此诊断或判断亲缘关系。可查看本地记录或另存备份。',
      'I cannot delete or overwrite originals, send your data out, run arbitrary commands, diagnose conditions or establish family relationships. I can inspect local records or help with backups.',
    ],
    examples: ['files', 'jobs', 'reads_zip'],
  },
  negative: {
    text: [
      '收到，这条消息不会启动操作。需要中止正在运行的任务时，请在对应的进度卡中确认取消。',
      'No action started from this message. To stop a running job, confirm cancellation in its progress card.',
    ],
    examples: ['jobs'],
  },
  unclear: {
    text: [
      '还不确定你想处理哪个步骤。可以说“列出文件”“做质控后画图”，或者从下面选一个。',
      'I’m not sure which operation you want. Try “list files”, “run QC and plot it”, or choose a task below.',
    ],
    examples: ['overview', 'files', 'run_qc', 'reads_cram', 'pdf', 'jobs'],
  },
  missingOutput: {
    text: [
      '没有拿到可复核的 CRAM 文件编号，已停止后续操作。请先到任务中心核实输出。',
      'The CRAM output could not be verified. Check the output in the job center before continuing.',
    ],
    examples: ['jobs', 'files'],
  },
  conflict: {
    text: [
      'ZIP 保留原始字节。CRAM 用指定的参考比对和压缩短读段。请先选这次要做哪一种。',
      'ZIP preserves the source bytes. CRAM aligns and compresses short reads with a reference. Which output would you like first?',
    ],
    examples: ['reads_zip', 'reads_cram'],
  },
  secret: {
    text: [
      '这段内容看起来含有密钥，我没有把它加入对话。连接模型请使用配置里的临时密钥框。',
      'That entry may contain a secret and was kept out of the conversation. Use the temporary credential field in model settings.',
    ],
  },
  cancel: {
    text: [
      '只在要停止的进度卡上点“取消任务”并再次确认。若任务来自其他页面，请返回手动模式并到任务中心核对。',
      'Choose Cancel on the relevant progress card and confirm. For older jobs, use the job center in manual mode.',
    ],
    examples: ['jobs'],
  },
  cost: {
    text: [
      '选择源文件和目标后可以检查可用空间。已有 gzip 的文件用 ZIP 打包可能略大。综合质控会多次读取比对文件。模型按服务商规则计费，本地指令无需 API。',
      'Select inputs and a destination to check space. A ZIP of gzip files may be slightly larger. QC scans the alignment repeatedly. Model fees depend on the provider. Local commands need no API.',
    ],
    examples: ['overview', 'reads_zip', 'run_qc'],
  },
  hash: {
    text: [
      'SHA-256 是文件字节的校验值。计算完成后要和可信来源提供的值核对，才知道这份文件是否一致。结构快检不能替代它。',
      'SHA-256 is a digest of the file bytes. Compare it with a trusted delivery digest to check the copy. A structural quickcheck alone cannot do that.',
    ],
    examples: ['sha256', 'quickcheck'],
  },
  reference: {
    text: [
      'CRAM 需要准确的参考序列。请选择已验证的 FASTA，存档时连同原件单独保管。ZIP 可选记参考指纹，包里不含参考本体。要导入新参考，先回手动模式打开参考基因组。',
      'CRAM needs the correct reference sequence. Select a verified FASTA and retain it separately with the originals. ZIP can record a fingerprint but omits the FASTA itself. Use References in manual mode to import a new one.',
    ],
    examples: ['reads_cram', 'reads_zip'],
  },
  limits: {
    text: [
      '请用操作名称提问，在本机选择框里指明文件和参考。无需粘贴路径、片段或变异记录。',
      'Ask for the operation, then select files and references here. Leave out paths, sequences and variant records.',
    ],
    examples: ['files', 'run_qc', 'reads_cram'],
  },
  long: {
    text: [
      '一次可处理六个步骤，消息限 500 个字符。请拆成两条短指令。',
      'Use up to six steps and 500 characters in one message. Please split the request.',
    ],
  },
}
