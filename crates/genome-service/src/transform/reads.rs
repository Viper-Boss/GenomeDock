// SPDX-License-Identifier: AGPL-3.0-only
//! Two distinct local operations on a single FASTQ or a matched R1/R2 pair.
//! A ZIP is a byte-preserving archive. A CRAM is a new alignment, never a
//! replacement for the original files. A selected reference is verified from
//! the actual FASTA, not inferred from read names, filenames or extensions.
mod archive;
mod check;
mod cram;
pub(crate) mod folder;
mod input;
mod instrument;
mod progress;
pub(crate) mod review;
pub(crate) mod verify;
mod zip_space;
use super::*;
use genome_core::{format::FileFormat, model::FileRecord};
use input::Stats;
use same_file::Handle;

pub(crate) fn archive_directory(app: &App, directory: &Path) -> AppResult<PathBuf> {
    instrument::checked_directory(&app.policy, directory)
}

fn changed() -> AppError {
    AppError::new(ErrorCode::Conflict).with_messages(
        "输入文件或参考已变更，请重新核对登记信息",
        "An input or reference changed. Check the registered files again.",
    )
}

fn wrong_input() -> AppError {
    AppError::invalid(
        "请选择一个 FASTQ 或配对的 R1、R2 文件，支持 gzip 压缩",
        "Choose one FASTQ file or a matching R1/R2 pair. Gzip is supported.",
    )
}

fn wrong_reference() -> AppError {
    AppError::new(ErrorCode::ReferenceMismatch).with_messages(
        "请核对所选参考的序列、长度及 MD5 校验值",
        "Check the sequences, lengths and digests of the selected reference.",
    )
}

// Shared FASTA validation is also used for VCF transforms. Keep read
// packing errors free of unrelated VCF and chain-file instructions.
fn for_reads(error: AppError) -> AppError {
    if error.code == ErrorCode::ReferenceMismatch {
        wrong_reference()
    } else {
        error
    }
}

fn failed_verification() -> AppError {
    AppError::new(ErrorCode::ChecksumFailed).with_messages(
        "打包后读回校验不一致，未保存输出。原文件仍在",
        "The read-back check failed. Output was not saved. Originals are unchanged.",
    )
}

// Keep a handle open throughout the job. Canonical paths alone cannot
// distinguish hard links or detect replacement at the same path.
#[derive(PartialEq, Eq)]
struct Stamp {
    path: PathBuf,
    handle: Handle,
    modified: std::time::SystemTime,
    bytes: u64,
}

impl Stamp {
    fn read(app: &App, path: &Path) -> AppResult<Self> {
        if app.policy.check_existing(path)? != path || path.is_symlink() {
            return Err(changed());
        }
        let meta = path.metadata()?;
        if !meta.is_file() || meta.len() == 0 {
            return Err(changed());
        }
        let handle = Handle::from_path(path)?;
        let stored = handle.as_file().metadata()?;
        if stored.len() != meta.len() || stored.modified()? != meta.modified()? {
            return Err(changed());
        }
        Ok(Self {
            path: path.into(),
            handle,
            bytes: meta.len(),
            modified: meta.modified()?,
        })
    }
    fn validate(&self, app: &App) -> AppResult<()> {
        if Self::read(app, &self.path)? != *self {
            return Err(changed());
        }
        Ok(())
    }
}

struct Input {
    stamp: Stamp,
    gzip: bool,
    expected: Option<String>,
}
impl Input {
    fn new(app: &App, f: &FileRecord) -> AppResult<Self> {
        if !matches!(f.format, FileFormat::Fastq | FileFormat::FastqGz) {
            return Err(wrong_input());
        }
        let stamp = Stamp::read(app, Path::new(&f.path))?;
        if stamp.bytes != f.byte_size
            || crate::files::mtime(&stamp.handle.as_file().metadata()?) != f.mtime
            || format::detect_path(&stamp.path)?.format != f.format
        {
            return Err(changed());
        }
        Ok(Self {
            stamp,
            gzip: f.format == FileFormat::FastqGz,
            expected: f.sha256.clone(),
        })
    }
}

async fn inputs(app: &App, first: &FileRecord, second: Option<&str>) -> AppResult<Vec<Input>> {
    let first = Input::new(app, first)?;
    let mut all = vec![first];
    if let Some(id) = second {
        let second = Input::new(app, &crate::files::get(app, id).await?)?;
        if all[0].stamp.handle == second.stamp.handle {
            return Err(AppError::new(ErrorCode::SameFile));
        }
        all.push(second);
    }
    Ok(all)
}

async fn output(app: &App, p: &Path, cram: bool) -> AppResult<Option<PathBuf>> {
    archive_directory(app, p.parent().ok_or_else(wrong_input)?)?;
    let extension = if cram { "cram" } else { "zip" };
    if p.extension().and_then(|e| e.to_str()) != Some(extension) || p.to_string_lossy().contains("##idx##") {
        return Err(AppError::invalid(
            format!("请使用 .{extension} 后缀并核对文件名"),
            format!("Check the file name and use the .{extension} suffix"),
        ));
    }
    let idx = cram.then(|| p.with_extension("cram.crai"));
    let stale = cram.then(|| p.with_extension("crai"));
    for f in std::iter::once(p).chain(idx.as_deref()).chain(stale.as_deref()) {
        if app.policy.check_new_file(f)? != f || f.is_symlink() || f.try_exists()? {
            return Err(AppError::new(ErrorCode::OutputExists));
        }
    }
    // A missing but still registered file must not silently be replaced.
    let path = p.to_string_lossy().into_owned();
    if app
        .db
        .call(move |db| genome_storage::files::get_by_path(db, &path))
        .await?
        .is_some()
    {
        return Err(AppError::new(ErrorCode::OutputExists));
    }
    Ok(idx)
}

pub(crate) async fn prepare(
    app: &App,
    req: &CreateJobRequest,
    first: &FileRecord,
    out: &Path,
    params: &mut Value,
) -> AppResult<u64> {
    let is_cram = req.kind == JobKind::ReadsCram;
    let reads = inputs(app, first, req.second_file_id.as_deref()).await?;
    output(app, out, is_cram).await?;
    if req.target_reference_id.is_some() || req.chain_id.is_some() || req.chain_path.is_some() || req.resumable {
        return Err(wrong_input());
    }
    let mut needed = 0u64;
    for r in &reads {
        let n = r.stamp.bytes;
        needed = needed.saturating_add(if is_cram {
            n.saturating_mul(if r.gzip { 16 } else { 4 })
        } else {
            n
        });
    }
    let ref_bytes = if let Some(id) = req.reference_id.as_deref() {
        let path = reference(app, id).await.map_err(for_reads)?;
        let stamp = Stamp::read(app, &path)?;
        if reads.iter().any(|r| r.stamp.handle == stamp.handle) {
            return Err(wrong_reference());
        }
        if is_cram && !(1..=4_000_000_000).contains(&references::get(app, id).await?.total_length) {
            return Err(wrong_reference());
        }
        stamp.bytes
    } else if is_cram {
        return Err(AppError::new(ErrorCode::ReferenceMissing));
    } else {
        0
    };
    params["second_file_id"] = json!(req.second_file_id);
    params["reference_id"] = json!(req.reference_id);
    params["create_index"] = json!(is_cram);
    params["quickcheck_after"] = json!(is_cram);
    if is_cram {
        realign::aligner(app).await?;
        app.tools().await?;
        // Use exactly the staged name expected by the shared alignment code.
        params["target_reference_id"] = json!(req.reference_id);
        Ok(needed.saturating_add(ref_bytes).saturating_add(128 << 20))
    } else {
        Ok(needed.saturating_add(needed.div_ceil(50)).saturating_add(16 << 20))
    }
}

fn reference_info(sha: &str, rows: &[ContigDigest]) -> Value {
    json!({"sha256":sha,"sequence_count":rows.len(),
        "bases":rows.iter().map(|r|r.length).sum::<u64>(),
        "assembly":crate::genes::assembly(rows)})
}

// Hash the same bytes used by digest_fasta in a single pass. A ZIP never
// needs to copy, index, transform, or include the reference itself.
fn inspect_reference(path: &Path, expected: &[ContigDigest], cancel: &CancellationToken) -> AppResult<Value> {
    struct Source(File, Sha256);
    impl Read for Source {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            let n = self.0.read(buf)?;
            self.1.update(&buf[..n]);
            Ok(n)
        }
    }
    let mut source = Source(File::open(path)?, Sha256::new());
    let rows = digest_fasta(BufReader::with_capacity(1 << 20, &mut source), |_| {
        !cancel.is_cancelled()
    })
    .map_err(|_| wrong_reference())?;
    if rows.is_empty() || rows != expected {
        return Err(wrong_reference());
    }
    Ok(reference_info(&hex::encode(source.1.finalize()), &rows))
}

fn make_manifest(inputs: &[Input], stats: &[Stats], reference: Value) -> AppResult<Value> {
    if inputs.len() != stats.len() || stats.is_empty() {
        return Err(wrong_input());
    }
    let mut files = Vec::new();
    for (i, (r, stat)) in inputs.iter().zip(stats).enumerate() {
        if stat.bytes != r.stamp.bytes
            || r.expected
                .as_ref()
                .is_some_and(|h| !h.eq_ignore_ascii_case(&stat.sha256))
        {
            return Err(changed());
        }
        let mut value = serde_json::to_value(stat).map_err(AppError::internal)?;
        value["entry"] = json!(format!("R{}.fastq{}", i + 1, if r.gzip { ".gz" } else { "" }));
        files.push(value);
    }
    if stats.len() == 2 && stats[0].sha256 == stats[1].sha256 {
        return Err(AppError::invalid(
            "两端文件内容完全相同，请核对 R1 和 R2",
            "The two files have identical contents. Check R1 and R2.",
        ));
    }
    Ok(json!({"schema":1,"layout":if inputs.len()==2{"paired"}else{"single"},"files":files,"reference":reference}))
}

async fn blocking<T: Send + 'static>(
    ctx: &Ctx,
    work: impl FnOnce(&CancellationToken) -> AppResult<T> + Send + 'static,
) -> FResult<T> {
    ctx.check_cancel()?;
    let token = ctx.cancel.clone();
    let result = tokio::task::spawn_blocking(move || work(&token))
        .await
        .map_err(AppError::internal)?;
    ctx.check_cancel()?;
    Ok(result?)
}

fn private_stage(parent: &Path) -> AppResult<tempfile::TempDir> {
    let mut builder = tempfile::Builder::new();
    builder.prefix(".reads-part-");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        builder.permissions(fs::Permissions::from_mode(0o700));
    }
    Ok(builder.tempdir_in(parent)?)
}

async fn archive_reference(ctx: &Ctx) -> FResult<(Value, Option<Stamp>)> {
    let Some(id) = ctx.param_str("reference_id") else {
        return Ok((Value::Null, None));
    };
    let path = reference(&ctx.app, &id).await.map_err(for_reads)?;
    let stamp = Stamp::read(&ctx.app, &path)?;
    ctx.stage("FASTA · SHA-256 + M5", ProgressKind::Unsupported, None).await;
    let expected = references::contigs(&ctx.app, &id).await?;
    let value = blocking(ctx, move |token| inspect_reference(&path, &expected, token)).await?;
    Ok((value, Some(stamp)))
}

pub(crate) async fn execute(ctx: &Ctx, first: &FileRecord) -> FResult<Value> {
    let app = &ctx.app;
    let is_cram = ctx.job.kind == JobKind::ReadsCram;
    let _guard = if is_cram {
        Some(app.tool_lock.read().await)
    } else {
        None
    };
    let out = PathBuf::from(ctx.job.output_path.as_deref().ok_or_else(wrong_input)?);
    let dest_index = output(app, &out, is_cram).await?;
    let parent = out.parent().ok_or_else(wrong_input)?;
    let estimated = ctx.job.params["estimated_output_bytes"]
        .as_u64()
        .ok_or_else(wrong_input)?;
    jobs::check_space(app, parent, estimated).await?;
    let inputs = inputs(app, first, ctx.param_str("second_file_id").as_deref()).await?;
    let paths: Vec<_> = inputs.iter().map(|r| r.stamp.path.clone()).collect();
    let scratch = private_stage(parent)?;
    let p = scratch.path();
    let (ref_info, reference_stamp, staged) = if is_cram {
        let id = ctx
            .param_str("reference_id")
            .ok_or_else(|| AppError::new(ErrorCode::ReferenceMissing))?;
        let path = reference(app, &id).await.map_err(for_reads)?;
        let stamp = Stamp::read(app, &path)?;
        let dst = stage_ref(ctx, p, "target_reference_id")
            .await
            .map_err(|error| match error {
                Fail::Error(e) => Fail::Error(for_reads(e)),
                Fail::Cancelled => Fail::Cancelled,
            })?;
        let info = reference_info(&dst.sha, &dst.rows.values().cloned().collect::<Vec<_>>());
        (info, Some(stamp), Some(dst))
    } else {
        let (info, stamp) = archive_reference(ctx).await?;
        (info, stamp, None)
    };
    let plan = if is_cram {
        let bases = ref_info["bases"]
            .as_u64()
            .filter(|n| (1..=4_000_000_000).contains(n))
            .ok_or_else(wrong_reference)?;
        Some(realign::resources::Plan::for_job(ctx, bases).await?)
    } else {
        None
    };
    ctx.stage("FASTQ · 准备检查 / Preparing", ProgressKind::Unsupported, None)
        .await;
    let original = paths.clone();
    let normalized = is_cram.then(|| p.to_owned());
    let storage: crate::settings::StorageSettings = app.get_setting(crate::settings::KEY_STORAGE).await?;
    let stats = progress::run(ctx, move |meter| {
        input::inspect(&original, normalized.as_deref(), meter, storage.low_water_bytes)
    })
    .await?;
    let manifest = make_manifest(&inputs, &stats, ref_info)?;
    let reads = stats.iter().map(|s| s.reads).sum::<u64>();
    let bases = stats.iter().map(|s| s.bases).sum::<u64>();
    let paired = stats.len() == 2;
    let mut record = json!({"reads":reads,"bases":bases,"paired":paired,"reference":manifest["reference"],
          "files":manifest["files"],"input_bytes":stats.iter().map(|s|s.bytes).sum::<u64>()});
    let part = if let (Some(dst), Some(plan)) = (staged, plan) {
        // Compressed input sizes can underestimate the working space by
        // orders of magnitude. Re-check using the actual normalized FASTQ
        // sizes before sorting, staging the BAM and building the CRAM.
        let normalized = if paired {
            p.join("r1.fq")
                .metadata()?
                .len()
                .saturating_add(p.join("r2.fq").metadata()?.len())
        } else {
            p.join("single.fq").metadata()?.len()
        };
        jobs::check_space(app, parent, normalized.saturating_mul(3).saturating_add(128 << 20)).await?;
        let mapped = cram::encode(ctx, p, &dst, &stats, plan).await?;
        record["mapped_reads"] = json!(mapped);
        record["resources"] = json!(plan);
        record["minimap2"] = json!(app.engines.read().await.minimap2.version);
        record["samtools"] = json!(app.engines.read().await.samtools.version);
        p.join("result.cram")
    } else {
        ctx.stage("ZIP · 准备归档 / Preparing", ProgressKind::Unsupported, None)
            .await;
        let part = p.join("result.zip");
        let temp = part.clone();
        progress::run(ctx, move |meter| {
            let budget = zip_space::Budget::new(storage.low_water_bytes, estimated);
            archive::write_archive(&temp, &paths, &manifest, meter, budget)
        })
        .await?;
        part
    };
    ctx.check_cancel()?;
    ctx.set_state(JobState::Verifying, "verifying").await?;
    ctx.stage("SHA-256 · 产物 / Output", ProgressKind::Unsupported, None)
        .await;
    record["sha256"] = json!(jobs::hash_file(ctx, &part, jobs::HashAlgo::Sha256).await?);
    record["bytes"] = json!(part.metadata()?.len());
    if let Some(stamp) = reference_stamp {
        stamp.validate(app)?;
    }
    for r in &inputs {
        r.stamp.validate(app)?;
    }
    let idx = p.join("result.cram.crai");
    if dest_index.is_some() {
        record["index_bytes"] = json!(idx.metadata()?.len());
        record["index_sha256"] = json!(jobs::hash_file(ctx, &idx, jobs::HashAlgo::Sha256).await?);
    }
    if output(app, &out, is_cram).await? != dest_index {
        return Err(changed().into());
    }
    // Close cancellation before the tiny no-clobber commit, so that a late
    // cancel can never mark a successfully published archive as "cancelled".
    ctx.begin_publish().await?;
    if let Some(index) = dest_index {
        jobs::publish_batch(&[(&idx, &index), (&part, &out)])?;
        if let Ok(f) = crate::files::register(app, &out.to_string_lossy(), true).await {
            record["output_file_id"] = json!(f.id);
            // The committed pair is valid even if catalog metadata could
            // not be persisted. Surface this separately from I/O failure.
            if let Some(id) = ctx.param_str("reference_id") {
                record["reference_bound"] = json!(references::bind(app, &f.id, Some(&id)).await.is_ok());
            }
        }
        app.emit(crate::events::Event::FilesChanged);
    } else {
        jobs::finalize(&part, &out)?;
    }
    Ok(record)
}
