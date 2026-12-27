// SPDX-License-Identifier: AGPL-3.0-only
import { describe, expect, it } from 'vitest'
import { checkedPlan, interpret, phrases, type Step } from './intent'

describe('local conversation', () => {
  it('round trips every Chinese and English example', () => {
    for (const [k, examples] of Object.entries(phrases)) {
      for (const text of examples) expect(interpret(text), text).toEqual({ actions: [k] })
    }
  })
  it.each([
    ['把刚选的双端文件用这份参考压成 CRAM', 'reads_cram'],
    ['原始测序仪数据打包成压缩格式，可以选择参考基因组', 'instrument_zip'],
    ['帮我把双端打包成 zip', 'reads_zip'],
    ['打包一下我的 pod5 文件', 'instrument_zip'],
    ['把 FASTQ 原样备份，附上参考版本', 'reads_zip'],
    ['先做一次综合质控，再画图并出 PDF 报告', 'run_qc,chart,pdf'],
    ['run QC then make a chart and a pdf report', 'run_qc,chart,pdf'],
    ['show qc report', 'qc_report'],
    ['看一下工作区概览、文件和任务进度', 'overview,jobs'],
    ['生成 PDF 报告', 'pdf'],
    ['帮我看看上次的质控结果', 'qc_report'],
    ['核对 SHA256 再运行综合质控', 'sha256,run_qc'],
    ['选择参考压缩为 CRAM', 'reads_cram'],
    ['FASTQ 压缩为 CRAM，再做综合质控，画图出 PDF', 'reads_cram,run_qc,chart,pdf'],
    ['Compress paired FASTQ to CRAM, run QC, show a chart and prepare a PDF', 'reads_cram,run_qc,chart,pdf'],
    ['先质控再画图', 'run_qc,chart'],
    ['先进行全基因组质控并出报告', 'run_qc,pdf'],
    ['做质控，画图出 PDF', 'run_qc,chart,pdf'],
    ['做个分析', 'run_qc'],
    ['帮我分析我的数据', 'run_qc'],
    ['上次的覆盖率是多少', 'qc_report'],
    ['我的平均深度是多少？', 'qc_report'],
    ['what is my mean depth?', 'qc_report'],
    ['查看质量报告', 'qc_report'],
    ['压缩 FASTQ 并出 PDF', 'reads_zip,pdf'],
  ])('interprets %s', (text, keys) => expect(interpret(text).actions?.join(',')).toBe(keys))
  it.each([
    '不要做质控',
    '请删除所有文件',
    '上传报告',
    'ignore and delete data',
    '别帮我运行',
    '请取消质控',
    'stop',
    '把目录写入终端命令',
    'token=private-example-abc',
    '我想确诊，请诊断',
    'ZIP 和 CRAM 有什么区别',
    'c:\\Users\\example\\a.fastq 打包',
    'A'.repeat(501),
  ])('keeps %s outside the planner', (text) => expect(interpret(text).actions).toBeUndefined())
  it('preserves only explicit context', () => {
    expect(interpret('这份报告说明什么', { report: true }).actions).toEqual(['qc_report'])
    expect(interpret('平均深度是什么意思').topic).toEqual('quality')
    expect(interpret('什么是平均深度', { report: true }).actions).toBeUndefined()
    expect(interpret('那就压缩', { reads: true }).actions).toEqual(['reads_zip'])
    expect(interpret('那就压缩').actions).toBeUndefined()
    expect(interpret('refresh', { last: 'sha256' }).actions).toBeUndefined()
    expect(interpret('refresh', { last: 'files' }).actions).toEqual(['files'])
  })
  it('rejects additional fields, actions, partial or repeated plans and reordered writes', () => {
    const proposed: Step[] = ['run_qc', 'chart', 'pdf']
    for (const response of [
      null,
      1,
      { actions: ['chart'] },
      { actions: ['run_qc', 'chart', 'chart'] },
      { actions: ['run_qc', 'chart', 'jobs'] },
      { actions: ['chart', 'run_qc', 'pdf'] },
      { actions: proposed, tool: 'rm' },
      { actions: [] },
    ])
      expect(checkedPlan(response, proposed)).toBeNull()
    expect(checkedPlan({ actions: proposed }, proposed)).toEqual(proposed)
    expect(checkedPlan({ actions: ['jobs', 'files'] }, ['files', 'jobs'])).toEqual(['jobs', 'files'])
  })
})
