// SPDX-License-Identifier: AGPL-3.0-only
//! Queue and publish a private archive of selected instrument files.
//! The input folder is persisted only in the private job input column.
use super::*;
use genome_core::paths::validate_file_name;
use instrument::Preview;
use tokio::sync::Semaphore;

static PREVIEWS: Semaphore = Semaphore::const_new(2);

fn invalid_folder() -> AppError {
    AppError::invalid(
        "请预览有可归档文件的目录，确认相对路径及隐私提示",
        "Preview a folder with supported files and confirm the relative names and privacy notice.",
    )
}

fn out_of_tree(root: &Path, out: &Path) -> AppResult<()> {
    // Check physical ancestors too: a case alias on a case-insensitive
    // filesystem must not make an output under the input folder look safe.
    if out.starts_with(root)
        || out
            .ancestors()
            .skip(1)
            .any(|p| same_file::is_same_file(p, root).unwrap_or(true))
    {
        return Err(AppError::new(ErrorCode::PathForbidden).with_messages(
            "输出目录必须在原始仪器目录之外",
            "Choose an output folder outside the instrument directory.",
        ));
    }
    Ok(())
}

pub(crate) async fn preview(app: &App, root: PathBuf) -> AppResult<Preview> {
    let permit = PREVIEWS.acquire().await.map_err(AppError::internal)?;
    let policy = app.policy.clone();
    let cancel = CancellationToken::new();
    let _stop_on_disconnect = cancel.clone().drop_guard();
    let result = tokio::task::spawn_blocking(move || {
        let _permit = permit;
        instrument::preview(&policy, &root, &cancel)
    })
    .await
    .map_err(AppError::internal)?;
    result.map_err(|mut e| {
        e.detail = None;
        e
    })
}

pub(crate) async fn prepare(app: &App, req: &CreateJobRequest, params: &mut Value) -> AppResult<(PathBuf, PathBuf)> {
    let request = req.instrument.as_ref().ok_or_else(invalid_folder)?;
    if !request.confirmed
        || request.fingerprint.len() != 64
        || !request.fingerprint.bytes().all(|b| b.is_ascii_hexdigit())
        || req.file_id.is_some()
        || req.second_file_id.is_some()
        || req.target_reference_id.is_some()
        || req.chain_path.is_some()
        || req.chain_id.is_some()
        || req.resumable
    {
        return Err(invalid_folder());
    }
    let root = instrument::checked_root(&app.policy, Path::new(&request.directory))?;
    let directory = req.output_dir.as_deref().ok_or_else(invalid_folder)?;
    let name = req
        .output_name
        .as_deref()
        .filter(|s| !s.is_empty())
        .unwrap_or("instrument.zip");
    validate_file_name(name)?;
    let dir = archive_output_directory(app, Path::new(directory))?;
    let out = app.policy.check_new_file(&dir.join(name))?;
    output(app, &out, false).await?;
    let summary = preview(app, root.clone()).await?;
    if summary.fingerprint != request.fingerprint {
        return Err(AppError::new(ErrorCode::Conflict).with_messages(
            "目录已变化，请重新预览后确认",
            "The folder changed. Review a new preview before confirming.",
        ));
    }
    if summary.files == 0 {
        return Err(invalid_folder());
    }
    out_of_tree(&root, &out)?;
    if let Some(rid) = &req.reference_id {
        let path = reference(app, rid).await.map_err(for_reads)?;
        Stamp::read(app, &path)?;
    }
    space::check_budget(
        app,
        out.parent().ok_or_else(invalid_folder)?,
        summary.estimated_output_bytes,
    )
    .await?;
    params["reference_id"] = json!(req.reference_id);
    params["create_index"] = json!(false);
    params["quickcheck_after"] = json!(false);
    params["estimated_output_bytes"] = json!(summary.estimated_output_bytes);
    Ok((root, out))
}

pub(crate) async fn source(app: &App, id: &str) -> AppResult<String> {
    let id = id.to_owned();
    app.db
        .call(move |db| genome_storage::jobs::input_path(db, &id))
        .await?
        .ok_or_else(invalid_folder)
}

pub(crate) async fn execute(ctx: &Ctx) -> FResult<Value> {
    let app = &ctx.app;
    let root = PathBuf::from(source(app, &ctx.job.id).await?);
    let out = PathBuf::from(ctx.job.output_path.as_deref().ok_or_else(invalid_folder)?);
    let parent = out.parent().ok_or_else(invalid_folder)?;
    let fingerprint = ctx.job.params["request"]["instrument"]["fingerprint"]
        .as_str()
        .ok_or_else(invalid_folder)?
        .to_owned();
    let needed = ctx.job.params["estimated_output_bytes"]
        .as_u64()
        .ok_or_else(invalid_folder)?;
    let root = instrument::checked_root(&app.policy, &root)?;
    output(app, &out, false).await?;
    out_of_tree(&root, &out)?;
    space::check_budget(app, parent, needed).await?;
    let (info, reference_stamp) = archive_reference(ctx).await?;
    ctx.stage("ZIP · 复核目录 / Check inventory", ProgressKind::Unsupported, None)
        .await;
    let storage: crate::settings::StorageSettings = app.get_setting(crate::settings::KEY_STORAGE).await?;
    let scratch = private_stage(parent)?;
    let part = scratch.path().join("result.zip");
    let p = part.clone();
    let policy = app.policy.clone();
    let input = root.clone();
    let metadata = info.clone();
    let (summary, inventory_sha256) = progress::run(ctx, move |meter| {
        instrument::write_archive(
            &policy,
            &input,
            &p,
            &fingerprint,
            &metadata,
            meter,
            storage.low_water_bytes,
        )
    })
    .await?;
    ctx.set_state(JobState::Verifying, "verifying").await?;
    ctx.stage("SHA-256 · 产物 / Output", ProgressKind::Unsupported, None)
        .await;
    let sha = jobs::hash_file(ctx, &part, jobs::HashAlgo::Sha256).await?;
    let bytes = part.metadata()?.len();
    // A large ZIP can spend a long time in the final hash pass.
    // Check the inventory once more before committing the result.
    let policy = app.policy.clone();
    let input = root.clone();
    let last = blocking(ctx, move |token| instrument::preview(&policy, &input, token)).await?;
    if summary.fingerprint != last.fingerprint {
        return Err(AppError::new(ErrorCode::Conflict)
            .with_messages(
                "目录在校验期间发生变化，请重新预览",
                "The folder changed during verification. Preview it again.",
            )
            .into());
    }
    if let Some(stamp) = reference_stamp {
        stamp.validate(app)?;
    }
    output(app, &out, false).await?;
    out_of_tree(&root, &out)?;
    ctx.begin_publish().await?;
    jobs::finalize(&part, &out)?;
    Ok(json!({
        "file_count":summary.files,"formats":summary.formats,"skipped":summary.skipped,
        "input_bytes":summary.bytes,"bytes":bytes,"sha256":sha,"reference":info,
        "inventory_sha256":inventory_sha256
    }))
}
