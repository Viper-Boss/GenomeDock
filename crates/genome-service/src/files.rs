// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Viper-Boss and GenomeDock contributors

//! Genome file registry: register (zero copy), inspect headers, browse
//! authorised directories, remove registrations (never deletes data).

use crate::events::Event;
use crate::App;
use genome_core::format::{detect_path, FileFormat};
use genome_core::header::SamHeader;
use genome_core::model::{declared_depth_from_name, FileRecord, FileReferenceMatch};
use genome_core::paths::{redact_path, PathPolicy};
use genome_core::reference::guess_build;
use genome_core::{AppError, AppResult, ErrorCode};
use genome_storage::files::{self as store, FileQuery, NewFile};
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

#[derive(Debug, Serialize)]
pub struct FileDetail {
    pub checksum_conflict: bool,
    pub versions: Vec<genome_core::dictionary::Evidence>,
    pub file: FileRecord,
    pub matches: Vec<FileReferenceMatch>,
    pub candidates: Vec<genome_download::manifest::Resource>,
    pub index_candidates: Vec<String>,
    pub volume_total: Option<u64>,
    pub volume_available: Option<u64>,
}

#[derive(Debug, Serialize)]
pub struct FilePage {
    pub items: Vec<FileRecord>,
    pub total: u64,
    pub page: u32,
    pub page_size: u32,
}

/// Sibling index files that belong to `path`.
pub fn find_index(path: &Path, format: FileFormat) -> Option<PathBuf> {
    index_paths(path, format).find(|p| p.is_file())
}

fn index_paths(path: &Path, format: FileFormat) -> impl Iterator<Item = PathBuf> {
    let s = path.to_string_lossy();
    let cands: Vec<String> = match format {
        FileFormat::Bam => {
            let mut v = vec![format!("{s}.bai"), format!("{s}.csi")];
            if let Some(stem) = s.len().checked_sub(4).and_then(|i| {
                let (prefix, suffix) = s.split_at_checked(i)?;
                suffix.eq_ignore_ascii_case(".bam").then_some(prefix)
            }) {
                v.push(format!("{stem}.bai"));
            }
            v
        }
        FileFormat::Cram => vec![format!("{s}.crai")],
        FileFormat::VcfGz => vec![format!("{s}.tbi"), format!("{s}.csi")],
        FileFormat::Bcf => vec![format!("{s}.csi")],
        FileFormat::Fasta | FileFormat::FastaGz => vec![format!("{s}.fai")],
        _ => vec![],
    };
    cands.into_iter().map(PathBuf::from)
}

fn authorized_index(policy: &PathPolicy, path: &Path, format: FileFormat) -> Option<PathBuf> {
    index_paths(path, format).find_map(|p| index_path(policy, &p))
}

// A candidate is derived from the input, not a previously stored canonical
// path. Windows may return an upper-case .BAI or .FAI for the same sibling.
fn index_path(policy: &PathPolicy, path: &Path) -> Option<PathBuf> {
    policy.check_resolved(path).ok()?;
    let resolved = policy.check_existing(path).ok()?;
    let meta = path.symlink_metadata().ok()?;
    if !meta.is_file() || resolved.parent() != path.parent() {
        return None;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const REPARSE_POINT: u32 = 0x400;
        if meta.file_attributes() & REPARSE_POINT != 0
            || !resolved
                .file_name()?
                .to_str()?
                .eq_ignore_ascii_case(path.file_name()?.to_str()?)
        {
            return None;
        }
    }
    #[cfg(not(windows))]
    if resolved != path {
        return None;
    }
    Some(resolved)
}

/// A stored canonical path is not a persistent grant. Check its scope before
/// probing it and reject a new target, even inside an allowed directory.
pub(crate) fn registered_meta(policy: &PathPolicy, path: &Path) -> AppResult<std::fs::Metadata> {
    policy
        .check_resolved(path)
        .map_err(|_| AppError::new(ErrorCode::PathForbidden))?;
    let resolved = policy.check_existing(path).map_err(|e| AppError::new(e.code))?;
    if resolved != path {
        return Err(AppError::new(ErrorCode::PathForbidden));
    }
    let meta = resolved.symlink_metadata()?;
    if !meta.is_file() {
        return Err(AppError::new(ErrorCode::PathForbidden));
    }
    Ok(meta)
}

pub(crate) fn registered_path(app: &App, path: &Path) -> AppResult<PathBuf> {
    registered_meta(&app.policy, path)?;
    Ok(path.to_path_buf())
}

fn refresh_access(policy: &PathPolicy, file: &mut FileRecord) {
    // A different version at the original location is unavailable for this
    // registration. Keep its previous evidence for comparison and recovery.
    file.exists = registered_meta(policy, Path::new(&file.path))
        .is_ok_and(|meta| file.byte_size == meta.len() && file.mtime == mtime(&meta));
    file.index_path = file
        .index_path
        .as_deref()
        .filter(|_| file.exists)
        .and_then(|p| index_path(policy, Path::new(p)))
        .map(|p| p.to_string_lossy().into_owned());
}

pub(crate) fn registration_changed() -> AppError {
    AppError::new(ErrorCode::Conflict).with_messages(
        "原件与登记或已有校验值不符。请核对原件，如需保留新版，请用新路径登记。",
        "The file differs from its registration or prior checksum. Check the original. Register a new version at a different path.",
    )
}

pub(crate) fn mtime(meta: &std::fs::Metadata) -> Option<String> {
    let t = meta.modified().ok()?;
    let dt: chrono::DateTime<chrono::Utc> = t.into();
    Some(dt.to_rfc3339_opts(chrono::SecondsFormat::Secs, true))
}

pub async fn read_header(app: &App, path: &Path) -> AppResult<SamHeader> {
    crate::genome::local_hts_path(path)?;
    let tools = app.tools().await?;
    let out = tokio::time::timeout(
        Duration::from_secs(120),
        genome_tools::run(
            vec![tools.view_header(path)],
            app.shutdown.child_token(),
            vec![path.to_string_lossy().to_string()],
            |_| {},
        ),
    )
    .await
    .map_err(|_| AppError::new(ErrorCode::EngineFailed).with_detail("reading header timed out"))?
    .map_err(|e| AppError::new(ErrorCode::EngineFailed).with_detail(e.to_string()))?;
    if !out.success() {
        return Err(AppError::new(ErrorCode::EngineFailed)
            .with_messages(
                "无法读取文件头，文件可能已损坏或格式不受支持",
                "Cannot read the file header; the file may be damaged",
            )
            .with_detail(format!("exit code {}", out.code)));
    }
    Ok(SamHeader::parse(&out.stdout_text()))
}

/// Register a file by path (no copy). `check_policy=false` is only used for
/// outputs GenomeDock itself just created inside an authorised directory.
pub async fn register(app: &Arc<App>, path: &str, check_policy: bool) -> AppResult<FileRecord> {
    let p = Path::new(path.trim());
    let canon = if check_policy {
        app.policy.check_existing(p)?
    } else {
        genome_core::paths::canonical(p)?
    };
    let meta = std::fs::metadata(&canon)?;
    if !meta.is_file() {
        return Err(AppError::invalid(
            "只能登记文件，不能登记目录",
            "Only files can be registered",
        ));
    }
    let canon_s = canon.to_string_lossy().to_string();
    if let Some(existing) = app
        .db
        .call({
            let c = canon_s.clone();
            move |conn| store::get_by_path(conn, &c)
        })
        .await?
    {
        if existing.byte_size != meta.len() || existing.mtime != mtime(&meta) {
            return Err(registration_changed());
        }
        let mut existing = existing;
        refresh_access(&app.policy, &mut existing);
        return Ok(existing);
    }
    let det = {
        let c = canon.clone();
        tokio::task::spawn_blocking(move || detect_path(&c))
            .await
            .map_err(AppError::internal)??
    };
    if !det.format.is_registrable() {
        return Err(AppError::new(ErrorCode::FormatUnsupported).with_detail(format!(
            "{}: {}",
            redact_path(&canon),
            det.format.as_str()
        )));
    }
    let header = if det.format.is_alignment() {
        match read_header(app, &canon).await {
            Ok(h) => Some(h),
            Err(e) if e.code == ErrorCode::EngineNotFound => None,
            Err(e) => return Err(e),
        }
    } else {
        None
    };
    let name = canon
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    let declared = declared_depth_from_name(&name);
    let new = NewFile {
        display_name: name,
        canonical_path: canon_s,
        format: det.format,
        format_version: det
            .version
            .clone()
            .or_else(|| header.as_ref().and_then(|h| h.version.clone())),
        bgzf: det.bgzf,
        gvcf: det.gvcf,
        extension_mismatch: det.extension_mismatch,
        byte_size: meta.len(),
        mtime: mtime(&meta),
        build_guess: header.as_ref().map(|h| guess_build(&h.sequences)),
        header,
        declared_depth: declared,
        declared_depth_source: declared.map(|_| "file_name".to_string()),
        index_path: authorized_index(&app.policy, &canon, det.format).map(|p| p.to_string_lossy().to_string()),
    };
    let rec = app.db.call(move |c| store::insert(c, &new)).await?;
    app.emit(Event::FilesChanged);
    // Try matching against already verified references in the background.
    if rec.format.is_alignment() {
        let app2 = app.clone();
        let id = rec.id.clone();
        tokio::spawn(async move {
            if let Err(e) = crate::references::auto_match(&app2, &id).await {
                tracing::debug!(error = %e, "auto match failed");
            }
        });
    }
    Ok(rec)
}

pub async fn list(app: &App, q: FileQuery) -> AppResult<FilePage> {
    let (page, page_size) = (q.page.max(1), q.page_size.clamp(1, 200));
    let (mut items, total) = app.db.call(move |c| store::list(c, &q)).await?;
    // NAS metadata probes can be slow. Neither a database connection nor
    // an async runtime thread should wait on a whole page of them.
    let policy = app.policy.clone();
    let items = tokio::task::spawn_blocking(move || {
        for f in &mut items {
            refresh_access(&policy, f);
        }
        items
    })
    .await
    .map_err(AppError::internal)?;
    Ok(FilePage {
        items,
        total,
        page,
        page_size,
    })
}

pub async fn get(app: &App, id: &str) -> AppResult<FileRecord> {
    let id = id.to_string();
    let mut f = app
        .db
        .call(move |c| store::get(c, &id))
        .await?
        .ok_or_else(AppError::not_found)?;
    let policy = app.policy.clone();
    tokio::task::spawn_blocking(move || {
        refresh_access(&policy, &mut f);
        f
    })
    .await
    .map_err(AppError::internal)
}

pub async fn detail(app: &App, id: &str) -> AppResult<FileDetail> {
    let file = get(app, id).await?;
    let fid = file.id.clone();
    let (matches, checksum_conflict) = app
        .db
        .call(move |c| {
            Ok((
                genome_storage::references::matches_for_file(c, &fid)?,
                store::checksum_conflicts(c, Some(&fid))?.contains(&fid),
            ))
        })
        .await?;
    let manifest = genome_download::manifest::load();
    let candidates = file
        .build_guess
        .as_ref()
        .map(|g| {
            genome_download::manifest::candidates(&manifest, g)
                .into_iter()
                .take(3)
                .cloned()
                .collect()
        })
        .unwrap_or_default();
    let (index_candidates, space) = if file.exists {
        let source = PathBuf::from(&file.path);
        let format = file.format;
        let policy = app.policy.clone();
        tokio::task::spawn_blocking(move || {
            let candidates = authorized_index(&policy, &source, format)
                .map(|p| vec![p.to_string_lossy().to_string()])
                .unwrap_or_default();
            (candidates, source.parent().and_then(crate::volume_space))
        })
        .await
        .map_err(AppError::internal)?
    } else {
        (Vec::new(), None)
    };
    Ok(FileDetail {
        checksum_conflict,
        versions: file
            .header
            .as_ref()
            .map(|h| genome_core::dictionary::identify(&h.sequences))
            .unwrap_or_default(),
        file,
        matches,
        candidates,
        index_candidates,
        volume_total: space.map(|s| s.0),
        volume_available: space.map(|s| s.1),
    })
}

/// Remove the registration only. The file on disk is never touched.
pub async fn remove(app: &App, id: &str) -> AppResult<()> {
    let id = id.to_string();
    let removed = app.db.call(move |c| store::delete_registration(c, &id)).await?;
    if !removed {
        return Err(AppError::not_found());
    }
    app.emit(Event::FilesChanged);
    Ok(())
}

#[derive(Debug, Serialize)]
pub struct DirEntry {
    pub name: String,
    pub path: String,
    pub is_dir: bool,
    pub size: Option<u64>,
    pub format_hint: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct DirListing {
    pub path: Option<String>,
    pub parent: Option<String>,
    pub entries: Vec<DirEntry>,
    pub truncated: bool,
}

const MAX_DIR_ENTRIES: usize = 2000;

/// Server-side directory browser restricted to the authorised roots.
/// With `path == None` the roots themselves are listed.
pub async fn browse(app: &App, path: Option<&str>) -> AppResult<DirListing> {
    let Some(path) = path.filter(|p| !p.trim().is_empty()) else {
        let roots: Vec<PathBuf> = if app.policy.allow_any {
            let mut v: Vec<PathBuf> = sysinfo::Disks::new_with_refreshed_list()
                .list()
                .iter()
                .map(|d| d.mount_point().to_path_buf())
                .collect();
            if let Some(h) = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")) {
                v.insert(0, PathBuf::from(h));
            }
            v.dedup();
            v
        } else {
            app.policy.roots.clone()
        };
        return Ok(DirListing {
            path: None,
            parent: None,
            entries: roots
                .into_iter()
                .map(|r| DirEntry {
                    name: r.to_string_lossy().to_string(),
                    path: r.to_string_lossy().to_string(),
                    is_dir: true,
                    size: None,
                    format_hint: None,
                })
                .collect(),
            truncated: false,
        });
    };
    let dir = app.policy.check_existing(Path::new(path))?;
    if !dir.is_dir() {
        return Err(AppError::invalid("不是目录", "Not a directory"));
    }
    let parent = dir
        .parent()
        .filter(|p| app.policy.check_resolved(p).is_ok())
        .map(|p| p.to_string_lossy().to_string());
    let policy = app.policy.clone();
    let d2 = dir.clone();
    let (entries, truncated) = tokio::task::spawn_blocking(move || -> AppResult<(Vec<DirEntry>, bool)> {
        let mut v = Vec::new();
        let mut truncated = false;
        for e in std::fs::read_dir(&d2)?.flatten() {
            if v.len() >= MAX_DIR_ENTRIES {
                truncated = true;
                break;
            }
            let name = e.file_name().to_string_lossy().to_string();
            if name.starts_with('.') {
                continue;
            }
            let p = e.path();
            // Follow symlinks but never outside the authorised roots.
            let Ok(real) = genome_core::paths::canonical(&p) else {
                continue;
            };
            if policy.check_resolved(&real).is_err() {
                continue;
            }
            let Ok(meta) = std::fs::metadata(&real) else { continue };
            let hint = FileFormat::from_extension(&name);
            v.push(DirEntry {
                name,
                path: p.to_string_lossy().to_string(),
                is_dir: meta.is_dir(),
                size: meta.is_file().then_some(meta.len()),
                format_hint: (hint != FileFormat::Unknown).then(|| hint.as_str().to_string()),
            });
        }
        v.sort_by(|a, b| {
            b.is_dir
                .cmp(&a.is_dir)
                .then(a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        });
        Ok((v, truncated))
    })
    .await
    .map_err(AppError::internal)??;
    Ok(DirListing {
        path: Some(dir.to_string_lossy().to_string()),
        parent,
        entries,
        truncated,
    })
}

/// Find registrable genome files below `dir` (bounded depth and count,
/// symlinks outside the roots are ignored).
pub async fn discover(app: &App, dir: &str, max_depth: usize) -> AppResult<Vec<DirEntry>> {
    let root = app.policy.check_existing(Path::new(dir))?;
    let policy = app.policy.clone();
    tokio::task::spawn_blocking(move || {
        let mut out = Vec::new();
        let mut stack = vec![(root, 0usize)];
        let mut visited = 0usize;
        while let Some((d, depth)) = stack.pop() {
            let Ok(rd) = std::fs::read_dir(&d) else { continue };
            for e in rd.flatten() {
                visited += 1;
                if visited > 20_000 || out.len() >= 500 {
                    return Ok(out);
                }
                let p = e.path();
                let Ok(real) = genome_core::paths::canonical(&p) else {
                    continue;
                };
                if policy.check_resolved(&real).is_err() {
                    continue;
                }
                let Ok(meta) = std::fs::metadata(&real) else { continue };
                let name = e.file_name().to_string_lossy().to_string();
                if meta.is_dir() {
                    if depth < max_depth && !name.starts_with('.') {
                        stack.push((real, depth + 1));
                    }
                } else {
                    let hint = FileFormat::from_extension(&name);
                    if hint.is_registrable() {
                        out.push(DirEntry {
                            name,
                            path: real.to_string_lossy().to_string(),
                            is_dir: false,
                            size: Some(meta.len()),
                            format_hint: Some(hint.as_str().into()),
                        });
                    }
                }
            }
        }
        Ok(out)
    })
    .await
    .map_err(AppError::internal)?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn find_index_strips_single_bam_suffix_case_insensitively() {
        let d = tempfile::tempdir().unwrap();
        let bam_upper = d.path().join("sample.BAM");
        std::fs::write(&bam_upper, b"").unwrap();
        let bai_upper = d.path().join("sample.bai");
        std::fs::write(&bai_upper, b"").unwrap();
        assert_eq!(find_index(&bam_upper, FileFormat::Bam), Some(bai_upper));

        let double = d.path().join("weird.bam.bam");
        std::fs::write(&double, b"").unwrap();
        let wrong_bai = d.path().join("weird.bai");
        std::fs::write(&wrong_bai, b"").unwrap();
        assert_eq!(find_index(&double, FileFormat::Bam), None);
        let right_bai = d.path().join("weird.bam.bai");
        std::fs::write(&right_bai, b"").unwrap();
        assert_eq!(find_index(&double, FileFormat::Bam), Some(right_bai));
    }
}
