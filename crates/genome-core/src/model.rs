// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Viper-Boss and GenomeDock contributors

//! Shared data transfer objects used by storage, services and the API.

use crate::format::FileFormat;
use crate::header::SamHeader;
use crate::reference::{BuildGuess, MatchReport};
use serde::{Deserialize, Serialize};

/// Declares a string-backed enum with `as_str`/`parse` and snake_case serde.
macro_rules! str_enum {
    ($(#[$m:meta])* $name:ident { $($variant:ident = $s:literal),+ $(,)? }) => {
        $(#[$m])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
        pub enum $name { $(#[serde(rename = $s)] $variant),+ }
        impl $name {
            pub fn as_str(self) -> &'static str { match self { $($name::$variant => $s),+ } }
            pub fn parse(s: &str) -> Option<Self> { match s { $($s => Some($name::$variant),)+ _ => None } }
            pub const ALL: &'static [$name] = &[$($name::$variant),+];
        }
        impl std::fmt::Display for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { f.write_str(self.as_str()) }
        }
    };
}

str_enum!(
    /// Job lifecycle (see spec §6).
    JobState {
        Created = "created",
        Validating = "validating",
        WaitingReference = "waiting_reference",
        WaitingSpace = "waiting_space",
        Queued = "queued",
        Running = "running",
        Verifying = "verifying",
        Completed = "completed",
        CancelRequested = "cancel_requested",
        Cancelling = "cancelling",
        Cancelled = "cancelled",
        Failed = "failed",
        Interrupted = "interrupted",
    }
);

impl JobState {
    pub fn is_terminal(self) -> bool {
        matches!(
            self,
            JobState::Completed | JobState::Cancelled | JobState::Failed | JobState::Interrupted
        )
    }

    pub fn is_active(self) -> bool {
        matches!(
            self,
            JobState::Running | JobState::Verifying | JobState::CancelRequested | JobState::Cancelling
        )
    }

    /// Allowed transitions of the state machine.
    #[allow(clippy::match_like_matches_macro)] // a readable transition table
    pub fn can_transition(self, to: JobState) -> bool {
        use JobState::*;
        if self.is_terminal() {
            return false;
        }
        match (self, to) {
            (_, Failed) | (_, Interrupted) => true,
            (Created, Validating) | (Created, Queued) | (Created, CancelRequested) => true,
            (Validating, WaitingReference | WaitingSpace | Queued | CancelRequested) => true,
            (WaitingReference | WaitingSpace, Queued | CancelRequested) => true,
            (Queued, Running | CancelRequested) => true,
            (Running, Verifying | Completed | CancelRequested) => true,
            (Verifying, Completed | CancelRequested) => true,
            (CancelRequested, Cancelling | Cancelled) => true,
            (Cancelling, Cancelled) => true,
            _ => false,
        }
    }
}

str_enum!(
    JobKind {
        Quickcheck = "quickcheck",
        Index = "index",
        Faidx = "faidx",
        CramToBam = "cram_to_bam",
        BamToCram = "bam_to_cram",
        ToFastq = "to_fastq",
        BamToSam = "bam_to_sam",
        SamToBam = "sam_to_bam",
        VcfBgzip = "vcf_bgzip",
        VcfStats = "vcf_stats",
        Realign = "realign",
        PackVerify = "pack_verify",
        InstrumentZip = "instrument_zip",
        ReadsZip = "reads_zip",
        ReadsCram = "reads_cram",
        VcfNormalize = "vcf_normalize",
        VcfLiftover = "vcf_liftover",
        VcfFilter = "vcf_filter",
        Flagstat = "flagstat",
        Stats = "stats",
        Coverage = "coverage",
        Sha256 = "sha256",
        ClinvarUpdate = "clinvar_update",
        ClinvarAnnotate = "clinvar_annotate",
        GencodeUpdate = "gencode_update",
        GeneImport = "gene_import",
        ClinvarImport = "clinvar_import",
        ReferenceImport = "reference_import",
        Extract = "extract",
        ToolRun = "tool_run",
        ToolInstall = "tool_install",
    }
);

impl JobKind {
    pub fn is_pack_task(self) -> bool {
        self.is_archive_job() || self == Self::PackVerify
    }

    pub fn is_archive_job(self) -> bool {
        matches!(self, Self::ReadsZip | Self::ReadsCram | Self::InstrumentZip)
    }

    /// CPU heavy jobs share the CPU concurrency limit (default 1).
    pub fn is_cpu_heavy(self) -> bool {
        matches!(
            self,
            JobKind::ClinvarUpdate
                | JobKind::ClinvarAnnotate
                | JobKind::GencodeUpdate
                | JobKind::GeneImport
                | JobKind::ClinvarImport
                | JobKind::CramToBam
                | JobKind::BamToCram
                | JobKind::ToFastq
                | JobKind::InstrumentZip
                | JobKind::ReadsZip
                | JobKind::ReadsCram
                | JobKind::BamToSam
                | JobKind::SamToBam
                | JobKind::VcfBgzip
                | JobKind::VcfStats
                | JobKind::VcfFilter
                | JobKind::Realign
                | JobKind::VcfNormalize
                | JobKind::VcfLiftover
                | JobKind::Stats
                | JobKind::Coverage
                | JobKind::Extract
                | JobKind::ToolRun
        )
    }

    /// Jobs that write a new user-visible output file.
    pub fn produces_output(self) -> bool {
        matches!(
            self,
            JobKind::ClinvarAnnotate
                | JobKind::CramToBam
                | JobKind::BamToCram
                | JobKind::ToFastq
                | JobKind::InstrumentZip
                | JobKind::ReadsZip
                | JobKind::ReadsCram
                | JobKind::BamToSam
                | JobKind::SamToBam
                | JobKind::VcfBgzip
                | JobKind::VcfFilter
                | JobKind::Realign
                | JobKind::VcfNormalize
                | JobKind::VcfLiftover
                | JobKind::Extract
                | JobKind::ToolRun
        )
    }
}

str_enum!(
    ProgressKind {
        Exact = "exact",
        Estimated = "estimated",
        Unsupported = "unsupported",
    }
);

str_enum!(
    QuickcheckStatus {
        NotRun = "not_run",
        Passed = "passed",
        Failed = "failed",
    }
);

str_enum!(
    ValidationStatus {
        Pending = "pending",
        Validating = "validating",
        Verified = "verified",
        Failed = "failed",
    }
);

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileRecord {
    pub id: String,
    pub display_name: String,
    /// Canonical absolute path. Returned only to the authenticated owner.
    pub path: String,
    pub path_redacted: String,
    pub format: FileFormat,
    pub format_version: Option<String>,
    pub bgzf: bool,
    pub gvcf: bool,
    pub extension_mismatch: bool,
    pub byte_size: u64,
    pub mtime: Option<String>,
    pub sort_order: Option<String>,
    pub header: Option<SamHeader>,
    pub build_guess: Option<BuildGuess>,
    /// e.g. 30.0 when the file name says "30x"; always labelled as declared.
    pub declared_depth: Option<f64>,
    pub declared_depth_source: Option<String>,
    pub computed_depth: Option<f64>,
    pub computed_depth_job_id: Option<String>,
    pub reference_id: Option<String>,
    pub index_path: Option<String>,
    pub quickcheck_status: QuickcheckStatus,
    pub sha256: Option<String>,
    pub stats_json: Option<serde_json::Value>,
    pub created_at: String,
    pub exists: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReferenceRecord {
    pub id: String,
    pub name: String,
    pub release_id: Option<String>,
    pub source_uri: Option<String>,
    pub fasta_path: String,
    pub fai_path: Option<String>,
    pub seq_count: u64,
    pub total_length: u64,
    pub total_bytes: u64,
    pub validation_status: ValidationStatus,
    pub downloaded_at: Option<String>,
    pub created_at: String,
    pub license_url: Option<String>,
    pub linked_files: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileReferenceMatch {
    pub file_id: String,
    pub reference_id: String,
    pub reference_name: String,
    pub report: MatchReport,
    pub checked_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Job {
    pub id: String,
    pub kind: JobKind,
    pub title: String,
    pub input_file_id: Option<String>,
    pub input_redacted: Option<String>,
    pub output_path: Option<String>,
    pub output_redacted: Option<String>,
    pub state: JobState,
    pub stage: Option<String>,
    pub progress_kind: ProgressKind,
    pub progress_value: Option<f64>,
    pub bytes_written: Option<u64>,
    pub created_at: String,
    pub started_at: Option<String>,
    pub finished_at: Option<String>,
    pub error_code: Option<String>,
    pub error_message: Option<String>,
    pub params: serde_json::Value,
    pub tool_versions: serde_json::Value,
    pub command_summary: Option<String>,
    pub result: Option<serde_json::Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JobEvent {
    pub id: i64,
    pub job_id: String,
    pub time: String,
    pub old_state: Option<String>,
    pub new_state: Option<String>,
    pub message_code: String,
    pub detail: Option<serde_json::Value>,
}

/// Parse a declared sequencing depth from a file name such as
/// `WGS_30x_sample.cram` → 30.0. Always stored as *declared*, never as the
/// measured depth.
pub fn declared_depth_from_name(name: &str) -> Option<f64> {
    let lower = name.to_ascii_lowercase();
    let bytes = lower.as_bytes();
    for (i, &b) in bytes.iter().enumerate() {
        if b != b'x' || i == 0 {
            continue;
        }
        // digits (optionally with one '.') immediately before 'x'
        let mut j = i;
        while j > 0 && (bytes[j - 1].is_ascii_digit() || bytes[j - 1] == b'.') {
            j -= 1;
        }
        while j < i && bytes[j] == b'.' {
            j += 1;
        }
        if j == i {
            continue;
        }
        let before_ok = j == 0 || !bytes[j - 1].is_ascii_alphanumeric();
        let after_ok = i + 1 >= bytes.len() || !bytes[i + 1].is_ascii_alphanumeric();
        if before_ok && after_ok {
            if let Ok(v) = lower[j..i].parse::<f64>() {
                if (1.0..=1000.0).contains(&v) {
                    return Some(v);
                }
            }
        }
    }
    None
}

/// Persisted download task (aria2 is the engine; this is our bookkeeping).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DownloadRecord {
    pub id: String,
    pub aria_gid: Option<String>,
    /// "http" | "ftp" | "magnet" | "torrent"
    pub source_kind: String,
    pub name: String,
    /// Full source URI; never sent to the UI (may contain credentials).
    #[serde(skip_serializing, default)]
    pub source_uri: String,
    pub url_redacted: String,
    pub target_dir: String,
    pub target_path: Option<String>,
    /// waiting | active | paused | seeding | complete | verifying | verified |
    /// checksum_failed | error | removed
    pub status: String,
    pub total_bytes: Option<u64>,
    pub completed_bytes: u64,
    pub download_speed: u64,
    pub upload_speed: u64,
    pub connections: u64,
    pub upload_bytes_last_sample: u64,
    pub upload_bytes_lifetime: u64,
    pub checksum_algo: Option<String>,
    pub checksum_expected: Option<String>,
    pub checksum_result: Option<String>,
    pub is_public_resource: bool,
    pub resource_id: Option<String>,
    pub post_action: Option<String>,
    pub quota_paused: bool,
    pub error_message: Option<String>,
    pub created_at: String,
    pub finished_at: Option<String>,
}

impl DownloadRecord {
    pub fn is_bt(&self) -> bool {
        matches!(self.source_kind.as_str(), "magnet" | "torrent")
    }
}

str_enum!(
    /// Multi-step workflow lifecycle.
    WorkflowState {
        Pending = "pending",
        Running = "running",
        Completed = "completed",
        Failed = "failed",
        Cancelled = "cancelled",
    }
);

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkflowStepRecord {
    pub id: i64,
    pub workflow_id: String,
    pub step_index: u32,
    pub tool_id: String,
    pub label: String,
    pub job_id: Option<String>,
    pub state: WorkflowState,
    pub output_file_id: Option<String>,
    pub error_message: Option<String>,
    pub params: serde_json::Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkflowRecord {
    pub id: String,
    pub template_id: String,
    pub title: String,
    pub state: WorkflowState,
    pub input_file_id: Option<String>,
    pub output_dir: Option<String>,
    pub cleanup_intermediates: bool,
    pub created_at: String,
    pub finished_at: Option<String>,
    pub error_message: Option<String>,
    pub steps: Vec<WorkflowStepRecord>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JobReportRecord {
    pub id: String,
    pub job_id: String,
    pub tool_id: String,
    pub title: String,
    pub path: String,
    pub path_redacted: String,
    pub byte_size: u64,
    pub created_at: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn state_machine() {
        assert!(JobState::Queued.can_transition(JobState::Running));
        assert!(JobState::Running.can_transition(JobState::CancelRequested));
        assert!(!JobState::Completed.can_transition(JobState::Running));
        assert!(!JobState::Queued.can_transition(JobState::Completed));
        assert!(JobState::Running.can_transition(JobState::Interrupted));
    }

    #[test]
    fn enums_roundtrip() {
        for k in JobKind::ALL {
            assert_eq!(JobKind::parse(k.as_str()), Some(*k));
        }
        assert_eq!(
            serde_json::to_string(&JobState::WaitingReference).unwrap(),
            "\"waiting_reference\""
        );
    }

    #[test]
    fn declared_depth() {
        assert_eq!(declared_depth_from_name("WGS_30x_sample.cram"), Some(30.0));
        assert_eq!(declared_depth_from_name("sample-30X.bam"), Some(30.0));
        assert_eq!(declared_depth_from_name("s.15.5x.cram"), Some(15.5));
        assert_eq!(declared_depth_from_name("hg19_chrX.bam"), None);
        assert_eq!(declared_depth_from_name("box.cram"), None);
        assert_eq!(declared_depth_from_name("sample.cram"), None);
    }
}
