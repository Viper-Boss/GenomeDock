// SPDX-License-Identifier: AGPL-3.0-only
import type { FileRecord } from '../../api/types'
import { digestState } from './delivery'
import type { ManifestDecision } from './deliveryManifest'

export interface DeliveryRow {
  file: FileRecord
  number: number
  duplicate?: string
  expected: string
  decision: ManifestDecision
  status: ReturnType<typeof digestState> | 'blocked'
}

export function checkable(file: FileRecord) {
  return (
    file.exists === true &&
    /^[a-zA-Z0-9][a-zA-Z0-9_-]{0,127}$/.test(file.id) &&
    !(file.id in Object.prototype) &&
    Number.isSafeInteger(file.byte_size) &&
    file.byte_size >= 0
  )
}

// The service refreshes sha256 on success. A cached digest must neither prove
// a match nor invalidate the job that just computed it.
export function sameSource(original: FileRecord, now: FileRecord | undefined) {
  return (
    !!now &&
    checkable(now) &&
    now.id === original.id &&
    now.path === original.path &&
    now.display_name === original.display_name &&
    now.format === original.format &&
    now.byte_size === original.byte_size &&
    now.mtime === original.mtime &&
    now.created_at === original.created_at
  )
}

type Translate = (zh: string, en: string) => string
export function manifestReasons(l: Translate) {
  return {
    matched: l('来自清单', 'From list'),
    manual_match: l('与手填值相同，保留手填值', 'Matches your manual entry, kept as entered'),
    manual_conflict: l('与手填值冲突，请核对两份来源', 'Conflicts with manual entry. Check both sources.'),
    invalid: l('格式或校验值无效', 'Invalid format or checksum'),
    unsafe: l('含路径、特殊字符或首尾空格', 'Path, special characters or outer spaces'),
    duplicate: l('文件名重复，请只保留一行', 'Duplicate filename. Keep a single line.'),
    conflict: l('同名文件的校验值冲突', 'Conflicting checksums for one name'),
    ambiguous: l('选中了多份同名文件，请分开核对', 'Same name selected more than once. Check separately.'),
    unselected: l('没有选中同名文件', 'No selected file with this name'),
    unavailable: l('文件不可用，请重新检查', 'File unavailable. Check your selection again.'),
    missing: l('清单中未找到该文件', 'Not listed in the manifest'),
  }
}
