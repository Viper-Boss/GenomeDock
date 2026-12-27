// SPDX-License-Identifier: AGPL-3.0-only
//! Compare saved outputs and backup copies to the completed job's
//! byte lengths and SHA-256 digests. No extraction, indexing, registration
//! or reference lookup. Verification still works after moving the originals.
use super::*;
use genome_core::model::Job;

fn invalid() -> AppError {
    AppError::invalid(
        "请选择已有完整校验记录的归档任务和相同类型的文件",
        "Choose a completed archive with recorded checksums and the same file type.",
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

fn select(app: &App, path: &Path, extension: &str, bytes: &Value, digest: &Value) -> AppResult<Expected> {
    let bytes = bytes.as_u64().filter(|n| *n > 0).ok_or_else(invalid)?;
    let digest = digest
        .as_str()
        .filter(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
        .ok_or_else(invalid)?;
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
    if meta.len() != bytes {
        return Err(mismatch(false));
    }
    let stamp = Stamp::read(app, &path).map_err(clean_error)?;
    if stamp.bytes != bytes {
        return Err(mismatch(false));
    }
    Ok(Expected {
        stamp,
        digest: digest.into(),
    })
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

pub(crate) async fn execute(ctx: &Ctx) -> FResult<Value> {
    let id = ctx.param_str("source_job_id").ok_or_else(invalid)?;
    let source = recorded(&ctx.app, &id).await?;
    let selected = folder::source(&ctx.app, &ctx.job.id).await?;
    let files = select_all(&ctx.app, &source, ctx.flag("copy").then_some(selected.as_str()))?;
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
            return Err(mismatch(true).into());
        }
    }
    for expected in &files {
        expected.stamp.validate(&ctx.app).map_err(clean_error)?;
    }
    if ctx.flag("copy") {
        distinct_copy(&ctx.app, &source, &files)?;
    }
    ctx.check_cancel()?;
    Ok(json!({
        "verified":true, "source_job_id":source.id, "source_kind":source.kind,
        "bytes":files[0].stamp.bytes, "index_bytes":files.get(1).map_or(0, |f|f.stamp.bytes),
        "copy":ctx.flag("copy")
    }))
}
