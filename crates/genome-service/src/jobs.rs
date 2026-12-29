// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Viper-Boss and GenomeDock contributors

//! Job orchestration: validation, queueing, execution with the fixed
//! Samtools templates, progress estimation, atomic outputs, cancellation
//! and restart recovery.
//!
//! Output safety rules:
//! * source files are only ever read;
//! * outputs are written as `.<name>.<job>.part` in the destination
//!   directory and renamed (no-clobber) only after the tool exited 0 and the
//!   result passed `samtools quickcheck`;
//! * on failure or cancellation only this job's `.part` files are removed.

pub(crate) mod checkpoint;
mod delivery;
mod integrity;
mod reference_import;
use crate::events::Event;
use crate::settings::{PerformanceSettings, StorageSettings, KEY_PERFORMANCE, KEY_STORAGE};
pub use crate::transform::reads::space::{archive_space, Request as ArchiveSpaceRequest, Snapshot as ArchiveSpace};
use crate::transform::reads::{folder, verify};
use crate::App;
pub use checkpoint::discard;
use genome_core::format::FileFormat;
use genome_core::model::{FileRecord, Job, JobKind, JobState, ProgressKind, ValidationStatus};
use genome_core::paths::{part_path, redact_path};
use genome_core::{AppError, AppResult, ErrorCode};
use genome_storage::jobs::{self as store, NewJob};
use genome_tools::runner::pipeline_summary;
use genome_tools::samtools::{needs_csi, parse_coverage, parse_stats_sn, FastqOutputs};
use genome_tools::{RunError, RunOutput, ToolCommand};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::Notify;
use tokio_util::sync::CancellationToken;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InstrumentSelection {
    // Only storage::jobs::input_path retains this path. It must not appear
    // in a response, a live event, the archive or a diagnostic payload.
    #[serde(skip_serializing, default)]
    pub directory: String,
    pub fingerprint: String,
    pub confirmed: bool,
}

pub async fn preview_instrument(app: &App, directory: String) -> AppResult<Value> {
    Ok(json!(folder::preview(app, PathBuf::from(directory)).await?))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PackVerification {
    pub source_job_id: String,
    #[serde(skip_serializing, default)]
    pub copy_path: Option<String>,
}

/// Verify extracted payloads against a previous ZIP job, or against an
/// explicit receipt bound to a successful portable check on this machine.
/// The folder stays in input_path. The receipt stays in the retry request.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RecoveredVerification {
    pub source_job_id: String,
    #[serde(skip_serializing, default)]
    pub directory: String,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "verify::receipt::parse"
    )]
    pub receipt: Option<Value>,
}

/// A manually selected file and expected byte digests. The path lives
/// only in input_path. The digests stay in the private retry request.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PortableVerification {
    #[serde(skip_serializing, default)]
    pub path: String,
    pub sha256: String,
    pub index_sha256: Option<String>,
    pub reference_sha256: Option<String>,
}

fn public_error(job: &mut Job) {
    // Never return engine output, free text or an arbitrary legacy code.
    job.error_message = job.error_code.as_mut().map(|code| {
        let known = [
            ErrorCode::DiskSpaceLow,
            ErrorCode::PathForbidden,
            ErrorCode::FormatUnsupported,
            ErrorCode::EngineNotFound,
            ErrorCode::EngineFailed,
            ErrorCode::ChecksumFailed,
            ErrorCode::JobInterrupted,
            ErrorCode::OutputExists,
            ErrorCode::NotFound,
            ErrorCode::InvalidInput,
            ErrorCode::Conflict,
            ErrorCode::InUse,
        ]
        .into_iter()
        .find(|known| known.as_str() == code)
        .unwrap_or(ErrorCode::Internal);
        *code = known.as_str().to_owned();
        let error = AppError::new(known);
        format!("{} / {}", error.message_zh, error.message_en)
    });
}

/// Job snapshots are shared by the dashboard, job list and SSE.
/// The retry record stays in the database. Fetch locations on demand.
pub fn public_job(job: &mut Job) {
    if integrity::applies(job.kind) {
        if let Some(params) = job.params.as_object_mut() {
            params.remove("source_version");
        }
    }
    if matches!(job.kind, JobKind::Sha256 | JobKind::Quickcheck) {
        delivery::public_check(job);
        return;
    }
    if job.kind == JobKind::ReferenceImport {
        // Neither basename redaction nor stripping the top-level source path
        // is enough: old jobs include names in titles, requests and results.
        job.title = "导入参考基因组 / Import reference".into();
        job.input_file_id = None;
        job.input_redacted = None;
        job.output_path = None;
        job.output_redacted = None;
        job.command_summary = None;
        job.tool_versions = Value::Null;
        let id = job.params["reference_id"].as_str().filter(|s| {
            (1..=128).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        });
        job.params = json!({ "reference_id": id });
        job.stage = job.stage.take().filter(|stage| {
            matches!(
                stage.as_str(),
                "decompressing" | "verifying_checksum" | "faidx" | "computing_md5" | "publishing" | "done"
            )
        });
        job.result = job.result.take().map(|r| {
            let checksum = &r["checksum"];
            let verified = match checksum["algo"].as_str() {
                Some(algo @ ("md5" | "sha256")) if checksum["verified"] == true => {
                    json!({"algo": algo, "verified": true})
                }
                _ => Value::Null,
            };
            json!({
                "sequences": r["sequences"].as_u64(),
                "total_length": r["total_length"].as_u64(),
                "checksum": verified
            })
        });
        public_error(job);
        return;
    }
    if job.kind.is_pack_task() {
        job.output_path = None;
        job.input_redacted = None;
        job.output_redacted = None;
        job.command_summary = None;
        if job.kind == JobKind::PackVerify && job.params["recovered"] == true {
            let from_receipt = job.params["from_receipt"] == true;
            job.params = json!({
                "recovered": true, "source_job_id": job.params["source_job_id"],
                "source_kind": job.params["source_kind"],
            });
            if from_receipt {
                job.params["from_receipt"] = json!(true);
            }
            return;
        }
        if job.kind == JobKind::PackVerify && job.params["portable"] == true {
            job.params = json!({"portable": true});
            return;
        }
        if let Some(map) = job.params.as_object_mut() {
            map.retain(|key, _| {
                matches!(
                    key.as_str(),
                    "source_job_id"
                        | "copy"
                        | "threads"
                        | "create_index"
                        | "quickcheck_after"
                        | "estimated_output_bytes"
                        | "file_id"
                        | "second_file_id"
                        | "reference_id"
                        | "target_reference_id"
                )
            });
        }
    }
}

pub async fn archive_path(app: &App, id: &str) -> AppResult<String> {
    verify::archive_path(app, id).await
}

pub async fn archive_inspection(app: &App, id: &str) -> AppResult<Value> {
    crate::transform::reads::review::inspect(app, id).await
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct CreateJobRequest {
    pub kind: JobKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub instrument: Option<InstrumentSelection>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub verification: Option<PackVerification>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub portable: Option<PortableVerification>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub recovered: Option<RecoveredVerification>,
    pub file_id: Option<String>,
    pub reference_id: Option<String>,
    pub output_dir: Option<String>,
    pub output_name: Option<String>,
    pub threads: Option<u32>,
    pub clinvar_assembly: Option<String>,
    pub clinvar_sha256: Option<String>,
    pub gene_import: Option<crate::genes::Import>,
    pub clinvar_path: Option<String>,
    pub clinvar_checksum: Option<String>,
    pub resumable: bool,
    #[serde(skip_deserializing)]
    pub checkpoint_id: Option<String>,
    pub create_index: Option<bool>,
    pub quickcheck_after: Option<bool>,
    pub csi: Option<bool>,
    pub client_request_id: Option<String>,
    pub target_reference_id: Option<String>,
    pub chain_id: Option<String>,
    pub chain_path: Option<String>,
    pub split_alt: bool,
    pub atomize: bool,
    pub vcf_options: Option<genome_tools::bcftools::VcfOptions>,
    /// Internal: plugin tool / package id for `ToolRun` and `ToolInstall`.
    pub tool_id: Option<String>,
    /// Optional R2 for raw read jobs, or the second input for a plugin.
    pub second_file_id: Option<String>,
    /// Internal: validated JSON parameters for `ToolRun`.
    pub tool_params: Option<Value>,
    /// Internal: reference import source (set by the references service).
    #[serde(skip_deserializing)]
    pub source_path: Option<String>,
    #[serde(skip_deserializing)]
    pub checksum_algo: Option<String>,
    #[serde(skip_deserializing)]
    pub checksum_expected: Option<String>,
}

impl Default for CreateJobRequest {
    fn default() -> Self {
        Self {
            kind: JobKind::Quickcheck,
            instrument: None,
            verification: None,
            portable: None,
            recovered: None,
            file_id: None,
            reference_id: None,
            output_dir: None,
            output_name: None,
            threads: None,
            clinvar_assembly: None,
            clinvar_sha256: None,
            gene_import: None,
            clinvar_path: None,
            clinvar_checksum: None,
            resumable: false,
            checkpoint_id: None,
            create_index: None,
            quickcheck_after: None,
            csi: None,
            client_request_id: None,
            target_reference_id: None,
            chain_id: None,
            chain_path: None,
            split_alt: false,
            atomize: false,
            vcf_options: None,
            tool_id: None,
            second_file_id: None,
            tool_params: None,
            source_path: None,
            checksum_algo: None,
            checksum_expected: None,
        }
    }
}

struct LimitState {
    limit: usize,
    active: usize,
}

/// Dynamic concurrency limiter whose cap can be updated while the app runs.
struct ConcurrencyLimit {
    state: Mutex<LimitState>,
    notify: Notify,
}

struct ConcurrencyPermit {
    limiter: Arc<ConcurrencyLimit>,
}

impl Drop for ConcurrencyPermit {
    fn drop(&mut self) {
        {
            let mut st = self.limiter.state.lock().unwrap_or_else(|p| p.into_inner());
            st.active = st.active.saturating_sub(1);
        }
        self.limiter.notify.notify_waiters();
    }
}

impl ConcurrencyLimit {
    fn new(limit: usize) -> Arc<Self> {
        Arc::new(Self {
            state: Mutex::new(LimitState {
                limit: limit.max(1),
                active: 0,
            }),
            notify: Notify::new(),
        })
    }

    fn set_limit(&self, limit: usize) {
        {
            let mut st = self.state.lock().unwrap_or_else(|p| p.into_inner());
            st.limit = limit.max(1);
        }
        self.notify.notify_waiters();
    }

    async fn acquire(self: &Arc<Self>) -> ConcurrencyPermit {
        loop {
            let notified = self.notify.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            {
                let mut st = self.state.lock().unwrap_or_else(|p| p.into_inner());
                if st.active < st.limit {
                    st.active += 1;
                    return ConcurrencyPermit {
                        limiter: Arc::clone(self),
                    };
                }
            }
            notified.await;
        }
    }
}

pub struct JobRuntime {
    cancels: Arc<Mutex<HashMap<String, CancellationToken>>>,
    realign: tokio::sync::Mutex<()>,
    cpu: Arc<ConcurrencyLimit>,
    io: Arc<ConcurrencyLimit>,
    running: AtomicUsize,
}

impl JobRuntime {
    pub fn new(cpu_jobs: u32, io_jobs: u32) -> Self {
        Self {
            cancels: Arc::new(Mutex::new(HashMap::new())),
            realign: tokio::sync::Mutex::new(()),
            cpu: ConcurrencyLimit::new(cpu_jobs.clamp(1, 16) as usize),
            io: ConcurrencyLimit::new(io_jobs.clamp(1, 16) as usize),
            running: AtomicUsize::new(0),
        }
    }

    pub fn update_limits(&self, cpu_jobs: u32, io_jobs: u32) {
        self.cpu.set_limit(cpu_jobs.clamp(1, 16) as usize);
        self.io.set_limit(io_jobs.clamp(1, 16) as usize);
    }

    pub fn running(&self) -> usize {
        self.running.load(Ordering::Relaxed)
    }

    fn token(&self, id: &str) -> CancellationToken {
        self.cancels
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .entry(id.to_string())
            .or_default()
            .clone()
    }

    fn forget(&self, id: &str) {
        self.cancels.lock().unwrap_or_else(|p| p.into_inner()).remove(id);
    }

    pub fn cancel_all(&self) {
        for t in self.cancels.lock().unwrap_or_else(|p| p.into_inner()).values() {
            t.cancel();
        }
    }
}

// ------------------------------------------------------------ validation

pub(crate) struct Planned {
    title: String,
    input_file_id: Option<String>,
    input_path: Option<String>,
    pub(crate) output_path: Option<String>,
    progress_kind: ProgressKind,
    pub(crate) params: Value,
}

fn stem_of(name: &str) -> String {
    let lower = name.to_ascii_lowercase();
    for ext in [
        ".vcf.gz",
        ".fastq.gz",
        ".fq.gz",
        ".fastq",
        ".fq",
        ".fa.gz",
        ".fasta.gz",
        ".cram",
        ".bam",
        ".sam",
        ".vcf",
        ".gz",
    ] {
        if lower.ends_with(ext) {
            return name[..name.len() - ext.len()].to_string();
        }
    }
    name.to_string()
}

async fn file_of(app: &App, req: &CreateJobRequest, params: &mut Value) -> AppResult<FileRecord> {
    let id = req
        .file_id
        .as_deref()
        .ok_or_else(|| AppError::invalid("请选择输入文件", "Please choose an input file"))?;
    let f = crate::files::get(app, id).await?;
    let input = crate::files::registered_path(app, Path::new(&f.path))?;
    if req.kind == JobKind::Quickcheck {
        crate::genome::local_hts_path(&input)?;
    }
    let file = std::fs::File::open(input)?;
    if matches!(req.kind, JobKind::Sha256 | JobKind::Quickcheck) || integrity::applies(req.kind) {
        let meta = file.metadata()?;
        if !f.exists || meta.len() != f.byte_size || crate::files::mtime(&meta) != f.mtime {
            return Err(crate::files::registration_changed());
        }
        params["source_version"] = json!(delivery::version(&file, &meta)?);
        params["source_bytes"] = json!(f.byte_size);
        params["source_mtime"] = json!(f.mtime);
    }
    Ok(f)
}

fn require_format(f: &FileRecord, allowed: &[FileFormat]) -> AppResult<()> {
    if allowed.contains(&f.format) {
        Ok(())
    } else {
        Err(AppError::new(ErrorCode::FormatUnsupported).with_detail(format!(
            "{} ({})",
            f.display_name,
            f.format.as_str()
        )))
    }
}

/// Clean header for a new CRAM. Sequences come from the verified reference the
/// job is bound to. Any sequence that no longer matches it is refused.
async fn cram_header(
    ctx: &Ctx,
    tools: &genome_tools::samtools::Tools,
    input: &Path,
) -> FResult<tempfile::NamedTempFile> {
    let out = ctx
        .run_tools(vec![tools.view_header(input)], "reading_header", None, vec![])
        .await?;
    let rid = ctx
        .param_str("reference_id")
        .ok_or_else(|| AppError::new(ErrorCode::ReferenceMissing))?;
    let rows = crate::references::contigs(&ctx.app, &rid).await?;
    // Comments in another encoding must survive unchanged. If the header is not
    // UTF-8, use one char per byte here and turn them back when writing.
    let (text, utf8) = match String::from_utf8(out.stdout) {
        Ok(text) => (text, true),
        Err(e) => (e.as_bytes().iter().map(|&b| char::from(b)).collect(), false),
    };
    let report = genome_core::reference::match_contigs(&genome_core::header::SamHeader::parse(&text).sequences, &rows);
    if !report.allows_cram_encode() {
        return Err(AppError::new(ErrorCode::ReferenceMismatch).into());
    }
    let md5: HashMap<&str, &str> = report
        .rows
        .iter()
        .filter_map(|r| Some((r.name.as_str(), r.reference_md5.as_deref()?)))
        .collect();
    let header = genome_tools::samtools::cram_header(&text, |name| md5.get(name).copied())
        .ok_or_else(|| AppError::new(ErrorCode::ReferenceMismatch))?;
    let mut file = tempfile::NamedTempFile::new_in(ctx.app.cfg.private_dir())?;
    let bytes: Vec<u8> = if utf8 {
        header.into_bytes()
    } else {
        header.chars().map(|c| c as u8).collect()
    };
    std::io::Write::write_all(&mut file, &bytes)?;
    std::io::Write::flush(&mut file)?;
    Ok(file)
}

/// Resolve the reference to use and verify it matches the file.
async fn checked_reference(
    app: &App,
    f: &FileRecord,
    req: &CreateJobRequest,
    decode: bool,
) -> AppResult<(String, String)> {
    let rid = req
        .reference_id
        .clone()
        .or_else(|| f.reference_id.clone())
        .ok_or_else(|| AppError::new(ErrorCode::ReferenceMissing))?;
    let r = crate::references::get(app, &rid).await?;
    if r.validation_status != ValidationStatus::Verified {
        return Err(AppError::invalid(
            "参考基因组尚未完成校验",
            "The reference has not been verified yet",
        ));
    }
    if !Path::new(&r.fasta_path).exists() {
        return Err(AppError::new(ErrorCode::ReferenceMissing)
            .with_messages("参考基因组 FASTA 文件已不存在", "The reference FASTA no longer exists"));
    }
    let rep = crate::references::match_one(app, &f.id, &rid).await?;
    let ok = if decode {
        rep.allows_cram_decode()
    } else {
        rep.allows_cram_encode()
    };
    if !ok {
        return Err(AppError::new(ErrorCode::ReferenceMismatch).with_detail(format!(
            "{}: status={} conflicts={} missing={}",
            r.name,
            rep.status.as_str(),
            rep.conflicts,
            rep.missing
        )));
    }
    Ok((rid, r.fasta_path))
}

pub(crate) fn output_directory(requested: Option<&str>, storage: &StorageSettings, first: &Path) -> PathBuf {
    requested
        .filter(|d| !d.trim().is_empty())
        .or_else(|| (!storage.output_dir.is_empty()).then_some(storage.output_dir.as_str()))
        .map(PathBuf::from)
        .unwrap_or_else(|| first.parent().unwrap_or(Path::new("")).to_owned())
}

async fn output_target(app: &App, f: &FileRecord, req: &CreateJobRequest, default_name: String) -> AppResult<PathBuf> {
    let storage: StorageSettings = app.get_setting(KEY_STORAGE).await?;
    let dir = output_directory(req.output_dir.as_deref(), &storage, Path::new(&f.path));
    let name = req
        .output_name
        .clone()
        .filter(|n| !n.trim().is_empty())
        .unwrap_or(default_name);
    if matches!(req.kind, JobKind::ReadsZip | JobKind::ReadsCram) {
        crate::transform::reads::archive_output_directory(app, &dir)?;
    }
    let out = app.policy.check_new_file(&dir.join(name.trim()))?;
    if out.exists() {
        return Err(AppError::new(ErrorCode::OutputExists).with_detail(redact_path(&out)));
    }
    if genome_core::paths::canonical(Path::new(&f.path)).ok().as_deref() == Some(out.as_path()) {
        return Err(AppError::new(ErrorCode::SameFile));
    }
    Ok(out)
}

/// Conservative output size estimate (bytes) — shown as an estimate only.
fn estimate_output(kind: JobKind, input: &FileRecord) -> u64 {
    let s = input.byte_size as f64;
    let factor = match (kind, input.format) {
        (JobKind::Realign, FileFormat::Cram) => 15.0,
        (JobKind::Realign, _) => 7.0,
        (JobKind::CramToBam, _) => 3.0,
        (JobKind::BamToCram, _) => 0.8,
        (JobKind::ToFastq, FileFormat::Cram) => 5.0,
        (JobKind::ToFastq, _) => 2.0,
        (JobKind::BamToSam, FileFormat::Cram) => 12.0,
        (JobKind::BamToSam, _) => 5.0,
        (JobKind::SamToBam, _) => 0.5,
        (JobKind::VcfBgzip, FileFormat::Vcf) => 0.5,
        (JobKind::VcfBgzip, _) => 1.3,
        (JobKind::ClinvarAnnotate, FileFormat::VcfGz) => 12.0,
        (JobKind::ClinvarAnnotate, _) => 3.0,
        (JobKind::VcfNormalize | JobKind::VcfLiftover, FileFormat::VcfGz) => 32.0,
        (JobKind::VcfNormalize | JobKind::VcfLiftover, _) => 6.0,
        (JobKind::VcfFilter, _) => 1.5,
        _ => 0.05,
    };
    (s * factor) as u64
}

pub(crate) async fn check_space(app: &App, dir: &Path, needed: u64) -> AppResult<()> {
    let storage: StorageSettings = app.get_setting(KEY_STORAGE).await?;
    if let Some((_, avail)) = crate::volume_space(dir) {
        if avail < needed.saturating_add(storage.low_water_bytes) {
            return Err(AppError::new(ErrorCode::DiskSpaceLow).with_detail(format!(
                "estimated {} needed + {} reserve, {} available",
                genome_core::units::format_bytes_iec(needed),
                genome_core::units::format_bytes_iec(storage.low_water_bytes),
                genome_core::units::format_bytes_iec(avail)
            )));
        }
    }
    Ok(())
}

pub(crate) async fn plan(app: &App, req: &CreateJobRequest) -> AppResult<Planned> {
    use FileFormat::*;
    let perf: PerformanceSettings = app.get_setting(KEY_PERFORMANCE).await?;
    let threads = perf.effective_threads(req.threads);
    let create_index = req.create_index.unwrap_or(true);
    let quickcheck_after = req.quickcheck_after.unwrap_or(true);
    let mut params = json!({
        "request": req,
        "threads": threads,
        "create_index": create_index,
        "quickcheck_after": quickcheck_after,
    });

    if req.kind == JobKind::PackVerify {
        let selected = verify::prepare(app, req, &mut params).await?;
        return Ok(Planned {
            title: kind_title(req.kind).into(),
            input_file_id: None,
            input_path: Some(selected.to_string_lossy().into_owned()),
            output_path: None,
            progress_kind: ProgressKind::Exact,
            params,
        });
    }
    if req.verification.is_some() || req.portable.is_some() || req.recovered.is_some() {
        return Err(AppError::invalid(
            "请单独提交归档复查",
            "Submit verification as a separate job.",
        ));
    }
    if req.kind == JobKind::InstrumentZip {
        let (input, out) = folder::prepare(app, req, &mut params).await?;
        return Ok(Planned {
            title: kind_title(req.kind).into(),
            input_file_id: None,
            input_path: Some(input.to_string_lossy().into_owned()),
            output_path: Some(out.to_string_lossy().into_owned()),
            progress_kind: ProgressKind::Unsupported,
            params,
        });
    }
    if req.instrument.is_some() {
        return Err(AppError::invalid(
            "仪器目录仅用于原样归档",
            "Instrument folders are archive-only.",
        ));
    }
    if req.kind == JobKind::ClinvarUpdate {
        let _permit = app.online().await?;
        let assembly = req.clinvar_assembly.as_deref().unwrap_or_default();
        crate::clinvar::update::endpoint(assembly)?;
        params["clinvar_assembly"] = json!(assembly);
        return Ok(Planned {
            title: format!("ClinVar · {assembly} · 下载更新 / Update"),
            input_file_id: None,
            input_path: None,
            output_path: None,
            params,
            progress_kind: ProgressKind::Exact,
        });
    }
    if req.kind == JobKind::GencodeUpdate {
        let rid = req.reference_id.as_deref().ok_or_else(AppError::not_found)?;
        let g = crate::genes::gencode::prepare(app, rid).await?;
        let title = format!("{} · 下载更新 / Update", g["release"].as_str().unwrap_or_default());
        params["gencode"] = g;
        params["reference_id"] = json!(rid);
        return Ok(Planned {
            title,
            input_file_id: None,
            input_path: None,
            output_path: None,
            params,
            progress_kind: ProgressKind::Exact,
        });
    }
    if req.kind == JobKind::GeneImport {
        let spec = req.gene_import.as_ref().ok_or_else(AppError::not_found)?;
        let path = spec.check(app).await?;
        check_space(app, &app.cfg.private_dir(), path.metadata()?.len().saturating_mul(8)).await?;
        params["source_path"] = json!(path);
        return Ok(Planned {
            title: "GTF · 本地基因索引 / Gene index".into(),
            input_file_id: None,
            input_path: Some(path.to_string_lossy().into_owned()),
            output_path: None,
            progress_kind: ProgressKind::Exact,
            params,
        });
    }
    if req.kind == JobKind::ClinvarImport {
        let path = app
            .policy
            .check_existing(Path::new(req.clinvar_path.as_deref().unwrap_or_default()))?;
        let expected = req
            .clinvar_checksum
            .as_deref()
            .unwrap_or_default()
            .trim()
            .to_ascii_lowercase();
        if !path.is_file() || !matches!(expected.len(), 32 | 64) || !expected.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(AppError::invalid(
                "请选择 ClinVar VCF 并填写来源提供的 MD5 或 SHA-256",
                "Select a ClinVar VCF and supply its published MD5 or SHA-256",
            ));
        }
        check_space(app, &app.cfg.private_dir(), path.metadata()?.len().saturating_mul(6)).await?;
        params["source_path"] = json!(path);
        params["expected"] = json!(expected);
        return Ok(Planned {
            title: "ClinVar · 本地建库 / Local import".into(),
            input_file_id: None,
            input_path: Some(path.to_string_lossy().into_owned()),
            output_path: None,
            progress_kind: ProgressKind::Exact,
            params,
        });
    }
    if req.kind == JobKind::ToolInstall {
        let _permit = app.online().await?;
        let tid = req
            .tool_id
            .clone()
            .ok_or_else(|| AppError::invalid("缺少工具 ID", "Missing tool ID"))?;
        params["tool_id"] = json!(tid);
        return Ok(Planned {
            title: format!("安装工具 / Install tool: {tid}"),
            input_file_id: None,
            input_path: None,
            output_path: None,
            progress_kind: ProgressKind::Exact,
            params,
        });
    }

    if req.kind == JobKind::ToolRun {
        let tid = req
            .tool_id
            .clone()
            .ok_or_else(|| AppError::invalid("缺少工具 ID", "Missing tool ID"))?;
        let fid = req
            .file_id
            .clone()
            .ok_or_else(|| AppError::invalid("缺少输入文件", "Missing input file"))?;
        let f = crate::files::get(app, &fid).await?;
        let out_dir = req.output_dir.clone().unwrap_or_else(|| {
            Path::new(&f.path)
                .parent()
                .map(|p| p.to_string_lossy().to_string())
                .unwrap_or_default()
        });
        params["tool_id"] = json!(tid);
        params["file_id"] = json!(fid);
        params["second_file_id"] = json!(req.second_file_id);
        params["output_dir"] = json!(out_dir);
        params["tool_params"] = req.tool_params.clone().unwrap_or_else(|| json!({}));
        return Ok(Planned {
            title: format!("{} · {}", tid, f.display_name),
            input_file_id: Some(f.id),
            input_path: Some(f.path),
            output_path: Some(out_dir),
            progress_kind: ProgressKind::Estimated,
            params,
        });
    }

    if req.kind == JobKind::ReferenceImport {
        let rid = req
            .reference_id
            .clone()
            .ok_or_else(|| AppError::invalid("缺少参考基因组", "Missing reference"))?;
        let r = crate::references::get(app, &rid).await?;
        let src = req
            .source_path
            .clone()
            .ok_or_else(|| AppError::invalid("缺少源文件", "Missing source"))?;
        let src_path = app.policy.check_existing(Path::new(&src))?;
        let src = src_path.to_string_lossy().to_string();
        let stamp = reference_import::Source::open(app, &src_path)?;
        let src_size = stamp.size();
        if src != r.fasta_path {
            // decompression target in the references directory
            check_space(app, &app.cfg.references_dir(), src_size.saturating_mul(4)).await?;
        }
        params["reference_id"] = json!(rid);
        params["source_path"] = json!(src);
        params["source_version"] = json!(stamp.version());
        params["fasta_path"] = json!(r.fasta_path);
        params["checksum_algo"] = json!(req.checksum_algo);
        params["checksum_expected"] = json!(req.checksum_expected);
        return Ok(Planned {
            title: format!("导入参考基因组 / Import reference: {}", r.name),
            input_file_id: None,
            input_path: Some(src),
            output_path: Some(r.fasta_path.clone()),
            progress_kind: ProgressKind::Exact,
            params,
        });
    }

    let f = file_of(app, req, &mut params).await?;
    let stem = stem_of(&f.display_name);
    let mut progress_kind = ProgressKind::Estimated;
    let mut output: Option<PathBuf> = None;

    match req.kind {
        JobKind::Quickcheck => {
            require_format(&f, &[Cram, Bam, Sam])?;
            progress_kind = ProgressKind::Unsupported;
        }
        JobKind::Index | JobKind::Faidx => {
            let idx = match f.format {
                Bam => {
                    let max_len = f
                        .header
                        .as_ref()
                        .map(|h| h.sequences.iter().map(|s| s.length).max().unwrap_or(0))
                        .unwrap_or(0);
                    let csi = req.csi.unwrap_or(false) || needs_csi(max_len);
                    params["csi"] = json!(csi);
                    format!("{}{}", f.path, if csi { ".csi" } else { ".bai" })
                }
                Cram => format!("{}.crai", f.path),
                VcfGz if f.bgzf => format!("{}.tbi", f.path),
                VcfGz => {
                    return Err(AppError::new(ErrorCode::FormatUnsupported).with_messages(
                        "该 VCF.gz 不是 BGZF 压缩，需先执行“VCF → BGZF VCF”再建索引",
                        "This VCF.gz is not BGZF compressed; run 'VCF → BGZF VCF' first",
                    ))
                }
                Fasta => format!("{}.fai", f.path),
                FastaGz if f.bgzf => format!("{}.fai", f.path),
                _ => return Err(AppError::new(ErrorCode::FormatUnsupported).with_detail(f.format.as_str())),
            };
            let idx = app.policy.check_new_file(Path::new(&idx))?;
            if idx.exists() {
                return Err(AppError::new(ErrorCode::OutputExists).with_detail(redact_path(&idx)));
            }
            // (indexing CRAM reads container boundaries only; no reference needed)
            output = Some(idx);
        }
        JobKind::ReadsZip | JobKind::ReadsCram => {
            let ext = if req.kind == JobKind::ReadsZip { "zip" } else { "cram" };
            let name = format!("{stem}.reads.{ext}");
            genome_core::paths::validate_file_name(
                req.output_name
                    .as_deref()
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or(&name),
            )?;
            let out = output_target(app, &f, req, name).await?;
            let needed = crate::transform::reads::prepare(app, req, &f, &out, &mut params).await?;
            params["estimated_output_bytes"] = json!(needed);
            output = Some(out);
            progress_kind = ProgressKind::Unsupported;
        }
        JobKind::Realign => {
            require_format(&f, &[Bam, Cram])?;
            app.policy.check_existing(Path::new(&f.path))?;
            let (rid, _) = checked_reference(app, &f, req, true).await?;
            if let Some(name) = &req.output_name {
                genome_core::paths::validate_file_name(name)?;
            }
            let out = output_target(app, &f, req, format!("{stem}.realigned.bam")).await?;
            crate::transform::realign::prepare(app, req, &rid, &out, &mut params).await?;
            output = Some(out);
            progress_kind = ProgressKind::Unsupported;
        }
        JobKind::CramToBam => {
            require_format(&f, &[Cram])?;
            let (rid, rpath) = checked_reference(app, &f, req, true).await?;
            params["reference_id"] = json!(rid);
            params["reference_path"] = json!(rpath);
            output = Some(output_target(app, &f, req, format!("{stem}.bam")).await?);
        }
        JobKind::BamToCram => {
            require_format(&f, &[Bam, Sam])?;
            let (rid, rpath) = checked_reference(app, &f, req, false).await?;
            params["reference_id"] = json!(rid);
            params["reference_path"] = json!(rpath);
            output = Some(output_target(app, &f, req, format!("{stem}.cram")).await?);
        }
        JobKind::BamToSam => {
            require_format(&f, &[Bam, Cram])?;
            if f.format == Cram {
                let (rid, rpath) = checked_reference(app, &f, req, true).await?;
                params["reference_id"] = json!(rid);
                params["reference_path"] = json!(rpath);
            }
            output = Some(output_target(app, &f, req, format!("{stem}.sam")).await?);
        }
        JobKind::SamToBam => {
            require_format(&f, &[Sam])?;
            output = Some(output_target(app, &f, req, format!("{stem}.bam")).await?);
        }
        JobKind::ToFastq => {
            require_format(&f, &[Bam, Cram, Sam])?;
            if f.format == Cram {
                let (rid, rpath) = checked_reference(app, &f, req, true).await?;
                params["reference_id"] = json!(rid);
                params["reference_path"] = json!(rpath);
            }
            let base = req
                .output_name
                .clone()
                .filter(|n| !n.trim().is_empty())
                .map(|n| stem_of(n.trim()))
                .unwrap_or(stem.clone());
            let r1 = output_target(
                app,
                &f,
                &CreateJobRequest {
                    output_name: Some(format!("{base}_R1.fastq.gz")),
                    ..req.clone()
                },
                String::new(),
            )
            .await?;
            let dir = r1.parent().unwrap_or(Path::new(".")).to_path_buf();
            let mut outs = vec![r1.clone()];
            for suffix in ["R2", "other", "singleton"] {
                let p = app
                    .policy
                    .check_new_file(&dir.join(format!("{base}_{suffix}.fastq.gz")))?;
                if p.exists() {
                    return Err(AppError::new(ErrorCode::OutputExists).with_detail(redact_path(&p)));
                }
                outs.push(p);
            }
            params["outputs"] = json!(outs.iter().map(|p| p.to_string_lossy().to_string()).collect::<Vec<_>>());
            output = Some(r1);
        }
        JobKind::VcfBgzip => {
            require_format(&f, &[Vcf, VcfGz])?;
            if f.format == VcfGz && f.bgzf {
                return Err(AppError::invalid(
                    "该文件已经是 BGZF 压缩，可直接建索引",
                    "Already BGZF compressed; you can index it directly",
                ));
            }
            let name = if f.format == VcfGz {
                format!("{stem}.bgzf.vcf.gz")
            } else {
                format!("{stem}.vcf.gz")
            };
            output = Some(output_target(app, &f, req, name).await?);
        }
        JobKind::Flagstat | JobKind::Stats | JobKind::Coverage => {
            require_format(&f, &[Bam, Cram, Sam])?;
            if f.format == Cram {
                let (rid, rpath) = checked_reference(app, &f, req, true).await?;
                params["reference_id"] = json!(rid);
                params["reference_path"] = json!(rpath);
            }
            if req.kind == JobKind::Coverage && f.sort_order.as_deref() != Some("coordinate") {
                return Err(AppError::invalid(
                    "覆盖度统计需要按坐标排序的文件",
                    "Coverage requires a coordinate-sorted file",
                ));
            }
        }
        JobKind::ClinvarAnnotate => {
            require_format(&f, &[Vcf, VcfGz])?;
            app.policy.check_existing(Path::new(&f.path))?;
            let sha = req.clinvar_sha256.as_deref().unwrap_or_default();
            let assembly = req.clinvar_assembly.as_deref().unwrap_or_default();
            crate::clinvar::batch::validate(&app.cfg.private_dir(), sha, assembly)?;
            params["clinvar_sha256"] = json!(sha);
            params["clinvar_assembly"] = json!(assembly);
            progress_kind = ProgressKind::Exact;
            if let Some(name) = &req.output_name {
                genome_core::paths::validate_file_name(name)?;
                if !name.to_ascii_lowercase().ends_with(".vcf") {
                    return Err(AppError::invalid("请使用 .vcf 作为文件后缀", "Expected .vcf output"));
                }
            }
            output = Some(output_target(app, &f, req, format!("{stem}.clinvar.{}.vcf", &sha[..8])).await?);
        }
        JobKind::VcfNormalize | JobKind::VcfLiftover => {
            require_format(&f, &[Vcf, VcfGz])?;
            app.policy.check_existing(Path::new(&f.path))?;
            let suffix = if req.kind == JobKind::VcfNormalize {
                "norm"
            } else {
                "lifted"
            };
            if let Some(name) = &req.output_name {
                genome_core::paths::validate_file_name(name)?;
            }
            let out = output_target(app, &f, req, format!("{stem}.{suffix}.vcf.gz")).await?;
            crate::transform::prepare(app, req, &out, &mut params).await?;
            progress_kind = ProgressKind::Unsupported;
            output = Some(out);
        }
        JobKind::VcfStats | JobKind::VcfFilter => {
            require_format(&f, &[Vcf, VcfGz])?;
            app.policy.check_existing(Path::new(&f.path))?;
            crate::vcf::engine(app).await?;
            progress_kind = ProgressKind::Unsupported;
            let options = req.vcf_options.clone().unwrap_or_default();
            crate::vcf::validate_options(&options)?;
            params["vcf_options"] = json!(options);
            if req.kind == JobKind::VcfFilter {
                let out = output_target(app, &f, req, format!("{stem}.filtered.vcf.gz")).await?;
                if !out.to_string_lossy().to_ascii_lowercase().ends_with(".vcf.gz") {
                    return Err(AppError::invalid(
                        "输出文件名必须以 .vcf.gz 结尾",
                        "Output must end in .vcf.gz",
                    ));
                }
                if create_index {
                    let idx = app
                        .policy
                        .check_new_file(Path::new(&format!("{}.csi", out.display())))?;
                    if idx.exists() {
                        return Err(AppError::new(ErrorCode::OutputExists).with_detail(redact_path(&idx)));
                    }
                }
                output = Some(out);
            }
        }
        JobKind::Sha256 => progress_kind = ProgressKind::Exact,
        JobKind::ClinvarUpdate
        | JobKind::GencodeUpdate
        | JobKind::GeneImport
        | JobKind::ClinvarImport
        | JobKind::Extract
        | JobKind::PackVerify
        | JobKind::InstrumentZip
        | JobKind::ReferenceImport
        | JobKind::ToolRun
        | JobKind::ToolInstall => {
            return Err(AppError::invalid(
                "此任务类型不能直接创建",
                "This job type cannot be created directly",
            ))
        }
    }

    if req.resumable {
        if req.kind != JobKind::Realign
            && (!matches!(req.kind, JobKind::CramToBam | JobKind::BamToCram)
                || !matches!(f.format, Bam | Cram)
                || f.sort_order.as_deref() != Some("coordinate"))
        {
            return Err(AppError::invalid(
                "断点模式需要按坐标排序的 BAM 或 CRAM",
                "Checkpoints require coordinate-sorted BAM or CRAM",
            ));
        }
        params["checkpoint_id"] = json!(req.checkpoint_id.clone().unwrap_or_else(genome_storage::new_id));
        params["quickcheck_after"] = json!(true);
        if req.kind == JobKind::Realign {
            let bytes = f.byte_size.saturating_mul(if f.format == Cram { 4 } else { 2 });
            params["checkpoint_bytes"] = json!(bytes);
            if req.checkpoint_id.is_none() {
                check_space(app, &app.cfg.private_dir(), bytes).await?;
            }
        } else if req.checkpoint_id.is_none() {
            check_space(app, &app.cfg.private_dir(), estimate_output(req.kind, &f)).await?;
        }
    }
    if let Some(out) = &output {
        if req.kind.produces_output() {
            let needed = params["estimated_output_bytes"].as_u64().unwrap_or_else(|| {
                estimate_output(req.kind, &f).saturating_add(params["staging_bytes"].as_u64().unwrap_or(0))
            });
            let dir = out.parent().unwrap_or(Path::new("."));
            if matches!(req.kind, JobKind::ReadsZip | JobKind::ReadsCram) {
                crate::transform::reads::space::check_budget(app, dir, needed).await?;
            } else {
                check_space(app, dir, needed).await?;
            }
            params["estimated_output_bytes"] = json!(needed);
        }
    }
    params["file_id"] = json!(f.id);
    params["input_format"] = json!(f.format.as_str());
    Ok(Planned {
        title: if req.kind.is_archive_job() || matches!(req.kind, JobKind::Sha256 | JobKind::Quickcheck) {
            kind_title(req.kind).to_owned()
        } else {
            format!("{} · {}", kind_title(req.kind), f.display_name)
        },
        input_file_id: Some(f.id.clone()),
        input_path: Some(f.path.clone()),
        output_path: output.map(|p| p.to_string_lossy().to_string()),
        progress_kind,
        params,
    })
}

pub fn kind_title(k: JobKind) -> &'static str {
    match k {
        JobKind::Quickcheck => "快速检查 Quickcheck",
        JobKind::Index => "创建索引 Index",
        JobKind::Faidx => "FASTA 索引 faidx",
        JobKind::Realign => "跨参考重新比对 / Realign reads",
        JobKind::PackVerify => "归档复查 / Verify backup",
        JobKind::InstrumentZip => "仪器文件归档 / Instrument → ZIP",
        JobKind::ReadsZip => "原始读段归档 / FASTQ → ZIP",
        JobKind::ReadsCram => "参考压缩 / FASTQ → CRAM",
        JobKind::CramToBam => "CRAM → BAM",
        JobKind::BamToCram => "BAM → CRAM",
        JobKind::ToFastq => "提取 FASTQ",
        JobKind::BamToSam => "BAM → SAM",
        JobKind::SamToBam => "SAM → BAM",
        JobKind::VcfBgzip => "VCF → BGZF",
        JobKind::VcfNormalize => "变异归一化 / Normalize VCF",
        JobKind::VcfLiftover => "转换参考版本 / Lift over VCF",
        JobKind::VcfStats => "VCF 统计 / VCF statistics",
        JobKind::VcfFilter => "VCF 筛选导出 / Filter VCF",
        JobKind::Flagstat => "Flagstat",
        JobKind::Stats => "测序统计 Stats",
        JobKind::Coverage => "覆盖度 Coverage",
        JobKind::Sha256 => "SHA-256",
        JobKind::ClinvarUpdate => "ClinVar 数据库更新 / Update",
        JobKind::ClinvarAnnotate => "ClinVar 批量注释 / Annotate VCF",
        JobKind::GencodeUpdate => "GENCODE",
        JobKind::GeneImport => "GTF",
        JobKind::ClinvarImport => "ClinVar",
        JobKind::ReferenceImport => "参考导入",
        JobKind::Extract => "解压",
        JobKind::ToolRun => "生信插件 Tool",
        JobKind::ToolInstall => "安装工具 Install",
    }
}

// --------------------------------------------------------------- public API

pub async fn create(app: &Arc<App>, req: CreateJobRequest) -> AppResult<Job> {
    let p = plan(app, &req).await.map_err(|mut e| {
        if req.kind.is_pack_task() || matches!(req.kind, JobKind::Quickcheck | JobKind::Sha256) {
            e.detail = None;
        }
        e
    })?;
    let new = NewJob {
        kind: req.kind,
        title: p.title,
        input_file_id: p.input_file_id,
        input_path: p.input_path,
        output_path: p.output_path,
        params: p.params,
        progress_kind: p.progress_kind,
        client_request_id: req.client_request_id.clone(),
    };
    enqueue(app, new).await
}

async fn enqueue(app: &Arc<App>, new: NewJob) -> AppResult<Job> {
    let owner = Arc::clone(app);
    // Db::call runs on a Tokio blocking worker. Once the write starts it
    // outlives a disconnected HTTP request. Dispatch on that same worker
    // immediately after commit, without an await or a second DB lock.
    app.db
        .call(move |c| {
            if new.kind == JobKind::ReferenceImport {
                reference_import::check_available(c, &new)?;
            }
            let (job, created) = store::enqueue(c, &new)?;
            // The storage idempotency key is shared by all job kinds.
            // Reuse a verification only for the same selected path and digests.
            if !created
                && (job.params["portable"] == true
                    || new.params["portable"] == true
                    || job.params["recovered"] == true
                    || new.params["recovered"] == true)
                && (job.kind != new.kind
                    || job.params["reference_id"] != new.params["reference_id"]
                    || job.params["request"] != new.params["request"]
                    || job.params["source_job_id"] != new.params["source_job_id"]
                    || job.params["source_kind"] != new.params["source_kind"]
                    || job.params["from_receipt"] != new.params["from_receipt"]
                    || job.params["recovered"] != new.params["recovered"]
                    || job.params["portable"] != new.params["portable"]
                    || store::input_path(c, &job.id)? != new.input_path)
            {
                return Err(AppError::new(ErrorCode::Conflict));
            }
            if created {
                owner.emit(Event::JobUpdated(job.clone()));
                spawn_run(owner, job.id.clone());
            }
            Ok(job)
        })
        .await
}

pub async fn get(app: &App, id: &str) -> AppResult<Job> {
    let id = id.to_string();
    app.db
        .call(move |c| store::get(c, &id))
        .await?
        .ok_or_else(AppError::not_found)
}

/// Reconcile a lost submission response without re-planning or starting work.
/// Match the web requestId() format: base36 milliseconds, random suffix,
/// decimal counter. Math.random() can produce zero (an empty suffix).
pub async fn lookup_reads_zip(app: &App, key: &str) -> AppResult<Job> {
    let invalid = || AppError::new(ErrorCode::InvalidInput);
    let base36 = |s: &str| s.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit());
    if key.is_empty() || key.len() > 37 {
        return Err(invalid());
    }
    let (time, tail) = key.split_once('-').ok_or_else(invalid)?;
    let (random, counter) = tail.split_once('-').ok_or_else(invalid)?;
    if !(1..=11).contains(&time.len())
        || !base36(time)
        || random.len() > 8
        || !base36(random)
        || !(1..=16).contains(&counter.len())
        || counter.starts_with('0')
        || !counter.bytes().all(|b| b.is_ascii_digit())
    {
        return Err(invalid());
    }
    let key = key.to_owned();
    app.db
        .call(move |db| store::by_request_id(db, &key))
        .await?
        .filter(|job| job.kind == JobKind::ReadsZip)
        .ok_or_else(AppError::not_found)
}

pub async fn cancel(app: &App, id: &str) -> AppResult<Job> {
    let jid = id.to_string();
    let signals = app.jobs.cancels.clone();
    let job = app
        .db
        .call(move |c| {
            let updated = job_write(c, &jid, |c, job| {
                if job.state.is_terminal() {
                    return Err(
                        AppError::new(ErrorCode::Conflict).with_messages("任务已结束", "The job has already finished")
                    );
                }
                if (job.kind.is_archive_job() || job.kind == JobKind::ReferenceImport || integrity::applies(job.kind))
                    && job.stage.as_deref() == Some("publishing")
                {
                    return Err(AppError::new(ErrorCode::Conflict).with_messages(
                        "正在保存已核验的输出，无法取消",
                        "Committing verified output. Cancellation is closed.",
                    ));
                }
                store::transition(c, &jid, JobState::CancelRequested, "cancel_requested", None)
            })?;
            // Do not lose the signal if the caller disconnects after the write.
            // A worker not yet dispatched will see the committed state instead.
            let token = signals.lock().unwrap_or_else(|e| e.into_inner()).get(&jid).cloned();
            if let Some(token) = token {
                token.cancel();
            }
            Ok(updated)
        })
        .await?;
    app.emit(Event::JobUpdated(job.clone()));
    Ok(job)
}

/// Re-run a failed/cancelled/interrupted job with the same request.
pub async fn retry(app: &Arc<App>, id: &str) -> AppResult<Job> {
    let job = get(app, id).await?;
    if !matches!(
        job.state,
        JobState::Failed | JobState::Cancelled | JobState::Interrupted
    ) {
        return Err(AppError::new(ErrorCode::Conflict).with_messages(
            "只有失败、取消或中断的任务可以重试",
            "Only failed, cancelled or interrupted jobs can be retried",
        ));
    }
    let saved = serde_json::from_value::<CreateJobRequest>(job.params["request"].clone());
    let mut req = if matches!(job.kind, JobKind::Sha256 | JobKind::Quickcheck) {
        let req = saved.map_err(|_| AppError::new(ErrorCode::InvalidInput))?;
        if req.kind != job.kind || req.file_id.is_none() || req.file_id != job.input_file_id {
            return Err(AppError::new(ErrorCode::Conflict));
        }
        req
    } else if job.kind == JobKind::PackVerify {
        let req = saved.map_err(|_| AppError::new(ErrorCode::InvalidInput))?;
        verify::check_recovered_request(&job, &req)?;
        req
    } else {
        saved.unwrap_or_default()
    };
    if job.kind == JobKind::PackVerify && job.params["recovered"] == true {
        req.recovered.as_mut().ok_or_else(AppError::not_found)?.directory = folder::source(app, id).await?;
    }
    if job.kind == JobKind::PackVerify && job.params["portable"] == true {
        req.portable.as_mut().ok_or_else(AppError::not_found)?.path = folder::source(app, id).await?;
    }
    if job.kind == JobKind::PackVerify && job.params["copy"] == true {
        let requested = req.verification.as_mut().ok_or_else(AppError::not_found)?;
        requested.copy_path = Some(folder::source(app, id).await?);
    }
    if job.kind == JobKind::InstrumentZip {
        let instrument = req.instrument.as_mut().ok_or_else(AppError::not_found)?;
        instrument.directory = folder::source(app, id).await?;
    }
    req.client_request_id = None;
    req.checkpoint_id = job.params["checkpoint_id"].as_str().map(String::from);
    if req.checkpoint_id.is_some() {
        req.reference_id = job.params["reference_id"].as_str().map(String::from);
        if job.kind != JobKind::Realign {
            req.threads = job.params["threads"].as_u64().and_then(|v| u32::try_from(v).ok());
        }
    }
    if job.kind == JobKind::ReferenceImport {
        req.source_path = job.params["source_path"].as_str().map(String::from);
        req.checksum_algo = job.params["checksum_algo"].as_str().map(String::from);
        req.checksum_expected = job.params["checksum_expected"].as_str().map(String::from);
    }
    create(app, req).await
}

pub async fn recover(app: &Arc<App>) -> AppResult<()> {
    let requeue = app.db.call(|c| store::recover_after_restart(c)).await?;
    for id in requeue {
        let jid = id.clone();
        let res = app
            .db
            .call(move |c| {
                job_write(c, &jid, |c, j| {
                    match j.state {
                        JobState::Created => {
                            store::transition(c, &jid, JobState::Validating, "requeued", None)?;
                        }
                        JobState::WaitingReference | JobState::WaitingSpace | JobState::Validating => {}
                        JobState::Queued | JobState::CancelRequested | JobState::Cancelling => return Ok(true),
                        _ => return Ok(false),
                    }
                    store::transition(c, &jid, JobState::Queued, "requeued", None)?;
                    Ok(true)
                })
            })
            .await?;
        if res {
            spawn_run(app.clone(), id);
        }
    }
    Ok(())
}

pub fn spawn_monitor_loop(app: &Arc<App>) -> tokio::task::JoinHandle<()> {
    let app = app.clone();
    tokio::spawn(async move {
        let mut was_active = false;
        loop {
            tokio::select! {
                _ = app.shutdown.cancelled() => break,
                _ = tokio::time::sleep(Duration::from_secs(1)) => {}
            }
            let active = app.jobs.running();
            if active > 0 {
                if !was_active {
                    app.monitor.clear_history();
                }
                let s = {
                    let app = app.clone();
                    tokio::task::spawn_blocking(move || app.monitor.sample(active)).await
                };
                if let Ok(s) = s {
                    app.emit(Event::Monitor(s));
                }
                was_active = true;
            } else if was_active {
                was_active = false;
                app.emit(Event::MonitorIdle);
            }
        }
    })
}

// --------------------------------------------------------------- execution

pub(crate) enum Fail {
    Cancelled,
    Error(AppError),
}

impl From<AppError> for Fail {
    fn from(e: AppError) -> Self {
        Fail::Error(e)
    }
}

impl From<std::io::Error> for Fail {
    fn from(e: std::io::Error) -> Self {
        if e.kind() == std::io::ErrorKind::Interrupted {
            Fail::Cancelled
        } else {
            Fail::Error(e.into())
        }
    }
}

pub(crate) type FResult<T> = Result<T, Fail>;

pub(crate) struct Ctx {
    pub(crate) app: Arc<App>,
    pub(crate) job: Job,
    pub(crate) cancel: CancellationToken,
    parts: Mutex<Vec<PathBuf>>,
    part_dirs: Mutex<Vec<PathBuf>>,
    commands: Mutex<Vec<String>>,
}

impl Ctx {
    pub(crate) fn param_str(&self, k: &str) -> Option<String> {
        self.job.params.get(k).and_then(Value::as_str).map(String::from)
    }

    pub(crate) fn threads(&self) -> u32 {
        self.job.params.get("threads").and_then(Value::as_u64).unwrap_or(1) as u32
    }

    pub(crate) fn flag(&self, k: &str) -> bool {
        self.job.params.get(k).and_then(Value::as_bool).unwrap_or(false)
    }

    pub(crate) fn track_dir(&self, d: &Path) {
        self.part_dirs
            .lock()
            .unwrap_or_else(|x| x.into_inner())
            .push(d.to_path_buf());
    }

    pub(crate) async fn update_exact_progress(&self, fraction: Option<f64>, bytes_written: u64) {
        let id = self.job.id.clone();
        if let Ok(Some(j)) = self
            .app
            .db
            .call(move |c| {
                store::update_progress(c, &id, None, ProgressKind::Exact, fraction, Some(bytes_written))?;
                store::get(c, &id)
            })
            .await
        {
            self.app.emit(Event::JobUpdated(j));
        }
    }

    fn part_for(&self, out: &Path) -> PathBuf {
        let p = part_path(out, &self.job.id);
        self.parts.lock().unwrap_or_else(|x| x.into_inner()).push(p.clone());
        p
    }

    /// `.<job>.part.<name>` — keeps the extension for tools that infer the
    /// output format from the file name (samtools fastq, bgzip).
    fn part_keep_ext(&self, out: &Path) -> PathBuf {
        let name = out
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        let short = self.job.id.get(..8).unwrap_or(&self.job.id);
        let p = out.with_file_name(format!(".{short}.part.{name}"));
        self.parts.lock().unwrap_or_else(|x| x.into_inner()).push(p.clone());
        p
    }

    pub(crate) async fn stage(&self, stage: &str, kind: ProgressKind, value: Option<f64>) {
        let (id, st) = (self.job.id.clone(), stage.to_string());
        if let Ok(Some(j)) = self
            .app
            .db
            .call(move |c| {
                store::update_progress(c, &id, Some(&st), kind, value, None)?;
                store::add_event(c, &id, None, None, &format!("stage:{st}"), None)?;
                store::get(c, &id)
            })
            .await
        {
            self.app.emit(Event::JobUpdated(j));
        }
    }

    pub(crate) async fn set_state(&self, to: JobState, code: &str) -> AppResult<()> {
        let (id, code) = (self.job.id.clone(), code.to_string());
        let j = self
            .app
            .db
            .call(move |c| store::transition(c, &id, to, &code, None))
            .await?;
        self.app.emit(Event::JobUpdated(j));
        Ok(())
    }

    /// Run tools with progress estimation from the input read position
    /// and the size of the files being written.
    pub(crate) async fn run_tools(
        &self,
        cmds: Vec<ToolCommand>,
        stage: &str,
        progress_input: Option<PathBuf>,
        watch: Vec<PathBuf>,
    ) -> FResult<RunOutput> {
        self.run_tools_stream(cmds, stage, progress_input, watch, None).await
    }

    pub(crate) async fn run_tools_stream(
        &self,
        cmds: Vec<ToolCommand>,
        stage: &str,
        progress_input: Option<PathBuf>,
        watch: Vec<PathBuf>,
        sink: Option<Box<dyn genome_tools::runner::StdoutSink>>,
    ) -> FResult<RunOutput> {
        let summary = pipeline_summary(&cmds);
        {
            let joined = {
                let mut all = self.commands.lock().unwrap_or_else(|x| x.into_inner());
                all.push(summary);
                all.join("\n")
            };
            let engines = self.app.engines.read().await;
            let tools = json!({
                "samtools":{"version":engines.samtools.version},
                "minimap2":{"version":engines.minimap2.version},
                "bcftools":{"version":engines.bcftools.version},
                "bgzip":{"version":engines.bgzip.version},
                "tabix":{"version":engines.tabix.version}
            });
            drop(engines);
            let id = self.job.id.clone();
            let _ = self
                .app
                .db
                .call(move |c| store::set_command(c, &id, &joined, &tools))
                .await;
        }
        self.stage(stage, self.job.progress_kind, None).await;
        let mut redact: Vec<String> = cmds
            .iter()
            .flat_map(|c| c.args.iter().map(|a| a.to_string_lossy().to_string()))
            .filter(|a| Path::new(a).is_absolute())
            .collect();
        redact.sort_by_key(|s| std::cmp::Reverse(s.len()));
        let pids: Arc<Mutex<Vec<u32>>> = Default::default();
        let pids2 = pids.clone();
        let app = self.app.clone();
        let job_id = self.job.id.clone();
        let input_size = progress_input
            .as_ref()
            .and_then(|p| std::fs::metadata(p).ok())
            .map(|m| m.len())
            .unwrap_or(0);
        let ticker_stop = CancellationToken::new();
        let ticker = {
            let stop = ticker_stop.clone();
            let pids = pids.clone();
            let app = self.app.clone();
            let job_id = self.job.id.clone();
            let stage = stage.to_string();
            tokio::spawn(async move {
                loop {
                    tokio::select! {
                        _ = stop.cancelled() => break,
                        _ = tokio::time::sleep(Duration::from_millis(1500)) => {}
                    }
                    let first = pids.lock().unwrap_or_else(|x| x.into_inner()).first().copied();
                    let fraction = match (first, &progress_input) {
                        (Some(pid), Some(inp)) if input_size > 0 => app.monitor.input_progress(pid, inp, input_size),
                        _ => None,
                    };
                    let written: u64 = watch
                        .iter()
                        .filter_map(|p| std::fs::metadata(p).ok())
                        .map(|m| m.len())
                        .sum();
                    let (id, st) = (job_id.clone(), stage.clone());
                    let kind = if fraction.is_some() {
                        ProgressKind::Estimated
                    } else {
                        ProgressKind::Unsupported
                    };
                    if let Ok(Some(j)) = app
                        .db
                        .call(move |c| {
                            store::update_progress(c, &id, Some(&st), kind, fraction, Some(written))?;
                            store::get(c, &id)
                        })
                        .await
                    {
                        app.emit(Event::JobUpdated(j));
                    }
                }
            })
        };
        let res = genome_tools::runner::run_with_stdout(
            cmds,
            self.cancel.clone(),
            redact,
            move |p| {
                app.monitor.register_job(&job_id, p.clone());
                *pids2.lock().unwrap_or_else(|x| x.into_inner()) = p;
            },
            sink,
        )
        .await;
        ticker_stop.cancel();
        let _ = ticker.await;
        self.app.monitor.unregister_job(&self.job.id);
        match res {
            Ok(out) => {
                if out.success() {
                    Ok(out)
                } else {
                    Err(Fail::Error(
                        AppError::new(ErrorCode::EngineFailed).with_detail(format!("exit code {}", out.code)),
                    ))
                }
            }
            Err(RunError::Cancelled { .. }) => Err(Fail::Cancelled),
            Err(RunError::InvalidOutput) => Err(Fail::Error(AppError::new(ErrorCode::ChecksumFailed))),
            Err(e) => Err(Fail::Error(
                AppError::new(ErrorCode::EngineFailed).with_detail(e.to_string()),
            )),
        }
    }

    // Check and close cancellation under the same database lock used by
    // cancel(). A cancelled job must never publish new files afterwards.
    pub(crate) async fn begin_publish(&self) -> FResult<()> {
        self.check_cancel()?;
        let id = self.job.id.clone();
        let claimed = self
            .app
            .db
            .call(move |c| {
                let j = store::get(c, &id)?.ok_or_else(AppError::not_found)?;
                if j.state != JobState::Verifying {
                    return Ok(None);
                }
                store::update_progress(c, &id, Some("publishing"), ProgressKind::Unsupported, None, None)?;
                store::get(c, &id)
            })
            .await?;
        if let Some(job) = claimed {
            self.app.emit(Event::JobUpdated(job));
            Ok(())
        } else {
            Err(Fail::Cancelled)
        }
    }

    pub(crate) fn check_cancel(&self) -> FResult<()> {
        if self.cancel.is_cancelled() {
            Err(Fail::Cancelled)
        } else {
            Ok(())
        }
    }
}

/// Move `part` to `final_path` without ever overwriting an existing file.
pub(crate) fn finalize(part: &Path, final_path: &Path) -> AppResult<()> {
    if final_path.exists() {
        return Err(AppError::new(ErrorCode::OutputExists).with_detail(redact_path(final_path)));
    }
    tempfile::TempPath::try_from_path(part)?
        .persist_noclobber(final_path)
        .map_err(|e| {
            if e.error.kind() == std::io::ErrorKind::AlreadyExists {
                AppError::new(ErrorCode::OutputExists)
            } else {
                AppError::from(e.error)
            }
        })
}

/// Keep the original handles alive until the full set is published. Never
/// deliberately unlink another writer's replacement on a later conflict.
fn rollback_output(path: &Path, original: &same_file::Handle) {
    let Ok(entry) = std::fs::symlink_metadata(path) else {
        return;
    };
    if entry.is_file() && same_file::Handle::from_path(path).is_ok_and(|current| current == *original) {
        let _ = std::fs::remove_file(path);
    }
}

pub(crate) fn publish_batch(files: &[(&Path, &Path)]) -> AppResult<()> {
    let originals = files
        .iter()
        .map(|(part, _)| same_file::Handle::from_path(part))
        .collect::<std::io::Result<Vec<_>>>()?;
    for (i, (part, dest)) in files.iter().enumerate() {
        if let Err(err) = finalize(part, dest) {
            for ((_, published), handle) in files[..i].iter().zip(&originals) {
                rollback_output(published, handle);
            }
            return Err(err);
        }
    }
    Ok(())
}

// A database connection's mutex is local to this process. Reserve the SQLite
// writer before reading the state so another connection cannot cancel between
// that read and the event. No filesystem work belongs inside this closure.
fn job_write<T>(
    conn: &mut rusqlite::Connection,
    id: &str,
    update: impl FnOnce(&rusqlite::Connection, Job) -> AppResult<T>,
) -> AppResult<T> {
    let tx = conn
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .map_err(AppError::internal)?;
    let job = store::get(&tx, id)?.ok_or_else(AppError::not_found)?;
    let result = update(&tx, job)?;
    tx.commit().map_err(AppError::internal)?;
    Ok(result)
}

/// Only the worker that claims a queued row may execute it. A duplicate
/// dispatch must not remove the token of an already running worker.
fn claim_run(conn: &mut rusqlite::Connection, id: &str, skipped: bool) -> AppResult<Option<Job>> {
    job_write(conn, id, |c, pending| {
        if pending.state.is_terminal() {
            return Ok(Some(pending));
        }
        let cancelling = matches!(pending.state, JobState::CancelRequested | JobState::Cancelling);
        if pending.state != JobState::Queued && (!cancelling || pending.started_at.is_some()) {
            return Ok(None);
        }
        if skipped || cancelling {
            if !cancelling {
                store::transition(c, id, JobState::CancelRequested, "cancel_requested", None)?;
            }
            if pending.kind == JobKind::ReferenceImport {
                reference_import::mark_failed(c, &pending)?;
            }
            store::transition(c, id, JobState::Cancelled, "cancelled_before_start", None).map(Some)
        } else {
            store::transition(c, id, JobState::Running, "started", None).map(Some)
        }
    })
}

fn finish_unsuccessful(conn: &mut rusqlite::Connection, id: &str, failure: Fail) -> AppResult<Job> {
    job_write(conn, id, |c, job| {
        if job.state.is_terminal() {
            return Ok(job);
        }
        let cancelling = matches!(job.state, JobState::CancelRequested | JobState::Cancelling);
        if let Fail::Error(e) = failure {
            // A committed cancellation takes precedence over a late read
            // error even if the cancellation signal has not reached us.
            if !cancelling
                || !(job.kind.is_pack_task()
                    || matches!(
                        job.kind,
                        JobKind::ReferenceImport | JobKind::Sha256 | JobKind::Quickcheck
                    ))
            {
                let code = e.code.as_str();
                let msg = format!("{} / {}", e.message_zh, e.message_en);
                store::set_error(c, id, code, &msg)?;
                return store::transition(c, id, JobState::Failed, "failed", Some(json!({"code": code})));
            }
        }
        if !cancelling {
            store::transition(c, id, JobState::CancelRequested, "cancel_requested", None)?;
        }
        if job.state != JobState::Cancelling {
            store::transition(c, id, JobState::Cancelling, "cleaning_up", None)?;
        }
        store::transition(c, id, JobState::Cancelled, "cancelled", None)
    })
}

fn spawn_run(app: Arc<App>, id: String) {
    tokio::spawn(async move {
        if let Err(e) = run(app, id.clone()).await {
            tracing::error!(job = %id, code = %e.code.as_str(), "job runner failed");
        }
    });
}

async fn run(app: Arc<App>, id: String) -> AppResult<()> {
    let token = app.jobs.token(&id);
    let job = get(&app, &id).await?;
    if matches!(job.state, JobState::CancelRequested | JobState::Cancelling) {
        token.cancel();
    }
    // Queue large reference indexes before taking a CPU slot. Waiting jobs
    // stay cancellable and do not consume other conversions' slots.
    let realign = if matches!(job.kind, JobKind::Realign | JobKind::ReadsCram) {
        tokio::select! {
            guard=app.jobs.realign.lock()=>Some(guard),
            _=token.cancelled()=>None,
        }
    } else {
        None
    };
    let sem = if job.kind.is_cpu_heavy() {
        app.jobs.cpu.clone()
    } else {
        app.jobs.io.clone()
    };
    let permit = tokio::select! {
        p = sem.acquire() => Some(p),
        _ = token.cancelled() => None,
    };
    // The queue check and start transition must share the database lock.
    // A cancellation while waiting for the CPU/index slot must not strand a
    // job in cancel_requested or start work after a user cancelled.
    let jid = id.clone();
    let skipped = permit.is_none() || token.is_cancelled();
    let Some(job) = app.db.call(move |c| claim_run(c, &jid, skipped)).await? else {
        return Ok(());
    };
    app.emit(Event::JobUpdated(job.clone()));
    if job.state != JobState::Running {
        if job.kind == JobKind::ReferenceImport {
            app.emit(Event::ReferencesChanged);
        }
        app.jobs.forget(&id);
        return Ok(());
    }
    app.jobs.running.fetch_add(1, Ordering::Relaxed);

    let ctx = Ctx {
        app: app.clone(),
        job,
        cancel: token,
        parts: Mutex::new(vec![]),
        part_dirs: Mutex::new(vec![]),
        commands: Mutex::new(vec![]),
    };
    let result = execute(&ctx).await;
    let result = if ctx.job.kind.is_pack_task() && result.is_err() && ctx.cancel.is_cancelled() {
        Err(Fail::Cancelled)
    } else {
        result
    };
    app.jobs.running.fetch_sub(1, Ordering::Relaxed);
    drop(permit);
    drop(realign);

    // Remove this job's temporary files and directories (never anything else).
    for p in ctx.parts.lock().unwrap_or_else(|x| x.into_inner()).iter() {
        if p.exists() {
            let _ = std::fs::remove_file(p);
        }
    }
    for d in ctx.part_dirs.lock().unwrap_or_else(|x| x.into_inner()).iter() {
        if d.is_dir() {
            let _ = std::fs::remove_dir_all(d);
        }
    }
    let jid = id.clone();
    let checking = matches!(ctx.job.kind, JobKind::Sha256 | JobKind::Quickcheck);
    // Successful checks publish their file status and job outcome together.
    // On a failed commit, reuse the normal failure handling below.
    let result = match result {
        Ok(value) if checking => {
            let key = id.clone();
            match app.db.call(move |c| store::complete_check(c, &key, &value)).await {
                Ok(done) => {
                    if done.state == JobState::Completed {
                        app.emit(Event::FilesChanged);
                    }
                    app.emit(Event::JobUpdated(done));
                    app.jobs.forget(&id);
                    return Ok(());
                }
                Err(e) if e.code == ErrorCode::Conflict => Err(Fail::Error(crate::files::registration_changed())),
                Err(e) => Err(Fail::Error(e)),
            }
        }
        other => other,
    };
    let final_job = match result {
        Ok(res) => {
            app.db
                .call(move |c| {
                    store::set_result(c, &jid, &res)?;
                    store::update_progress(c, &jid, Some("done"), ProgressKind::Exact, Some(1.0), None)?;
                    let j = store::get(c, &jid)?.ok_or_else(AppError::not_found)?;
                    if j.state == JobState::CancelRequested {
                        // finished before the cancel could take effect
                        store::transition(c, &jid, JobState::Cancelled, "finished_after_cancel", None)
                    } else {
                        store::transition(c, &jid, JobState::Completed, "completed", None)
                    }
                })
                .await?
        }
        Err(failure) => app.db.call(move |c| finish_unsuccessful(c, &jid, failure)).await?,
    };
    if final_job.kind == JobKind::Sha256 && final_job.error_code.as_deref() == Some("CONFLICT") {
        app.emit(Event::FilesChanged);
    }
    app.emit(Event::JobUpdated(final_job));
    app.jobs.forget(&id);
    Ok(())
}

async fn execute_vcf(ctx: &Ctx, f: &FileRecord) -> FResult<Value> {
    use genome_tools::bcftools;
    let app = &ctx.app;
    let input = app.policy.check_existing(Path::new(&f.path))?;
    let engine = crate::vcf::engine(app).await?;
    ctx.check_cancel()?;
    if ctx.job.kind == JobKind::VcfStats {
        let out = ctx
            .run_tools(
                vec![bcftools::stats(&engine, &input)],
                "computing_stats",
                Some(input),
                vec![],
            )
            .await?;
        let summary = bcftools::parse_stats(&out.stdout_text())
            .ok_or_else(|| AppError::new(ErrorCode::EngineFailed).with_detail("Invalid BCFtools statistics"))?;
        ctx.check_cancel()?;
        let v = json!(summary);
        let (fid, saved) = (f.id.clone(), v.clone());
        app.db
            .call(move |c| {
                genome_storage::files::merge_stats(
                    c,
                    &fid,
                    "vcf",
                    json!({"computed_at": crate::now(), "tool": "bcftools stats", "data": saved}),
                )
            })
            .await?;
        app.emit(Event::FilesChanged);
        return Ok(v);
    }
    let options: bcftools::VcfOptions =
        serde_json::from_value(ctx.job.params["vcf_options"].clone()).map_err(|e| AppError::internal(e.to_string()))?;
    crate::vcf::validate_options(&options)?;
    let out = PathBuf::from(
        ctx.job
            .output_path
            .as_deref()
            .ok_or_else(|| AppError::internal("VCF output"))?,
    );
    app.policy.check_new_file(&out)?;
    let indexed =
        f.format == FileFormat::VcfGz && f.bgzf && crate::files::find_index(&input, FileFormat::VcfGz).is_some();
    let part = ctx.part_keep_ext(&out);
    ctx.run_tools(
        vec![options.filter(&engine, &input, &part, ctx.threads(), indexed)],
        "filtering",
        Some(input),
        vec![part.clone()],
    )
    .await?;
    ctx.check_cancel()?;
    ctx.set_state(JobState::Verifying, "verifying").await?;
    // O(1) BGZF EOF check catches truncated writes without rescanning the whole file.
    let eof_ok = genome_core::format::has_bgzf_eof(&part).map_err(AppError::from)?;
    if !eof_ok {
        return Err(Fail::Error(
            AppError::new(ErrorCode::EngineFailed).with_detail("Truncated or invalid BGZF VCF output"),
        ));
    }
    ctx.run_tools(vec![bcftools::view_header(&engine, &part)], "verifying", None, vec![])
        .await?;
    let index = if ctx.flag("create_index") {
        let idx = app
            .policy
            .check_new_file(Path::new(&format!("{}.csi", out.display())))?;
        let ipart = ctx.part_for(&idx);
        ctx.run_tools(
            vec![bcftools::index(&engine, &part, &ipart)],
            "indexing",
            Some(part.clone()),
            vec![ipart.clone()],
        )
        .await?;
        Some((ipart, idx))
    } else {
        None
    };
    ctx.check_cancel()?;
    finalize(&part, &out)?;
    if let Some((ipart, idx)) = &index {
        if let Err(e) = finalize(ipart, idx) {
            // This output was just created by this job; the source is untouched.
            let _ = std::fs::remove_file(&out);
            return Err(e.into());
        }
    }
    let record = crate::files::register(app, &out.to_string_lossy(), false).await?;
    app.emit(Event::FilesChanged);
    Ok(
        json!({"output": redact_path(&out), "file_id": record.id, "verified": true, "index": index.map(|(_, p)| redact_path(&p))}),
    )
}

async fn execute(ctx: &Ctx) -> FResult<Value> {
    let app = &ctx.app;
    let kind = ctx.job.kind;
    if kind == JobKind::ClinvarUpdate {
        return crate::clinvar::update::execute(ctx).await;
    }
    if kind == JobKind::GencodeUpdate {
        return crate::genes::gencode::execute(ctx).await;
    }
    if kind == JobKind::GeneImport {
        return crate::genes::import(ctx).await;
    }
    if kind == JobKind::ClinvarImport {
        let path = app.policy.check_existing(Path::new(
            &ctx.param_str("source_path").ok_or_else(AppError::not_found)?,
        ))?;
        ctx.stage("ClinVar SHA-256", ProgressKind::Exact, Some(0.)).await;
        let expected = ctx.param_str("expected").ok_or_else(AppError::not_found)?;
        let sha = hash_file(ctx, &path, HashAlgo::Sha256).await?;
        if (if expected.len() == 32 {
            hash_file(ctx, &path, HashAlgo::Md5).await?
        } else {
            sha.clone()
        }) != expected
        {
            return Err(AppError::new(ErrorCode::ChecksumFailed).into());
        }
        return crate::clinvar::import(ctx, path, sha).await;
    }
    if kind == JobKind::PackVerify {
        return verify::execute(ctx).await;
    }
    if kind == JobKind::InstrumentZip {
        return folder::execute(ctx).await;
    }
    if kind == JobKind::ReferenceImport {
        return reference_import::execute(ctx).await;
    }
    if kind == JobKind::ToolInstall {
        return crate::tools::execute_install(ctx).await;
    }
    if kind == JobKind::ToolRun {
        return crate::tools::execute_run(ctx).await;
    }
    let file_id = ctx
        .param_str("file_id")
        .ok_or_else(|| AppError::invalid("缺少文件", "missing file"))?;
    let f = crate::files::get(app, &file_id).await?;
    let input = crate::files::registered_path(app, Path::new(&f.path))?;
    if matches!(kind, JobKind::ReadsZip | JobKind::ReadsCram) {
        return crate::transform::reads::execute(ctx, &f).await;
    }
    if kind == JobKind::Realign {
        return crate::transform::realign::execute(ctx, input).await;
    }
    if matches!(kind, JobKind::VcfNormalize | JobKind::VcfLiftover) {
        return crate::transform::execute(ctx, input).await;
    }
    if kind == JobKind::ClinvarAnnotate {
        let output = app.policy.check_new_file(Path::new(
            ctx.job.output_path.as_deref().ok_or_else(AppError::not_found)?,
        ))?;
        return crate::clinvar::batch::execute(ctx, input, output).await;
    }
    if matches!(kind, JobKind::VcfStats | JobKind::VcfFilter) {
        return execute_vcf(ctx, &f).await;
    }
    // Whole-file hashing is a local byte operation and does not require
    // any of the optional analysis tools. Never attach a digest to stale
    // registration metadata if the file changed while it was being read.
    if kind == JobKind::Sha256 {
        ctx.stage("hashing", ProgressKind::Exact, Some(0.0)).await;
        let source = delivery::Input::open(ctx, &f)?;
        let hex = hash_open(ctx, source.reader()?, HashAlgo::Sha256).await?;
        ctx.check_cancel()?;
        source.verify(ctx, &f)?;
        return Ok(delivery::digest_result(&hex));
    }
    let tools = app.tools().await?;
    let threads = ctx.threads();
    let reference = ctx.param_str("reference_path").map(PathBuf::from);
    let output = ctx
        .job
        .output_path
        .as_ref()
        .map(|v| app.policy.check_new_file(Path::new(v)))
        .transpose()?;

    match kind {
        JobKind::Quickcheck => {
            crate::genome::local_hts_path(&input)?;
            let source = delivery::Input::open(ctx, &f)?;
            let r = genome_tools::run(
                vec![tools.quickcheck(&input)],
                ctx.cancel.clone(),
                vec![f.path.clone()],
                |_| {},
            )
            .await;
            let out = match r {
                Ok(o) => o,
                Err(RunError::Cancelled { .. }) => return Err(Fail::Cancelled),
                Err(e) => return Err(AppError::new(ErrorCode::EngineFailed).with_detail(e.to_string()).into()),
            };
            let passed = out.success();
            ctx.check_cancel()?;
            source.verify(ctx, &f)?;
            Ok(delivery::quick_result(passed, Some(i64::from(out.code))))
        }
        JobKind::Index | JobKind::Faidx => {
            let idx = output.clone().ok_or_else(|| AppError::internal("index path"))?;
            match f.format {
                FileFormat::Bam | FileFormat::Cram => {
                    let part = ctx.part_for(&idx);
                    ctx.run_tools(
                        vec![tools.index(&input, &part, ctx.flag("csi"), threads)],
                        "indexing",
                        Some(input.clone()),
                        vec![part.clone()],
                    )
                    .await?;
                    finalize(&part, &idx)?;
                }
                FileFormat::VcfGz => {
                    let bcftools_path = crate::vcf::engine(app).await.ok();
                    if let Some(bcftools_path) = bcftools_path {
                        let part = ctx.part_for(&idx);
                        ctx.run_tools(
                            vec![genome_tools::bcftools::index_tbi(&bcftools_path, &input, &part)],
                            "indexing",
                            Some(input.clone()),
                            vec![part.clone()],
                        )
                        .await?;
                        finalize(&part, &idx)?;
                    } else {
                        let cmd = tools
                            .tabix_vcf(&input)
                            .ok_or_else(|| AppError::new(ErrorCode::EngineNotFound).with_detail("tabix"))?;
                        // `plan()` rejected any pre-existing index, so removing it on failure is safe.
                        let res = ctx.run_tools(vec![cmd], "indexing", Some(input.clone()), vec![]).await;
                        if res.is_err() && idx.exists() {
                            let _ = std::fs::remove_file(&idx);
                        }
                        res?;
                    }
                }
                _ => {
                    let fai_part = ctx.part_for(&idx);
                    let gzi_pair = if f.format == FileFormat::FastaGz {
                        let gzi = PathBuf::from(format!("{}.gzi", input.to_string_lossy()));
                        let gzi_part = ctx.part_for(&gzi);
                        Some((gzi_part, gzi))
                    } else {
                        None
                    };
                    let mut watch = vec![fai_part.clone()];
                    if let Some((gp, _)) = &gzi_pair {
                        watch.push(gp.clone());
                    }
                    ctx.run_tools(
                        vec![tools.faidx_to(&input, &fai_part, gzi_pair.as_ref().map(|(gp, _)| gp.as_path()))],
                        "indexing",
                        Some(input.clone()),
                        watch,
                    )
                    .await?;
                    ctx.check_cancel()?;
                    finalize(&fai_part, &idx)?;
                    if let Some((gp, gzi)) = &gzi_pair {
                        if let Err(e) = finalize(gp, gzi) {
                            let _ = std::fs::remove_file(&idx);
                            return Err(e.into());
                        }
                    }
                }
            }
            let (fid, ip) = (f.id.clone(), idx.to_string_lossy().to_string());
            app.db
                .call(move |c| genome_storage::files::set_index_path(c, &fid, Some(&ip)))
                .await?;
            app.emit(Event::FilesChanged);
            Ok(json!({"index": redact_path(&idx)}))
        }
        JobKind::CramToBam | JobKind::BamToCram | JobKind::BamToSam | JobKind::SamToBam => {
            let source = integrity::preflight(ctx, &tools, &f, &input).await?;
            let out = output.ok_or_else(|| AppError::internal("output path"))?;
            let part = ctx.part_for(&out);
            // Deleted on drop. The header can name the sample, keep it private.
            let header = if kind == JobKind::BamToCram {
                Some(cram_header(ctx, &tools, &input).await?)
            } else {
                None
            };
            let cmds = match (kind, &header) {
                (JobKind::CramToBam, _) => vec![tools.cram_to_bam(
                    &input,
                    reference
                        .as_deref()
                        .ok_or_else(|| AppError::new(ErrorCode::ReferenceMissing))?,
                    &part,
                    threads,
                )],
                (JobKind::BamToCram, Some(header)) => tools.to_cram(
                    &input,
                    reference
                        .as_deref()
                        .ok_or_else(|| AppError::new(ErrorCode::ReferenceMissing))?,
                    header.path(),
                    &part,
                    threads,
                ),
                (JobKind::BamToSam, _) => vec![tools.to_sam(&input, reference.as_deref(), &part, threads)],
                _ => vec![tools.sam_to_bam(&input, &part, threads)],
            };
            let checkpoint = if ctx.job.params["checkpoint_id"].is_string() {
                Some(
                    checkpoint::convert(
                        ctx,
                        &tools,
                        &input,
                        reference
                            .as_deref()
                            .ok_or_else(|| AppError::new(ErrorCode::ReferenceMissing))?,
                        header.as_ref().map(|h| h.path()),
                        &part,
                    )
                    .await?,
                )
            } else {
                ctx.run_tools(cmds, "converting", Some(input.clone()), vec![part.clone()])
                    .await?;
                None
            };
            ctx.check_cancel()?;
            ctx.set_state(JobState::Verifying, "verifying").await?;
            if ctx.flag("quickcheck_after") {
                ctx.run_tools(vec![tools.quickcheck(&part)], "quickcheck", None, vec![])
                    .await?;
            }
            let records = integrity::compare(ctx, &tools, &input, &part, reference.as_deref()).await?;
            let mut staged_index = None;
            let mut result = json!({"output": redact_path(&out), "bytes": std::fs::metadata(&part).map(|m| m.len()).unwrap_or(0), "quickcheck": ctx.flag("quickcheck_after")});
            result["verified_records"] = json!(records);
            let sorted = f.sort_order.as_deref() == Some("coordinate");
            if ctx.flag("create_index") && matches!(kind, JobKind::CramToBam | JobKind::BamToCram | JobKind::SamToBam) {
                if sorted {
                    let max_len = f
                        .header
                        .as_ref()
                        .map(|h| h.sequences.iter().map(|s| s.length).max().unwrap_or(0))
                        .unwrap_or(0);
                    let csi = kind != JobKind::BamToCram && needs_csi(max_len);
                    let ext = if kind == JobKind::BamToCram {
                        ".crai"
                    } else if csi {
                        ".csi"
                    } else {
                        ".bai"
                    };
                    let idx = PathBuf::from(format!("{}{ext}", out.to_string_lossy()));
                    if idx.exists() {
                        return Err(AppError::new(ErrorCode::OutputExists).into());
                    }
                    let ipart = ctx.part_for(&idx);
                    ctx.run_tools(
                        vec![tools.index(&part, &ipart, csi, threads)],
                        "indexing",
                        Some(part.clone()),
                        vec![ipart.clone()],
                    )
                    .await?;
                    result["index"] = json!(redact_path(&idx));
                    staged_index = Some((ipart, idx));
                } else {
                    result["index_skipped"] = json!("input is not coordinate-sorted");
                }
            }
            ctx.check_cancel()?;
            let mut batch = vec![(part.as_path(), out.as_path())];
            if let Some((temp, index)) = &staged_index {
                batch.push((temp.as_path(), index.as_path()));
            }
            source.verify(ctx, &f)?;
            ctx.begin_publish().await?;
            publish_batch(&batch)?;
            if let Some(cp) = checkpoint {
                result["checkpoint"] =
                    json!({"reused":cp.reused,"total":cp.total,"records":records,"cleaned":cp.clear().is_ok()});
            }
            // Register the new output so it appears in the file list.
            // (registration also matches it against verified references)
            if let Ok(rec) = crate::files::register(app, &out.to_string_lossy(), false).await {
                result["output_file_id"] = json!(rec.id);
            }
            Ok(result)
        }
        JobKind::ToFastq => {
            let source = integrity::preflight(ctx, &tools, &f, &input).await?;
            let outs: Vec<PathBuf> = ctx
                .job
                .params
                .get("outputs")
                .and_then(Value::as_array)
                .map(|a| a.iter().filter_map(Value::as_str).map(PathBuf::from).collect())
                .unwrap_or_default();
            if outs.len() != 4 {
                return Err(AppError::internal("fastq outputs").into());
            }
            for o in &outs {
                app.policy.check_new_file(o)?;
            }
            let parts: Vec<PathBuf> = outs.iter().map(|o| ctx.part_keep_ext(o)).collect();
            let fq = FastqOutputs {
                r1: parts[0].clone(),
                r2: parts[1].clone(),
                other: parts[2].clone(),
                singleton: parts[3].clone(),
            };
            let storage: StorageSettings = app.get_setting(KEY_STORAGE).await?;
            let dir = if !storage.temp_dir.trim().is_empty() {
                let p = app.policy.check_existing(Path::new(storage.temp_dir.trim()))?;
                if !p.is_dir() {
                    return Err(AppError::invalid("临时目录不是文件夹", "Temporary directory is not a folder").into());
                }
                p
            } else {
                outs[0].parent().unwrap_or(Path::new(".")).to_path_buf()
            };
            let short = ctx.job.id.get(..8).unwrap_or(&ctx.job.id).to_string();
            let tmp_prefix = dir.join(format!(".{short}.collate"));
            let out = ctx
                .run_tools(
                    tools.to_fastq(&input, reference.as_deref(), &fq, &tmp_prefix, threads),
                    "extracting_fastq",
                    Some(input.clone()),
                    parts.clone(),
                )
                .await;
            // collate temp files
            if let Ok(rd) = std::fs::read_dir(&dir) {
                for e in rd.flatten() {
                    if e.file_name()
                        .to_string_lossy()
                        .starts_with(&format!(".{short}.collate"))
                    {
                        let _ = std::fs::remove_file(e.path());
                    }
                }
            }
            let out = out?;
            ctx.check_cancel()?;
            ctx.set_state(JobState::Verifying, "verifying").await?;
            source.verify(ctx, &f)?;
            ctx.begin_publish().await?;
            publish_batch(
                &parts
                    .iter()
                    .zip(&outs)
                    .map(|(p, o)| (p.as_path(), o.as_path()))
                    .collect::<Vec<_>>(),
            )?;
            let processed = out.stderr_tail.iter().find_map(|l| {
                l.split("processed ")
                    .nth(1)
                    .and_then(|r| r.split_whitespace().next())
                    .and_then(|n| n.parse::<u64>().ok())
            });
            for o in &outs[..2] {
                let _ = crate::files::register(app, &o.to_string_lossy(), false).await;
            }
            Ok(json!({
                "outputs": outs.iter().map(|o| json!({"name": redact_path(o), "bytes": std::fs::metadata(o).map(|m| m.len()).unwrap_or(0)})).collect::<Vec<_>>(),
                "reads_processed": processed,
                "note_zh": "FASTQ 由比对文件重建，无法恢复原始仪器元数据或已丢失的质量值",
                "note_en": "FASTQ rebuilt from alignments; original instrument metadata/qualities lost earlier cannot be restored",
            }))
        }
        JobKind::VcfBgzip => {
            let out = output.ok_or_else(|| AppError::internal("output path"))?;
            let part = ctx.part_keep_ext(&out);
            let cmds = tools
                .vcf_to_bgzf(&input, f.format == FileFormat::VcfGz, &part, threads)
                .ok_or_else(|| AppError::new(ErrorCode::EngineNotFound).with_detail("bgzip"))?;
            ctx.run_tools(cmds, "compressing", Some(input.clone()), vec![part.clone()])
                .await?;
            ctx.set_state(JobState::Verifying, "verifying").await?;
            finalize(&part, &out)?;
            let mut result = json!({"output": redact_path(&out)});
            if ctx.flag("create_index") {
                let idx = PathBuf::from(format!("{}.tbi", out.to_string_lossy()));
                let bcftools_path = crate::vcf::engine(app).await.ok();
                if let Some(bcftools_path) = bcftools_path {
                    let ipart = ctx.part_for(&idx);
                    ctx.run_tools(
                        vec![genome_tools::bcftools::index_tbi(&bcftools_path, &out, &ipart)],
                        "indexing",
                        None,
                        vec![ipart.clone()],
                    )
                    .await?;
                    finalize(&ipart, &idx)?;
                    result["index"] = json!(redact_path(&idx));
                } else if let Some(cmd) = tools.tabix_vcf(&out) {
                    let existed = idx.exists();
                    let res = ctx.run_tools(vec![cmd], "indexing", None, vec![]).await;
                    if res.is_err() && !existed && idx.exists() {
                        let _ = std::fs::remove_file(&idx);
                    }
                    res?;
                    result["index"] = json!(redact_path(&idx));
                }
            }
            if let Ok(rec) = crate::files::register(app, &out.to_string_lossy(), false).await {
                result["output_file_id"] = json!(rec.id);
            }
            Ok(result)
        }
        JobKind::Flagstat => {
            let out = ctx
                .run_tools(
                    tools.flagstat(&input, reference.as_deref(), threads),
                    "counting",
                    Some(input.clone()),
                    vec![],
                )
                .await?;
            let v: Value = serde_json::from_str(&out.stdout_text())
                .map_err(|e| AppError::new(ErrorCode::EngineFailed).with_detail(e.to_string()))?;
            let (fid, v2) = (f.id.clone(), v.clone());
            app.db
                .call(move |c| {
                    genome_storage::files::merge_stats(
                        c,
                        &fid,
                        "flagstat",
                        json!({"computed_at": crate::now(), "tool": "samtools flagstat", "data": v2}),
                    )
                })
                .await?;
            app.emit(Event::FilesChanged);
            Ok(v)
        }
        JobKind::Stats => {
            let out = ctx
                .run_tools(
                    vec![tools.stats(&input, reference.as_deref(), threads)],
                    "computing_stats",
                    Some(input.clone()),
                    vec![],
                )
                .await?;
            let text = out.stdout_text();
            let sn = parse_stats_sn(&text);
            if sn.is_empty() || out.stdout.len() >= 64 << 20 {
                return Err(AppError::new(ErrorCode::EngineFailed).into());
            }
            let mut v = json!(sn);
            v["depth_bins"] = json!(genome_tools::samtools::depth_bins(&text));
            // Results without this field counted duplicates in the bins.
            v["depth_filter"] = json!(genome_tools::samtools::STATS_FILTER);
            let (fid, v2) = (f.id.clone(), json!(sn));
            app.db
                .call(move |c| {
                    genome_storage::files::merge_stats(
                        c,
                        &fid,
                        "stats",
                        json!({
                            "computed_at": crate::now(), "tool": "samtools stats", "data": v2,
                            "filter": genome_tools::samtools::STATS_FILTER
                        }),
                    )
                })
                .await?;
            app.emit(Event::FilesChanged);
            Ok(v)
        }
        JobKind::Coverage => {
            let out = ctx
                .run_tools(
                    vec![tools.coverage(&input, reference.as_deref())],
                    "computing_coverage",
                    Some(input.clone()),
                    vec![],
                )
                .await?;
            let summary = parse_coverage(&out.stdout_text())
                .ok_or_else(|| AppError::new(ErrorCode::EngineFailed).with_detail("empty coverage output"))?;
            if out.stdout.len() >= 64 << 20
                || f.header.as_ref().is_some_and(|header| {
                    let lengths: HashMap<_, _> = header.sequences.iter().map(|r| (&r.name, r.length)).collect();
                    !lengths.is_empty()
                        && (summary.rows.len() != lengths.len()
                            || summary.rows.iter().any(|r| lengths.get(&r.name) != Some(&r.end)))
                })
            {
                return Err(AppError::new(ErrorCode::EngineFailed)
                    .with_messages("覆盖度字典不完整，请检查文件", "Incomplete coverage dictionary")
                    .into());
            }
            let v = serde_json::to_value(&summary).map_err(AppError::from)?;
            let (fid, jid, depth, v2) = (f.id.clone(), ctx.job.id.clone(), summary.mean_depth, v.clone());
            app.db
                .call(move |c| {
                    genome_storage::files::set_computed_depth(c, &fid, depth, &jid)?;
                    genome_storage::files::merge_stats(
                        c,
                        &fid,
                        "coverage",
                        json!({"computed_at": crate::now(), "tool": "samtools coverage", "data": v2}),
                    )
                })
                .await?;
            app.emit(Event::FilesChanged);
            Ok(v)
        }
        JobKind::Sha256
        | JobKind::ReferenceImport
        | JobKind::Extract
        | JobKind::PackVerify
        | JobKind::InstrumentZip
        | JobKind::Realign
        | JobKind::ReadsZip
        | JobKind::ReadsCram
        | JobKind::VcfNormalize
        | JobKind::VcfLiftover
        | JobKind::VcfStats
        | JobKind::VcfFilter
        | JobKind::ToolRun
        | JobKind::ClinvarUpdate
        | JobKind::ClinvarAnnotate
        | JobKind::GencodeUpdate
        | JobKind::GeneImport
        | JobKind::ClinvarImport
        | JobKind::ToolInstall => Err(AppError::internal("unreachable").into()),
    }
}

#[derive(Clone, Copy)]
pub(crate) enum HashAlgo {
    Sha256,
    Md5,
}

/// Stream-hash a file with exact progress and cancellation.
pub(crate) async fn hash_file(ctx: &Ctx, path: &Path, algo: HashAlgo) -> FResult<String> {
    hash_open(ctx, tokio::fs::File::open(path).await?.into_std().await, algo).await
}

/// Read the same handle that was checked, even if a directory entry moves.
pub(crate) async fn hash_open(ctx: &Ctx, file: std::fs::File, algo: HashAlgo) -> FResult<String> {
    use sha2::Digest;
    let total = file.metadata()?.len().max(1);
    let cancel = ctx.cancel.clone();
    let progress = Arc::new(Mutex::new(0u64));
    let p2 = progress.clone();
    let handle = tokio::task::spawn_blocking(move || -> std::io::Result<String> {
        let mut f = std::io::BufReader::with_capacity(4 << 20, file);
        let mut buf = vec![0u8; 4 << 20];
        let mut sha = sha2::Sha256::new();
        let mut md5 = md5::Md5::new();
        let mut done = 0u64;
        loop {
            if cancel.is_cancelled() {
                return Err(std::io::Error::new(std::io::ErrorKind::Interrupted, "cancelled"));
            }
            let n = f.read(&mut buf)?;
            if n == 0 {
                break;
            }
            match algo {
                HashAlgo::Sha256 => sha.update(&buf[..n]),
                HashAlgo::Md5 => md5.update(&buf[..n]),
            }
            done += n as u64;
            *p2.lock().unwrap_or_else(|x| x.into_inner()) = done;
        }
        Ok(match algo {
            HashAlgo::Sha256 => hex::encode(sha.finalize()),
            HashAlgo::Md5 => hex::encode(md5.finalize()),
        })
    });
    report_progress_until(ctx, handle, progress, total).await
}

/// Poll a blocking task and publish exact progress every second.
async fn report_progress_until<T: Send + 'static>(
    ctx: &Ctx,
    mut handle: tokio::task::JoinHandle<std::io::Result<T>>,
    progress: Arc<Mutex<u64>>,
    total: u64,
) -> FResult<T> {
    loop {
        tokio::select! {
            r = &mut handle => {
                return match r {
                    Ok(Ok(v)) => Ok(v),
                    Ok(Err(e)) => Err(e.into()),
                    Err(e) => Err(AppError::internal(e).into()),
                };
            }
            _ = tokio::time::sleep(Duration::from_secs(1)) => {
                let done = *progress.lock().unwrap_or_else(|x| x.into_inner());
                let (id, frac) = (ctx.job.id.clone(), (done as f64 / total as f64).min(1.0));
                if let Ok(Some(j)) = ctx.app.db.call(move |c| {
                    store::update_progress(c, &id, None, ProgressKind::Exact, Some(frac), Some(done))?;
                    store::get(c, &id)
                }).await {
                    ctx.app.emit(Event::JobUpdated(j));
                }
            }
        }
    }
}

pub async fn list(app: &App, group: &str, page: u32, page_size: u32) -> AppResult<(Vec<Job>, u64)> {
    let g = group.to_string();
    app.db.call(move |c| store::list(c, &g, page, page_size)).await
}

/// Only the current registration grants a view into related tasks. Reading a
/// history never opens the original, including when a drive is disconnected.
pub async fn file_history(app: &App, id: String, role: &str, page: u32) -> AppResult<store::history::Page> {
    let filter = match role {
        "all" => store::history::Filter::All,
        "input" => store::history::Filter::Input,
        "output" => store::history::Filter::Output,
        _ => return Err(AppError::new(ErrorCode::InvalidInput)),
    };
    if page == 0 || !delivery::identifier(&id) {
        return Err(AppError::new(ErrorCode::InvalidInput));
    }
    let policy = app.policy.clone();
    app.db
        .call(move |c| store::history::list(c, &policy, &id, filter, page))
        .await
        .map_err(|e| AppError::new(e.code))
}

pub async fn events(app: &App, id: &str) -> AppResult<Vec<genome_core::model::JobEvent>> {
    let id = id.to_string();
    app.db.call(move |c| store::events(c, &id)).await
}

#[test]
fn rollback_does_not_unlink_a_replacement_at_the_same_path() {
    let d = tempfile::tempdir().unwrap();
    let slot = d.path().join("sample.cram.crai");
    let other = d.path().join("moved");
    std::fs::write(&slot, b"checksum-A").unwrap();
    let file = same_file::Handle::from_path(&slot).unwrap();
    std::fs::rename(&slot, &other).unwrap();
    std::fs::write(&slot, b"checksum-B").unwrap();
    rollback_output(&slot, &file);
    assert_eq!(std::fs::read(&slot).unwrap(), b"checksum-B");
    assert_eq!(std::fs::read(&other).unwrap(), b"checksum-A");
}

#[test]
fn failed_batch_does_not_leave_partial_output() {
    let d = tempfile::tempdir().unwrap();
    let [p, q, a, b] = ["part1", "part2", "bam", "index"].map(|s| d.path().join(s));
    for f in [&p, &q, &b] {
        std::fs::write(f, b"original").unwrap();
    }
    assert!(publish_batch(&[(&p, &a), (&q, &b)]).is_err());
    assert!(!a.exists());
    assert_eq!(std::fs::read(b).unwrap(), b"original");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn public_reference_import_keeps_only_progress_and_verified_counts() {
        let private = "/private-data/private-label.fa";
        let mut job = Job {
            id: "import-id".into(),
            kind: JobKind::ReferenceImport,
            title: private.into(),
            input_file_id: None,
            input_redacted: Some(private.into()),
            output_path: Some(private.into()),
            output_redacted: Some(private.into()),
            state: JobState::Completed,
            stage: Some("done".into()),
            progress_kind: ProgressKind::Exact,
            progress_value: Some(1.0),
            bytes_written: Some(90),
            created_at: String::new(),
            started_at: None,
            finished_at: None,
            error_code: None,
            error_message: Some(private.into()),
            params: json!({
                "reference_id": "ref-1",
                "source_path": private, "fasta_path": private,
                "request": {"source_path": private, "extra": private}
            }),
            command_summary: Some(private.into()),
            tool_versions: json!({"samtools": private}),
            result: Some(json!({
                "sequences": 2, "total_length": 64, "fasta": private,
                "checksum": {"verified": true, "algo": "sha256", "value": private}
            })),
        };
        let mut public = job.clone();
        public_job(&mut public);
        assert_eq!(public.params, json!({"reference_id":"ref-1"}));
        assert_eq!(public.stage.as_deref(), Some("done"));
        assert_eq!(
            public.result,
            Some(json!({
                "sequences": 2, "total_length": 64,
                "checksum": {"verified": true, "algo": "sha256"}
            }))
        );
        assert!(!json!(public).to_string().contains("private"));
        assert_eq!(job.params["request"]["source_path"], private);
        job.state = JobState::Failed;
        job.stage = Some(private.into());
        job.params["reference_id"] = json!(private);
        job.error_code = Some("CHECKSUM_FAILED".into());
        job.result = Some(json!({"sequences": private, "checksum": {"algo": private}}));
        public_job(&mut job);
        assert_eq!(job.error_code.as_deref(), Some("CHECKSUM_FAILED"));
        assert!(job.error_message.is_some());
        assert!(!json!(job).to_string().contains("private"));
        job.error_code = Some(private.into());
        public_job(&mut job);
        assert_eq!(job.error_code.as_deref(), Some("INTERNAL"));
        assert!(!json!(job).to_string().contains("private"));
    }

    #[test]
    fn only_one_connection_can_claim_a_queued_check_and_cancel_beats_late_failures() -> AppResult<()> {
        use genome_storage::Db;
        use std::sync::Barrier;
        let tmp = tempfile::tempdir()?;
        let path = tmp.path().join("checks.sqlite");
        let first = Db::open(&path)?;
        let second = Db::open(&path)?;
        let new = NewJob {
            kind: JobKind::Sha256,
            title: "synthetic check".into(),
            input_file_id: None,
            input_path: None,
            output_path: None,
            params: json!({}),
            progress_kind: ProgressKind::Exact,
            client_request_id: None,
        };
        let (job, _) = first.with(|c| store::enqueue(c, &new))?;
        let gate = Barrier::new(2);
        let claim = |db: &Db| {
            gate.wait();
            db.with(|c| claim_run(c, &job.id, false))
        };
        let (a, b) = std::thread::scope(|scope| {
            let a = scope.spawn(|| claim(&first));
            let b = claim(&second);
            (a.join().unwrap(), b)
        });
        let owners: Vec<_> = [a?, b?].into_iter().flatten().collect();
        assert_eq!(owners.len(), 1);
        assert_eq!(owners[0].state, JobState::Running);
        second.with(|c| {
            job_write(c, &job.id, |tx, _| {
                store::transition(tx, &job.id, JobState::CancelRequested, "cancel_requested", None)
            })
        })?;
        assert!(first.with(|c| claim_run(c, &job.id, false))?.is_none());
        let fail = || Fail::Error(AppError::new(ErrorCode::Conflict));
        let terminal = first.with(|c| finish_unsuccessful(c, &job.id, fail()))?;
        assert_eq!(terminal.state, JobState::Cancelled);
        assert!(terminal.error_code.is_none());
        let late = second.with(|c| finish_unsuccessful(c, &job.id, fail()))?;
        assert_eq!(late.state, JobState::Cancelled);
        assert!(late.error_code.is_none());
        let events = first.with(|c| store::events(c, &job.id))?;
        for code in ["started", "cancelled"] {
            assert_eq!(events.iter().filter(|e| e.message_code == code).count(), 1);
        }
        assert!(!events.iter().any(|e| e.message_code == "failed"));

        let (unstarted, _) = second.with(|c| store::enqueue(c, &new))?;
        first.with(|c| store::transition(c, &unstarted.id, JobState::CancelRequested, "cancel_requested", None))?;
        let cancelled = second.with(|c| claim_run(c, &unstarted.id, false))?.unwrap();
        assert_eq!(cancelled.state, JobState::Cancelled);
        assert!(cancelled.started_at.is_none());
        Ok(())
    }

    #[tokio::test]
    async fn disconnected_submitter_still_has_a_worker_to_finish_cancellation() -> AppResult<()> {
        use crate::config::{AppConfig, Mode};
        use std::future::Future;
        use std::task::{Context, Waker};
        let tmp = tempfile::tempdir()?;
        let cfg = AppConfig {
            mode: Mode::Server,
            data_dir: tmp.path().join("data"),
            public_dir: tmp.path().join("public"),
            engine_dirs: vec![],
            allowed_roots: vec![],
            allow_private_downloads: false,
            platform_label: "test".into(),
            usage_optout_markers: vec![],
        };
        cfg.ensure_dirs()?;
        genome_storage::Db::open(&cfg.db_path())?.with(|c| genome_storage::settings::set(c, "offline", &true))?;
        let app = App::start(cfg).await?;
        let mut rx = app.subscribe();
        app.jobs.update_limits(1, 1);
        let _held = app.jobs.io.acquire().await;
        let new = NewJob {
            kind: JobKind::Sha256,
            title: "queue test".into(),
            input_file_id: None,
            input_path: None,
            output_path: None,
            params: json!({}),
            progress_kind: ProgressKind::Exact,
            client_request_id: Some("one".into()),
        };
        // Hold the database so the handler drops its response future
        // deterministically between handing off the insert and committing.
        app.db.with(|_| {
            let mut submission = std::pin::pin!(enqueue(&app, new));
            assert!(submission
                .as_mut()
                .poll(&mut Context::from_waker(Waker::noop()))
                .is_pending());
            Ok(())
        })?;
        tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                if let Event::JobUpdated(job) = rx.recv().await.unwrap() {
                    match job.state {
                        JobState::Queued => {
                            cancel(&app, &job.id).await.unwrap();
                        }
                        JobState::CancelRequested => {}
                        JobState::Cancelled => break,
                        state => panic!("unexpected job state {state:?}"),
                    }
                }
            }
        })
        .await
        .expect("a disconnected submission should not be stranded");
        app.stop().await;
        Ok(())
    }

    #[tokio::test]
    async fn concurrency_limit_updates_live() {
        let lim = ConcurrencyLimit::new(1);
        let p1 = lim.acquire().await;
        let lim2 = lim.clone();
        let waiter = tokio::spawn(async move { lim2.acquire().await });
        tokio::time::sleep(Duration::from_millis(30)).await;
        assert!(!waiter.is_finished());

        lim.set_limit(2);
        let p2 = tokio::time::timeout(Duration::from_secs(2), waiter)
            .await
            .expect("waiter should wake after raising limit")
            .unwrap();
        drop(p1);
        drop(p2);

        // Lowering limit still allows acquiring a single permit.
        lim.set_limit(1);
        let _p3 = lim.acquire().await;
    }
}
