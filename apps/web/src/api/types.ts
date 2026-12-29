// SPDX-License-Identifier: AGPL-3.0-only
// Types mirroring the Rust DTOs (genome-core::model etc).

export interface ApiErrorBody {
  code: string
  message_zh: string
  message_en: string
  retryable: boolean
  job_id?: string
  detail?: string
}

export interface SequenceLine { name: string; length: number; md5: string | null; uri: string | null; assembly: string | null }
export interface ReadGroup { id: string; sample: string | null; platform: string | null; library: string | null; center: string | null }
export interface ProgramLine { id: string; name: string | null; version: string | null; command_line: string | null }
export interface SamHeader {
  version: string | null
  sort_order: string | null
  sequences: SequenceLine[]
  read_groups: ReadGroup[]
  programs: ProgramLine[]
  comment_count: number
}
export interface BuildGuess { build: string; naming: string | null; components: string[] }

export interface FileRecord {
  id: string
  display_name: string
  path: string
  path_redacted: string
  format: string
  format_version: string | null
  bgzf: boolean
  gvcf: boolean
  extension_mismatch: boolean
  byte_size: number
  mtime: string | null
  sort_order: string | null
  header: SamHeader | null
  build_guess: BuildGuess | null
  declared_depth: number | null
  declared_depth_source: string | null
  computed_depth: number | null
  computed_depth_job_id: string | null
  reference_id: string | null
  index_path: string | null
  quickcheck_status: 'not_run' | 'passed' | 'failed'
  sha256: string | null
  stats_json: Record<string, any> | null
  created_at: string
  exists: boolean
}

export interface ContigMatchRow {
  name: string; length: number; md5: string | null
  reference_name: string | null; reference_length: number | null; reference_md5: string | null
  kind: 'md5' | 'name_length' | 'missing' | 'conflict'
}
export interface MatchReport {
  status: 'exact' | 'partial' | 'mismatch' | 'unknown'
  md5_verified: boolean
  total: number; matched_md5: number; matched_name_length: number; missing: number; conflicts: number
  rows: ContigMatchRow[]
}
export interface FileReferenceMatch { file_id: string; reference_id: string; reference_name: string; report: MatchReport; checked_at: string }

export interface Resource {
  id: string; name: string; build: string; naming: string; components: string[]
  provider: string; release: string; recommended: boolean
  description_zh: string; description_en: string; homepage: string
  license_zh: string; license_en: string; url: string; compression: string
  checksum: { algo: string; source_url: string | null; value: string | null } | null
  bt: { info_hash: string; torrent_file: string } | null
}
export interface CatalogEntry extends Resource {
  file_name: string
  remote_size: number | null
  remote_error: string | null
  has_torrent: boolean
  local_reference_id: string | null
  local_status: ValidationStatus | null
  download_id: string | null
}

export interface VersionEvidence {
  release: string; source: string; exact: boolean; matched: number; total: number; conflicts: number; unknown: number
}
export interface FileDetail {
  checksum_conflict?: boolean
  versions?: VersionEvidence[]
  file: FileRecord
  matches: FileReferenceMatch[]
  candidates: Resource[]
  index_candidates: string[]
  volume_total: number | null
  volume_available: number | null
}

export type ValidationStatus = 'pending' | 'validating' | 'verified' | 'failed'
export interface ReferenceRecord {
  id: string; name: string; release_id: string | null; source_uri: string | null
  fasta_path: string; fai_path: string | null; seq_count: number; total_length: number; total_bytes: number
  validation_status: ValidationStatus; downloaded_at: string | null; created_at: string
  license_url: string | null; linked_files: number
}

export type JobState =
  | 'created' | 'validating' | 'waiting_reference' | 'waiting_space' | 'queued' | 'running' | 'verifying'
  | 'completed' | 'cancel_requested' | 'cancelling' | 'cancelled' | 'failed' | 'interrupted'
export type JobKind =
  | 'quickcheck' | 'index' | 'faidx' | 'cram_to_bam' | 'bam_to_cram' | 'to_fastq' | 'bam_to_sam' | 'sam_to_bam'
  | 'pack_verify' | 'instrument_zip' | 'reads_zip' | 'reads_cram' | 'realign' | 'vcf_normalize' | 'vcf_liftover' | 'vcf_stats' | 'vcf_filter' | 'vcf_bgzip' | 'flagstat' | 'stats' | 'coverage' | 'sha256' | 'clinvar_update' | 'clinvar_annotate' | 'gencode_update' | 'gene_import' | 'clinvar_import' | 'reference_import' | 'extract' | 'tool_run' | 'tool_install'
export interface Job {
  id: string; kind: JobKind; title: string
  input_file_id: string | null; input_redacted: string | null
  output_path: string | null; output_redacted: string | null
  state: JobState; stage: string | null
  progress_kind: 'exact' | 'estimated' | 'unsupported'; progress_value: number | null; bytes_written: number | null
  created_at: string; started_at: string | null; finished_at: string | null
  error_code: string | null; error_message: string | null
  params: any; tool_versions: any; command_summary: string | null; result: any
}
export interface JobEvent { id: number; job_id: string; time: string; old_state: string | null; new_state: string | null; message_code: string; detail: any }

export interface DownloadRecord {
  id: string; aria_gid: string | null; source_kind: string; name: string; url_redacted: string
  target_dir: string; target_path: string | null; status: string
  total_bytes: number | null; completed_bytes: number; download_speed: number; upload_speed: number; connections: number
  upload_bytes_last_sample: number; upload_bytes_lifetime: number
  checksum_algo: string | null; checksum_expected: string | null; checksum_result: string | null
  is_public_resource: boolean; resource_id: string | null; post_action: string | null
  quota_paused: boolean; error_message: string | null; created_at: string; finished_at: string | null
}
export interface QuotaStatus {
  local_date: string; timezone: string; used_bytes: number; quota_bytes: number | null
  remaining_bytes: number | null; reached: boolean; next_reset: string; percent: number | null
  bt_blocked?: boolean; effective_upload_bps?: number
}
export interface SpeedPoint { time: string; download_bps: number; upload_bps: number }
export interface DownloadsView {
  items: DownloadRecord[]; download_bps: number; upload_bps: number; active: number
  quota: QuotaStatus; engine: { running: boolean; dht_enabled?: boolean; version: string | null; error: string | null }
  speed_history: SpeedPoint[]
}

export interface ProcSample { job_id: string; pid: number; name: string; cpu_percent: number; memory_bytes: number; read_bps: number; write_bps: number }
export interface MonitorSample {
  time: string; cpu_percent: number; cpu_count: number; memory_used: number; memory_total: number
  disk_read_bps: number; disk_write_bps: number; processes: ProcSample[]; active_jobs: number
}

export interface EngineInfo { name: string; source: string; version: string | null; detail: string | null; ok: boolean; error: string | null }
export interface EngineSet { minimap2?: EngineInfo; bcftools: EngineInfo; samtools: EngineInfo; bgzip: EngineInfo; tabix: EngineInfo; aria2c: EngineInfo }
export interface About {
  name: string; version: string; license: string; copyright: string; source_url: string
  mode: 'desktop' | 'server'; platform: string; engines: EngineSet; schema_version: number
}

export interface UsageCounts { day: number | null; month: number | null; quarter: number | null }
export interface UsageStatus {
  offline: boolean; decided: boolean
  address: string; public_key: string; enabled: boolean | null
  last_signed_at: string | null; next_sign_at: string | null; last_error: string | null
  counts: UsageCounts | null; counts_updated_at: string | null; counts_error: string | null
  topics: { key: string; topic: string; expiry_days: number; duration_blocks: number }[]
  interval_hours: number
  pending_since: string | null; chain_height: number | null; own_expires_at: number | null
  rpc_node: string | null; custom_nodes: string[]; discovered_nodes: number
  nodes_updated_at: string | null; nodes_from_env: boolean
}

export interface Dashboard {
  file_count: number; verified_references: number; completed_jobs: number; active_jobs: number
  managed_bytes: number; registered_bytes: number; volume_total: number | null; volume_available: number | null
  recent_files: FileRecord[]; recent_jobs: Job[]; references: ReferenceRecord[]
  download_bps: number; upload_today: number; active_downloads: number
}

export interface DirEntry { name: string; path: string; is_dir: boolean; size: number | null; format_hint: string | null }
export interface DirListing { path: string | null; parent: string | null; entries: DirEntry[]; truncated: boolean }

export interface DownloadSettings {
  max_concurrent: number; max_download_speed: number; max_upload_speed: number
  daily_upload_quota: number | null; auto_resume_next_day: boolean; seed_ratio: number; seed_time_minutes: number
  enable_dht: boolean; bt_listen_ports: string; prefer_bt: boolean
}
export interface GeneralSettings { language: 'zh-CN' | 'en'; theme: 'light' | 'dark' | 'system' }
export interface PerformanceSettings { cpu_jobs: number; io_jobs: number; threads: number }
export interface StorageSettings { output_dir: string; temp_dir: string; public_dir: string; low_water_bytes: number }

export interface VcfOptions { region: string; variant_id: string; variant_type: 'all' | 'snps' | 'indels'; pass_only: boolean; min_qual: number | null }
export interface VcfRow { chromosome: string; position: number; id: string; reference: string; alternate: string; qual: number | null; filter: string; info_depth: number | null }
export interface VcfQueryResult { rows: VcfRow[]; has_more: boolean; limit: number; indexed: boolean; tool_version: string | null }
export interface VcfSummary { counts: Record<string, number>; transitions: number | null; transversions: number | null; ti_tv: number | null }

export type ToolTier = 'native' | 'jvm' | 'python_uv' | 'container_or_wsl'
export type ParamKind = 'boolean' | 'integer' | 'number' | 'string' | 'select'
export interface SelectOption { value: string; label_zh: string; label_en: string }
export interface ParamSpec {
  key: string
  label_zh: string
  label_en: string
  description_zh: string | null
  description_en: string | null
  kind: ParamKind
  required: boolean
  default: any
  min: number | null
  max: number | null
  options: SelectOption[]
  placeholder: string | null
}
export interface SecondInputSpec { label_zh: string; label_en: string; formats: string[]; required: boolean }
export interface ToolDescriptor {
  id: string
  package_id: string
  name: string
  tier: ToolTier
  category: string
  description_zh: string
  description_en: string
  input_formats: string[]
  second_input: SecondInputSpec | null
  output_summary_zh: string
  output_summary_en: string
  produces_html_report: boolean
  cost: string
  params: ParamSpec[]
}
export interface ToolPackage {
  id: string
  name: string
  kind: string
  tier: ToolTier
  version: string
  license: string
  homepage: string
  description_zh: string
  description_en: string
  requires_runtime: string | null
  docker_image: string | null
  binary_name: string
  jar_name: string | null
}
export interface BackendStatus {
  native: boolean
  jvm: EngineInfo | null
  recommended_jvm_heap_mb: number
  python_uv: EngineInfo | null
  wsl: { available: boolean; detail: string | null }
  docker: EngineInfo | null
}
export interface RuntimeItem {
  package: ToolPackage
  available_for_platform: boolean
  size_mb: number | null
  engine: EngineInfo | null
  managed_installed: boolean
}
export interface ToolCatalogItem {
  descriptor: ToolDescriptor
  package: ToolPackage
  available_for_platform: boolean
  size_mb: number | null
  engine: EngineInfo | null
  managed_installed: boolean
  runtime_ready: boolean
}
export interface ToolCatalogView {
  platform: string
  managed_dir: string
  backends: BackendStatus
  runtimes: RuntimeItem[]
  tools: ToolCatalogItem[]
}
export interface WorkflowTemplateStep { tool_id: string; label_zh: string; label_en: string; default_params: any }
export interface WorkflowTemplate {
  id: string
  name_zh: string
  name_en: string
  description_zh: string
  description_en: string
  input_formats: string[]
  steps: WorkflowTemplateStep[]
}
export type WorkflowState = 'pending' | 'running' | 'completed' | 'failed' | 'cancelled'
export interface WorkflowStepRecord {
  id: number
  workflow_id: string
  step_index: number
  tool_id: string
  label: string
  job_id: string | null
  state: WorkflowState
  output_file_id: string | null
  error_message: string | null
  params: any
}
export interface WorkflowRecord {
  id: string
  template_id: string
  title: string
  state: WorkflowState
  input_file_id: string | null
  output_dir: string | null
  cleanup_intermediates: boolean
  created_at: string
  finished_at: string | null
  error_message: string | null
  steps: WorkflowStepRecord[]
}
export interface JobReportRecord {
  id: string
  job_id: string
  tool_id: string
  title: string
  path_redacted: string
  byte_size: number
  created_at: string
}
