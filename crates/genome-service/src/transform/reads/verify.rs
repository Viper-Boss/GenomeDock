// SPDX-License-Identifier: AGPL-3.0-only
//! Compare saved outputs and backup copies to a completed job's records
//! or explicitly supplied SHA-256 digests. No extraction, indexing or registration.
//! Optionally compare a registered FASTA. Never infer it from a file name.
use super::*;
use genome_core::model::Job;
pub(crate) mod receipt;
mod recovered;

fn invalid() -> AppError {
    AppError::invalid(
        "请选择已有完整校验记录的归档任务和相同类型的文件",
        "Choose a completed archive with recorded checksums and the same file type.",
    )
}

fn invalid_portable() -> AppError {
    AppError::invalid(
        "请选择一份 ZIP 或 CRAM，并提供对应的 SHA-256。只有 CRAM 需要同时提供 CRAI 的 SHA-256。",
        "Select a ZIP or CRAM with its SHA-256. Only CRAM requires an additional CRAI SHA-256.",
    )
}

fn mismatch(details: bool) -> AppError {
    if details {
        AppError::new(ErrorCode::ChecksumFailed).with_messages(
            "SHA-256 与归档记录不符，请核对所选文件并保留其他副本",
            "SHA-256 differs from the archive record. Check the selection and keep other copies.",
        )
    } else {
        AppError::new(ErrorCode::Conflict).with_messages(
            "文件大小与归档记录不符，请检查复制是否完整",
            "File size differs from the archive record. Check whether the copy finished.",
        )
    }
}

fn denied() -> AppError {
    AppError::new(ErrorCode::PathForbidden)
}

fn clean_error(mut err: AppError) -> AppError {
    err.detail = None;
    err
}

pub(crate) async fn recorded(app: &App, id: &str) -> AppResult<Job> {
    let original = jobs::get(app, id).await?;
    if !original.kind.is_archive_job() || original.state != JobState::Completed || original.output_path.is_none() {
        return Err(invalid());
    }
    Ok(original)
}

pub(crate) async fn archive_path(app: &App, id: &str) -> AppResult<String> {
    let path = recorded(app, id).await?.output_path.ok_or_else(invalid)?;
    archive_directory(app, Path::new(&path).parent().ok_or_else(invalid)?).map_err(clean_error)?;
    let checked = app.policy.check_new_file(Path::new(&path)).map_err(clean_error)?;
    if checked != Path::new(&path) {
        return Err(denied());
    }
    Ok(path)
}

struct Expected {
    stamp: Stamp,
    digest: String,
}

fn valid_digest(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

fn select(app: &App, path: &Path, extension: &str, bytes: &Value, digest: &Value) -> AppResult<Expected> {
    let bytes = bytes.as_u64().filter(|n| *n > 0).ok_or_else(invalid)?;
    let digest = digest.as_str().filter(|s| valid_digest(s)).ok_or_else(invalid)?;
    open_expected(app, path, extension, Some(bytes), digest)
}

fn open_expected(app: &App, path: &Path, extension: &str, bytes: Option<u64>, digest: &str) -> AppResult<Expected> {
    let file_name = path.file_name().and_then(|s| s.to_str()).ok_or_else(invalid)?;
    if !path
        .extension()
        .and_then(|s| s.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case(extension))
        || file_name.contains("##idx##")
        || !path.is_absolute()
    {
        return Err(invalid());
    }
    let parent = path.parent().ok_or_else(invalid)?;
    #[cfg(windows)]
    {
        use std::path::{Component, Prefix};
        if !matches!(parent.components().next(), Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::Disk(_)))
            || file_name.contains(':')
        {
            return Err(denied());
        }
    }
    let folder = archive_directory(app, parent).map_err(clean_error)?;
    let target = folder.join(file_name);
    let meta = fs::symlink_metadata(&target)?;
    if !meta.is_file() || meta.is_symlink() {
        return Err(denied());
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return Err(denied());
        }
    }
    let path = app.policy.check_existing(&target).map_err(clean_error)?;
    // Reject aliases (including a Windows 8.3 name or swapped parent).
    // Never choose a companion index by resolving a different base name.
    if path.parent() != Some(folder.as_path())
        || !path
            .file_name()
            .is_some_and(|n| n.eq_ignore_ascii_case(std::ffi::OsStr::new(file_name)))
    {
        return Err(denied());
    }
    if bytes.is_some_and(|n| n != meta.len()) {
        return Err(mismatch(false));
    }
    let stamp = Stamp::read(app, &path).map_err(clean_error)?;
    if stamp.bytes != meta.len() {
        return Err(mismatch(false));
    }
    Ok(Expected {
        stamp,
        digest: digest.into(),
    })
}

/// An external checksum has no recorded length or original to compare
/// against. Only the selected main path determines the index location.
fn portable_files(app: &App, path: &str, input: &jobs::PortableVerification) -> AppResult<Vec<Expected>> {
    if !valid_digest(&input.sha256)
        || input.index_sha256.as_deref().is_some_and(|s| !valid_digest(s))
        || path.chars().any(char::is_control)
        || !Path::new(path)
            .file_name()
            .and_then(|s| s.to_str())
            .is_some_and(|name| path.ends_with(name))
    {
        return Err(invalid_portable());
    }
    let kind = if input.index_sha256.is_some() { "cram" } else { "zip" };
    let select_file = |path: &str, extension, digest: &str| {
        open_expected(app, Path::new(path), extension, None, digest).map_err(|e| {
            if e.code == ErrorCode::InvalidInput {
                invalid_portable()
            } else {
                clean_error(e)
            }
        })
    };
    let main = select_file(path, kind, &input.sha256)?;
    let mut files = vec![main];
    if let Some(digest) = &input.index_sha256 {
        let index = select_file(&format!("{path}.crai"), "crai", digest)?;
        if index.stamp.handle == files[0].stamp.handle {
            return Err(invalid_portable());
        }
        files.push(index);
    }
    // A portable check has no known original against which to test aliases.
    // Do not let a second directory entry name a file outside the chosen tree.
    for file in &files {
        let handle = file.stamp.handle.as_file();
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            if handle.metadata()?.nlink() != 1 {
                return Err(denied());
            }
        }
        #[cfg(windows)]
        if winapi_util::file::information(handle)?.number_of_links() != 1 {
            return Err(denied());
        }
    }
    Ok(files)
}

/// When the original is still accessible, selecting it (or a second name
/// pointing at the same file) does not constitute checking another copy.
/// The digest remains usable when the original was moved or is unavailable.
fn distinct_copy(app: &App, source: &Job, files: &[Expected]) -> AppResult<()> {
    let main = source.output_path.as_deref().ok_or_else(invalid)?;
    let result = source.result.as_ref().ok_or_else(invalid)?;
    for (i, file) in files.iter().enumerate() {
        let (original, suffix, len, hash) = if i == 0 {
            (
                main.to_owned(),
                if source.kind == JobKind::ReadsCram {
                    "cram"
                } else {
                    "zip"
                },
                "bytes",
                "sha256",
            )
        } else {
            (format!("{main}.crai"), "crai", "index_bytes", "index_sha256")
        };
        let original = Path::new(&original);
        if file.stamp.path == original
            || select(app, original, suffix, &result[len], &result[hash])
                .is_ok_and(|other| other.stamp.handle == file.stamp.handle)
        {
            return Err(AppError::new(ErrorCode::SameFile).with_messages(
                "所选文件或索引指向原输出，请选择另一份副本或复查原输出",
                "This file or index points to the original. Choose a separate copy or check the original output.",
            ));
        }
    }
    Ok(())
}

fn select_all(app: &App, source: &Job, copy: Option<&str>) -> AppResult<Vec<Expected>> {
    let path = copy.or(source.output_path.as_deref()).ok_or_else(invalid)?;
    let result = source.result.as_ref().ok_or_else(invalid)?;
    let cram = source.kind == JobKind::ReadsCram;
    let main = select(
        app,
        Path::new(path),
        if cram { "cram" } else { "zip" },
        &result["bytes"],
        &result["sha256"],
    )?;
    let mut all = vec![main];
    if cram {
        let idx = select(
            app,
            Path::new(&format!("{path}.crai")),
            "crai",
            &result["index_bytes"],
            &result["index_sha256"],
        )?;
        if idx.stamp.handle == all[0].stamp.handle {
            return Err(invalid());
        }
        all.push(idx);
    }
    if copy.is_some() {
        distinct_copy(app, source, &all)?;
    }
    Ok(all)
}

pub(crate) async fn prepare(app: &App, req: &CreateJobRequest, params: &mut Value) -> AppResult<PathBuf> {
    if let Some(input) = &req.recovered {
        let allowed = CreateJobRequest {
            kind: JobKind::PackVerify,
            recovered: Some(input.clone()),
            client_request_id: req.client_request_id.clone(),
            ..Default::default()
        };
        if params["request"] != json!(allowed) {
            return Err(invalid());
        }
        return recovered::prepare(app, input, params).await;
    }
    if let Some(portable) = &req.portable {
        // Only these fields are meaningful. Compare the serialized request to
        // a clean one so a newly introduced input cannot silently mix modes.
        let allowed = CreateJobRequest {
            kind: JobKind::PackVerify,
            portable: Some(portable.clone()),
            reference_id: req.reference_id.clone(),
            client_request_id: req.client_request_id.clone(),
            ..Default::default()
        };
        if params["request"] != json!(allowed) {
            return Err(invalid_portable());
        }
        let selected = portable_files(app, &portable.path, portable)?;
        match (&req.reference_id, &portable.reference_sha256) {
            (Some(id), Some(hash)) if !id.trim().is_empty() && valid_digest(hash) => {
                reference(app, id).await.map_err(for_reads).map_err(clean_error)?;
                params["reference_id"] = json!(id);
                params["request"]["portable"]["reference_sha256"] = json!(hash.to_ascii_lowercase());
            }
            (None, None) => {}
            _ => {
                return Err(AppError::invalid(
                    "请同时选择已验证的参考并提供对应的 SHA-256，或同时留空",
                    "Choose a verified reference with its SHA-256 or omit both.",
                ))
            }
        }
        params["portable"] = json!(true);
        params["create_index"] = json!(false);
        params["quickcheck_after"] = json!(false);
        // Hex case is not significant for idempotency or retry.
        params["request"]["portable"]["sha256"] = json!(portable.sha256.to_ascii_lowercase());
        if let Some(hash) = &portable.index_sha256 {
            params["request"]["portable"]["index_sha256"] = json!(hash.to_ascii_lowercase());
        }
        return Ok(selected[0].stamp.path.clone());
    }
    let input = req.verification.as_ref().ok_or_else(invalid)?;
    if req.output_dir.is_some()
        || req.output_name.is_some()
        || req.reference_id.is_some()
        || req.file_id.is_some()
        || req.second_file_id.is_some()
        || req.target_reference_id.is_some()
        || req.instrument.is_some()
        || req.resumable
    {
        return Err(invalid());
    }
    let source = recorded(app, &input.source_job_id).await?;
    let selected = select_all(app, &source, input.copy_path.as_deref())?;
    params["source_job_id"] = json!(source.id);
    params["copy"] = json!(input.copy_path.is_some());
    params["create_index"] = json!(false);
    params["quickcheck_after"] = json!(false);
    Ok(selected[0].stamp.path.clone())
}

// Restart and retry must never silently switch to a different verification
// mode if private provenance metadata is missing or inconsistent.
pub(crate) fn check_recovered_request(job: &Job, req: &CreateJobRequest) -> AppResult<()> {
    let p = &job.params;
    if req.kind != JobKind::PackVerify {
        return Err(invalid());
    }
    if let Some(input) = &req.recovered {
        let allowed = CreateJobRequest {
            kind: JobKind::PackVerify,
            recovered: Some(input.clone()),
            client_request_id: req.client_request_id.clone(),
            ..Default::default()
        };
        if json!(allowed) != json!(req)
            || p["recovered"] != true
            || p["source_job_id"] != input.source_job_id
            || p.get("portable").is_some()
            || p.get("copy").is_some()
            || !matches!(p["source_kind"].as_str(), Some("reads_zip" | "instrument_zip"))
            || match &input.receipt {
                Some(receipt) => p["from_receipt"] != true || p["source_kind"] != receipt["kind"],
                None => p.get("from_receipt").is_some(),
            }
        {
            return Err(invalid());
        }
    } else if p.get("recovered").is_some() || p.get("from_receipt").is_some() {
        return Err(invalid());
    }
    Ok(())
}

pub(crate) async fn execute(ctx: &Ctx) -> FResult<Value> {
    let selected = folder::source(&ctx.app, &ctx.job.id).await?;
    let req: CreateJobRequest = serde_json::from_value(ctx.job.params["request"].clone()).map_err(|_| invalid())?;
    check_recovered_request(&ctx.job, &req)?;
    if let Some(input) = req.recovered {
        return recovered::execute(ctx, PathBuf::from(selected), &input).await;
    }
    let (files, source, reference_hash) = if ctx.flag("portable") {
        let expected =
            serde_json::from_value(ctx.job.params["request"]["portable"].clone()).map_err(|_| invalid_portable())?;
        let files = portable_files(&ctx.app, &selected, &expected)?;
        if ctx.param_str("reference_id").is_some() != expected.reference_sha256.is_some() {
            return Err(invalid_portable().into());
        }
        (files, None, expected.reference_sha256)
    } else {
        let id = ctx.param_str("source_job_id").ok_or_else(invalid)?;
        let source = recorded(&ctx.app, &id).await?;
        let files = select_all(&ctx.app, &source, ctx.flag("copy").then_some(selected.as_str()))?;
        (files, Some(source), None)
    };
    if files[0].stamp.path != Path::new(&selected) {
        return Err(changed().into());
    }
    ctx.set_state(JobState::Verifying, "verifying").await?;
    for (i, expected) in files.iter().enumerate() {
        ctx.check_cancel()?;
        let stage = if i == 0 {
            "SHA-256 · 归档成品 / Archive"
        } else {
            "SHA-256 · CRAI"
        };
        ctx.stage(stage, ProgressKind::Exact, Some(0.0)).await;
        let file = tokio::fs::File::open(&expected.stamp.path).await?.into_std().await;
        if Handle::from_file(file.try_clone()?)? != expected.stamp.handle {
            return Err(changed().into());
        }
        let got = jobs::hash_open(ctx, file, jobs::HashAlgo::Sha256).await?;
        if !expected.digest.eq_ignore_ascii_case(&got) {
            if source.is_none() {
                return Err(AppError::new(ErrorCode::ChecksumFailed).into());
            }
            return Err(mismatch(true).into());
        }
    }
    if let Some(hash) = &reference_hash {
        ctx.check_cancel()?;
        let (info, stamp) = archive_reference(ctx).await?;
        let stamp = stamp.ok_or_else(wrong_reference)?;
        stamp.validate(&ctx.app).map_err(clean_error)?;
        if files.iter().any(|f| f.stamp.handle == stamp.handle) {
            return Err(AppError::new(ErrorCode::SameFile).into());
        }
        if !info["sha256"]
            .as_str()
            .is_some_and(|digest| hash.eq_ignore_ascii_case(digest))
        {
            return Err(AppError::new(ErrorCode::ReferenceMismatch).with_messages(
                "参考 FASTA 的 SHA-256 与清单不一致，请核对原始字节（包括换行和标题）",
                "The reference FASTA SHA-256 differs from the supplied checksum. Check its exact bytes, including line endings and headers.",
            ).into());
        }
    }
    for expected in &files {
        expected.stamp.validate(&ctx.app).map_err(clean_error)?;
    }
    ctx.check_cancel()?;
    let mut result = json!({
        "verified":true,
        "bytes":files[0].stamp.bytes, "index_bytes":files.get(1).map_or(0, |f|f.stamp.bytes),
    });
    if let Some(source) = source {
        if ctx.flag("copy") {
            distinct_copy(&ctx.app, &source, &files)?;
        }
        result["source_job_id"] = json!(source.id);
        result["source_kind"] = json!(source.kind);
        result["copy"] = json!(ctx.flag("copy"));
    } else {
        result["portable"] = json!(true);
        if reference_hash.is_some() {
            result["reference_verified"] = json!(true);
        }
    }
    ctx.check_cancel()?;
    Ok(result)
}
