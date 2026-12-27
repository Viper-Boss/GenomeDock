// SPDX-License-Identifier: AGPL-3.0-only
// Keep only an allowlisted reason. Raw API messages, proxy responses and paths
// must never reach the notebook, including on failed saves.
const messages = {
  access: ['档案访问受限，请检查登录状态与授权。', 'Profile access denied. Check your session and consent.'],
  source: [
    '本地数据不可用，请核对文件、索引和目录权限。',
    'Check local files, indexes and directory access.',
  ],
  conflict: [
    '数据已变化、代号或文件已绑定，或服务繁忙。请核对后重试。',
    'Data changed, the alias or file is in use, or the service is busy. Check and retry.',
  ],
  reference: [
    '参考核验失败，请核对序列长度、MD5 和参考版本。',
    'Reference check failed. Check sequence lengths, MD5 and assembly.',
  ],
  engine: [
    '读取工具不可用，请检查 samtools 和 bcftools。',
    'Reader unavailable. Check samtools and bcftools.',
  ],
  invalid: [
    '请核对输入、单样本 VCF 和索引。每份档案最多 500 条笔记。',
    'Check the input, single-sample VCF and index. A profile holds up to 500 notes.',
  ],
  local: [
    '操作未能确认，请检查本地服务后重试。',
    'Operation not confirmed. Check the local service and retry.',
  ],
  sequence: ['该序列未通过 VCF 与参考的一致性检查。', 'Sequence unavailable for this VCF and reference.'],
}
export type ProfileError = keyof typeof messages

export function profileError(error: unknown): ProfileError {
  const { status, body } = (error ?? {}) as { status?: number; body?: { code?: string } }
  const code = body?.code
  if (status === 401 || code === 'UNAUTHORIZED' || code === 'FORBIDDEN') return 'access'
  if (code === 'PATH_FORBIDDEN') return 'source'
  if (status === 403) return 'access'
  if (code === 'REFERENCE_MISMATCH' || code === 'REFERENCE_MISSING') return 'reference'
  if (code === 'ENGINE_NOT_FOUND' || code === 'ENGINE_FAILED') return 'engine'
  if (status === 404) return 'source'
  if (status === 409) return 'conflict'
  if (status === 422 || code === 'INVALID_INPUT') return 'invalid'
  return 'local'
}

export function profileMessage(reason: ProfileError | undefined, locale: string) {
  return reason ? messages[reason][locale === 'en' ? 1 : 0] : ''
}
