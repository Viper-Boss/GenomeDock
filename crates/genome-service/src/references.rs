// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Viper-Boss and GenomeDock contributors

//! Reference genomes: import, verification, matching against file headers,
//! binding, and the public download catalogue.

use crate::events::Event;
use crate::jobs::{self, CreateJobRequest};
use crate::App;
use genome_core::format::{detect_path, FileFormat};
use genome_core::model::{FileReferenceMatch, Job, JobKind, ReferenceRecord, ValidationStatus};
use genome_core::reference::{match_contigs, MatchReport, MatchStatus};
use genome_core::{AppError, AppResult, ErrorCode};
use genome_download::manifest;
use genome_storage::references::{self as store, NewReference};
use serde::Serialize;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub async fn list(app: &App) -> AppResult<Vec<ReferenceRecord>> {
    app.db.call(|c| store::list(c)).await
}

pub async fn get(app: &App, id: &str) -> AppResult<ReferenceRecord> {
    let id = id.to_string();
    app.db
        .call(move |c| store::get(c, &id))
        .await?
        .ok_or_else(AppError::not_found)
}

pub async fn contigs(app: &App, id: &str) -> AppResult<Vec<genome_core::fasta::ContigDigest>> {
    let id = id.to_string();
    app.db.call(move |c| store::contigs(c, &id)).await
}

pub async fn delete(app: &App, id: &str) -> AppResult<()> {
    let id = id.to_string();
    app.db.call(move |c| store::delete(c, &id)).await?;
    app.emit(Event::ReferencesChanged);
    Ok(())
}

#[derive(Debug, Clone, Default)]
pub struct ImportSource {
    pub path: PathBuf,
    pub name: Option<String>,
    pub release_id: Option<String>,
    pub source_uri: Option<String>,
    pub license_url: Option<String>,
    pub downloaded: bool,
    pub checksum_algo: Option<String>,
    pub checksum_expected: Option<String>,
    pub manifest: Option<serde_json::Value>,
    pub check_policy: bool,
}

/// Register a FASTA as reference and start the verification job
/// (decompress if needed → faidx → per-contig MD5).
pub async fn import(app: &Arc<App>, src: ImportSource) -> AppResult<(ReferenceRecord, Job)> {
    let path = if src.check_policy {
        app.policy.check_existing(&src.path)?
    } else {
        genome_core::paths::canonical(&src.path)?
    };
    let det = {
        let p = path.clone();
        tokio::task::spawn_blocking(move || detect_path(&p))
            .await
            .map_err(AppError::internal)??
    };
    let needs_decompress = match det.format {
        FileFormat::Fasta => false,
        FileFormat::FastaGz => true,
        _ => {
            return Err(AppError::new(ErrorCode::FormatUnsupported).with_messages(
                "请选择 FASTA 文件（.fa/.fasta/.fna，可为 .gz）",
                "Please choose a FASTA file (.fa/.fasta/.fna, optionally .gz)",
            ))
        }
    };
    let file_name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "reference.fa".into());
    let fasta_path = if needs_decompress {
        let stem = file_name.trim_end_matches(".gz").trim_end_matches(".bgz");
        let stem = if stem.ends_with(".fa") || stem.ends_with(".fasta") || stem.ends_with(".fna") {
            stem.to_string()
        } else {
            format!("{stem}.fa")
        };
        app.cfg.references_dir().join(stem)
    } else {
        path.clone()
    };
    if needs_decompress && fasta_path.exists() {
        return Err(AppError::new(ErrorCode::OutputExists).with_detail(genome_core::paths::redact_path(&fasta_path)));
    }
    let size = std::fs::metadata(&path)?.len();
    let new = NewReference {
        name: src
            .name
            .clone()
            .unwrap_or_else(|| file_name.trim_end_matches(".gz").to_string()),
        release_id: src.release_id.clone(),
        source_uri: src
            .source_uri
            .clone()
            .or_else(|| Some(format!("file://{}", genome_core::paths::redact_path(&path)))),
        fasta_path: fasta_path.to_string_lossy().to_string(),
        total_bytes: size,
        license_url: src.license_url.clone(),
        downloaded_at: src.downloaded.then(crate::now),
        manifest: src.manifest.clone(),
    };
    let reference = app.db.call(move |c| store::insert(c, &new)).await?;
    let req = CreateJobRequest {
        kind: JobKind::ReferenceImport,
        reference_id: Some(reference.id.clone()),
        source_path: Some(path.to_string_lossy().to_string()),
        checksum_algo: src.checksum_algo.clone(),
        checksum_expected: src.checksum_expected.clone(),
        ..Default::default()
    };
    let job = match jobs::create(app, req).await {
        Ok(j) => j,
        Err(e) => {
            let rid = reference.id.clone();
            let _ = app.db.call(move |c| store::delete(c, &rid)).await;
            return Err(e);
        }
    };
    app.emit(Event::ReferencesChanged);
    Ok((reference, job))
}

async fn file_header_seqs(
    app: &App,
    file_id: &str,
) -> AppResult<(genome_core::model::FileRecord, Vec<genome_core::header::SequenceLine>)> {
    let f = crate::files::get(app, file_id).await?;
    let seqs = f.header.as_ref().map(|h| h.sequences.clone()).unwrap_or_default();
    if seqs.is_empty() {
        return Err(AppError::new(ErrorCode::ReferenceMissing).with_messages(
            "该文件头没有 @SQ 序列信息，无法匹配参考基因组",
            "The file header has no @SQ lines; cannot match a reference",
        ));
    }
    Ok((f, seqs))
}

/// Compare a file's @SQ lines with one reference and store the report.
pub async fn match_one(app: &App, file_id: &str, reference_id: &str) -> AppResult<MatchReport> {
    let (_, seqs) = file_header_seqs(app, file_id).await?;
    let r = get(app, reference_id).await?;
    if r.validation_status != ValidationStatus::Verified {
        return Err(AppError::invalid(
            "参考基因组尚未完成校验",
            "The reference has not been verified yet",
        ));
    }
    let rid = reference_id.to_string();
    let contigs = app.db.call(move |c| store::contigs(c, &rid)).await?;
    let report = match_contigs(&seqs, &contigs);
    let (fid, rid, rep) = (file_id.to_string(), reference_id.to_string(), report.clone());
    app.db.call(move |c| store::save_match(c, &fid, &rid, &rep)).await?;
    Ok(report)
}

/// Match a file against all verified references; bind automatically when
/// exactly one reference matches exactly (by MD5, or name+length if the
/// file carries no MD5 and it is not a CRAM).
pub async fn auto_match(app: &App, file_id: &str) -> AppResult<Vec<FileReferenceMatch>> {
    let (file, _) = file_header_seqs(app, file_id).await?;
    let refs = list(app).await?;
    let mut exact = Vec::new();
    for r in refs
        .iter()
        .filter(|r| r.validation_status == ValidationStatus::Verified)
    {
        let rep = match_one(app, file_id, &r.id).await?;
        let ok = if file.format == FileFormat::Cram {
            rep.allows_cram_decode()
        } else {
            rep.status == MatchStatus::Exact
        };
        if ok {
            exact.push(r.id.clone());
        }
    }
    if file.reference_id.is_none() && exact.len() == 1 {
        let (fid, rid) = (file_id.to_string(), exact[0].clone());
        app.db
            .call(move |c| genome_storage::files::set_reference(c, &fid, Some(&rid)))
            .await?;
        app.emit(Event::FilesChanged);
    }
    let fid = file_id.to_string();
    app.db.call(move |c| store::matches_for_file(c, &fid)).await
}

/// Bind a reference to a file. Refused unless the match is exact.
pub async fn bind(app: &App, file_id: &str, reference_id: Option<&str>) -> AppResult<()> {
    if let Some(rid) = reference_id {
        let file = crate::files::get(app, file_id).await?;
        let rep = match_one(app, file_id, rid).await?;
        let ok = if file.format == FileFormat::Cram {
            rep.allows_cram_decode()
        } else {
            rep.status == MatchStatus::Exact
        };
        if !ok {
            return Err(AppError::new(ErrorCode::ReferenceMismatch).with_detail(format!(
                "status={} conflicts={} missing={}",
                rep.status.as_str(),
                rep.conflicts,
                rep.missing
            )));
        }
    }
    let (fid, rid) = (file_id.to_string(), reference_id.map(String::from));
    app.db
        .call(move |c| genome_storage::files::set_reference(c, &fid, rid.as_deref()))
        .await?;
    app.emit(Event::FilesChanged);
    Ok(())
}

/// Re-match every alignment file that has no reference yet (after a new
/// reference was verified).
pub async fn rematch_unbound(app: &App) {
    let q = genome_storage::files::FileQuery {
        reference: Some("unmatched".into()),
        page: 1,
        page_size: 200,
        ..Default::default()
    };
    if let Ok(page) = crate::files::list(app, q).await {
        for f in page.items.into_iter().filter(|f| f.format.is_alignment()) {
            let _ = auto_match(app, &f.id).await;
        }
    }
}

// ------------------------------------------------------------- catalogue

#[derive(Debug, Clone, Serialize)]
pub struct CatalogEntry {
    #[serde(flatten)]
    pub resource: manifest::Resource,
    pub file_name: String,
    /// Content-Length from a live HEAD request (None = unknown/unreachable)
    pub remote_size: Option<u64>,
    pub remote_error: Option<String>,
    pub has_torrent: bool,
    pub local_reference_id: Option<String>,
    pub local_status: Option<ValidationStatus>,
    pub download_id: Option<String>,
}

type SizeCache = Mutex<HashMap<String, (Instant, Result<u64, String>)>>;

fn size_cache() -> &'static SizeCache {
    static C: std::sync::OnceLock<SizeCache> = std::sync::OnceLock::new();
    C.get_or_init(Default::default)
}

async fn head_size(url: &str) -> Result<u64, String> {
    if let Some((t, v)) = size_cache().lock().unwrap_or_else(|p| p.into_inner()).get(url) {
        if t.elapsed() < Duration::from_secs(3600) {
            return v.clone();
        }
    }
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .user_agent(concat!("GenomeDock/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e| e.to_string())?;
    let r = match client.head(url).send().await {
        Ok(resp) if resp.status().is_success() => resp
            .headers()
            .get(reqwest::header::CONTENT_LENGTH)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.parse().ok())
            .ok_or_else(|| "no Content-Length".to_string()),
        Ok(resp) => Err(format!("HTTP {}", resp.status().as_u16())),
        Err(e) => Err(if e.is_timeout() {
            "timeout".into()
        } else {
            "unreachable".into()
        }),
    };
    size_cache()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .insert(url.to_string(), (Instant::now(), r.clone()));
    r
}

pub async fn catalog(app: &App, live: bool) -> AppResult<Vec<CatalogEntry>> {
    let m = manifest::load();
    let refs = list(app).await?;
    let downloads = app.db.call(|c| genome_storage::downloads::list(c, "all")).await?;
    let mut out = Vec::new();
    let sizes = if live {
        futures_join(m.resources.iter().map(|r| r.url.clone()).collect()).await
    } else {
        vec![Err("not requested".to_string()); m.resources.len()]
    };
    for (r, size) in m.resources.into_iter().zip(sizes) {
        let local = refs
            .iter()
            .find(|x| x.release_id.as_deref() == Some(r.release.as_str()));
        let dl = downloads
            .iter()
            .find(|d| d.resource_id.as_deref() == Some(r.id.as_str()) && d.status != "removed");
        out.push(CatalogEntry {
            file_name: r.file_name(),
            has_torrent: r.torrent().is_some(),
            remote_size: size.as_ref().ok().copied(),
            remote_error: size.err().filter(|e| e != "not requested"),
            local_reference_id: local.map(|x| x.id.clone()),
            local_status: local.map(|x| x.validation_status),
            download_id: dl.map(|d| d.id.clone()),
            resource: r,
        });
    }
    Ok(out)
}

async fn futures_join(urls: Vec<String>) -> Vec<Result<u64, String>> {
    let handles: Vec<_> = urls
        .into_iter()
        .map(|u| tokio::spawn(async move { head_size(&u).await }))
        .collect();
    let mut out = Vec::new();
    for h in handles {
        out.push(h.await.unwrap_or_else(|e| Err(e.to_string())));
    }
    out
}

/// True if `path` lies inside the public resources directory (the only
/// place torrents may be created from).
pub fn is_public_path(app: &App, path: &Path) -> bool {
    match (
        genome_core::paths::canonical(path),
        genome_core::paths::canonical(&app.cfg.public_dir),
    ) {
        (Ok(p), Ok(root)) => p.starts_with(root),
        _ => false,
    }
}
