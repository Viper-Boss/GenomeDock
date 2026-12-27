// SPDX-License-Identifier: AGPL-3.0-only
import type { FileRecord, ReferenceRecord, WorkflowRecord } from '../../api/types'
import { checkable, sameSource } from '../personal/deliveryReview'
import { actionId } from './action'

export interface QcPlan {
  steps: string[]
  input_bytes: number
  bytes: number
  checkpoint_bytes: number
  available: number | null
  reference_id: string
}

export function qcPayload(file: FileRecord, reference: ReferenceRecord) {
  return {
    template_id: 'genome_qc',
    file_id: file.id,
    reference_id: reference.id,
    target_reference_id: null,
    confirm_realign: false,
    resumable: false,
  }
}

const positive = (n: number) => Number.isSafeInteger(n) && n > 0

export function alignment(file?: FileRecord): file is FileRecord {
  return !!file && checkable(file) && file.byte_size > 0 && ['bam', 'cram'].includes(file.format)
}

export function verified(r?: ReferenceRecord): r is ReferenceRecord {
  return (
    !!r &&
    actionId(r.id) &&
    r.validation_status === 'verified' &&
    positive(r.seq_count) &&
    positive(r.total_length)
  )
}

export function sameInputs(
  file: FileRecord,
  current: FileRecord,
  ref: ReferenceRecord,
  now?: ReferenceRecord,
) {
  return (
    sameSource(file, current) &&
    current.sort_order === 'coordinate' &&
    file.sort_order === current.sort_order &&
    file.reference_id === current.reference_id &&
    verified(now) &&
    ref.id === now.id &&
    ref.name === now.name &&
    ref.fasta_path === now.fasta_path &&
    ref.created_at === now.created_at &&
    ref.total_bytes === now.total_bytes &&
    ref.total_length === now.total_length &&
    ref.seq_count === now.seq_count &&
    ref.fai_path === now.fai_path
  )
}

export function qcPlanStatus(plan: QcPlan, file: FileRecord, reference: ReferenceRecord) {
  if (
    !plan ||
    plan.reference_id !== reference.id ||
    plan.input_bytes !== file.byte_size ||
    plan.checkpoint_bytes !== 0 ||
    !Array.isArray(plan.steps)
  )
    return 'changed'
  const expected = ['quickcheck', 'flagstat', 'stats', 'coverage']
  if (plan.steps.length === 5) expected.splice(1, 0, 'index')
  if (
    plan.steps.length !== expected.length ||
    !expected.every((step, i) => plan.steps[i] === step) ||
    (expected.includes('index') ? !positive(plan.bytes) : plan.bytes !== 0) ||
    (plan.available !== null && (!Number.isSafeInteger(plan.available) || plan.available < 0))
  )
    return 'changed'
  if (plan.bytes > 0 && plan.available === null) return 'unknownSpace'
  if (plan.available !== null && plan.available < plan.bytes) return 'space'
  return ''
}

// A workflow creation returns the DB snapshot taken before the runner starts.
// There is no idempotency token for this API. Only link an unambiguous receipt.
export function qcReceipt(w: WorkflowRecord, file: FileRecord, plan: QcPlan) {
  return (
    actionId(w?.id) &&
    w.template_id === 'genome_qc' &&
    w.input_file_id === file.id &&
    w.state === 'pending' &&
    !w.error_message &&
    !w.output_dir &&
    Array.isArray(w.steps) &&
    w.steps.length === plan.steps.length &&
    plan.steps.every((kind, i) => {
      const step = w.steps[i]
      const ref = ['flagstat', 'stats', 'coverage'].includes(kind) ? plan.reference_id : undefined
      return (
        step?.tool_id === kind &&
        step.workflow_id === w.id &&
        step.step_index === i &&
        step.state === 'pending' &&
        !step.error_message &&
        !step.job_id &&
        step.params?.reference_id === ref &&
        step.params?.target_reference_id == null
      )
    })
  )
}
