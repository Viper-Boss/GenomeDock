// SPDX-License-Identifier: AGPL-3.0-only
//! Opt-in chromosome checkpoints for sorted CRAM/BAM. Keep verified pieces in
//! private storage until publish or explicit discard. Never append to a stream.
use super::*;
use genome_tools::samtools::Tools;
use std::fs::{self, File};

pub(crate) struct Session {
    pub(crate) root: PathBuf,
    _lock: File,
    pub reused: usize,
    pub total: usize,
    pub records: u64,
}

pub(crate) fn conflict() -> AppError {
    AppError::new(ErrorCode::Conflict).with_messages(
        "断点正被使用或输入、参考、引擎已变化，请检查后清除旧断点",
        "Checkpoint busy or source, reference or engine changed. Check before discarding.",
    )
}
impl Session {
    pub(crate) fn open(app: &App, job: &Job) -> AppResult<Self> {
        let id = job.params["checkpoint_id"]
            .as_str()
            .filter(|s| s.len() == 32 && s.bytes().all(|c| c.is_ascii_hexdigit()))
            .ok_or_else(conflict)?;
        let base = genome_core::paths::canonical(&app.cfg.private_dir())?;
        let root = base.join(id);
        let lock = File::options()
            .write(true)
            .create(true)
            .truncate(false)
            .open(base.join(format!("{id}.lock")))?;
        lock.try_lock().map_err(|_| conflict())?;
        if !root.try_exists()? {
            let builder = &mut fs::DirBuilder::new();
            #[cfg(unix)]
            {
                use std::os::unix::fs::DirBuilderExt;
                builder.mode(0o700);
            }
            builder.create(&root)?;
        }
        if root.is_symlink() || !root.is_dir() || genome_core::paths::canonical(&root)? != root {
            return Err(conflict());
        }
        Ok(Self {
            root,
            _lock: lock,
            reused: 0,
            total: 0,
            records: 0,
        })
    }
    pub(crate) fn clear(&self) -> std::io::Result<()> {
        fs::remove_dir_all(&self.root)
    }
}

pub async fn discard(app: &App, id: &str) -> AppResult<()> {
    let job = get(app, id).await?;
    if !job.state.is_terminal() {
        return Err(conflict());
    }
    Session::open(app, &job)?.clear()?;
    Ok(())
}

fn groups(header: &genome_core::header::SamHeader) -> AppResult<Vec<Vec<String>>> {
    let mut seen = std::collections::HashSet::new();
    let mut groups = vec![];
    let mut chunk = vec![];
    let mut size = 0u64;
    for row in &header.sequences {
        let name = &row.name;
        if name.is_empty()
            || name.starts_with('-')
            || matches!(name.as_str(), "." | "*")
            || name.len() > 255
            || name.contains(['{', '}'])
            || !seen.insert(name)
            || row.length == 0
        {
            return Err(AppError::invalid(
                "此序列名称或长度不支持分段",
                "Unsupported sequence name or length for checkpoints",
            ));
        }
        // Whole references only. No overlapping intervals or duplicate reads.
        if !chunk.is_empty() && (size.saturating_add(row.length) > 128_000_000 || chunk.len() >= 64) {
            groups.push(std::mem::take(&mut chunk));
            size = 0;
        }
        size = size.saturating_add(row.length);
        chunk.push(if name.contains(':') {
            format!("{{{name}}}")
        } else {
            name.clone()
        });
    }
    if chunk.is_empty() || header.sort_order.as_deref() != Some("coordinate") || groups.len() > 256 {
        return Err(conflict());
    }
    groups.push(chunk);
    groups.push(vec!["*".into()]);
    Ok(groups)
}

async fn count(ctx: &Ctx, tools: &Tools, path: &Path, reference: &Path) -> FResult<u64> {
    let cmd = tools.sam().args(["view", "-c", "-T"]).arg(reference).arg(path);
    let output = ctx.run_tools(vec![cmd], "count_records", None, vec![]).await?;
    Ok(output.stdout_text().trim().parse().map_err(AppError::internal)?)
}
pub(crate) fn save(path: &Path, bytes: &[u8]) -> AppResult<()> {
    let mut file = tempfile::NamedTempFile::new_in(path.parent().ok_or_else(conflict)?)?;
    file.write_all(bytes)?;
    file.as_file().sync_all()?;
    file.persist_noclobber(path).map_err(|e| AppError::from(e.error))?;
    Ok(())
}

pub(super) async fn convert(ctx: &Ctx, tools: &Tools, input: &Path, reference: &Path, part: &Path) -> FResult<Session> {
    let mut cp = Session::open(&ctx.app, &ctx.job)?;
    let reference = ctx.app.policy.check_existing(reference)?;
    let mut fai = reference.as_os_str().to_owned();
    fai.push(".fai");
    let fai = ctx.app.policy.check_existing(Path::new(&fai))?;
    let decode = ctx.job.kind == JobKind::CramToBam;
    ctx.stage("checkpoint_sha256", ProgressKind::Exact, Some(0.)).await;
    let identity = json!({
        "schema":1,"input":hash_file(ctx,input,HashAlgo::Sha256).await?,
        "reference":hash_file(ctx,&reference,HashAlgo::Sha256).await?,
        "fai":hash_file(ctx,&fai,HashAlgo::Sha256).await?,
        "tool":hash_file(ctx,&tools.samtools,HashAlgo::Sha256).await?,
        "decode":decode,"threads":ctx.threads()
    });
    let key = cp.root.join("source.json");
    let bytes = serde_json::to_vec(&identity).map_err(AppError::internal)?;
    if key.exists() {
        if fs::read(&key)? != bytes {
            return Err(conflict().into());
        }
    } else {
        save(&key, &bytes)?;
    }
    let h = ctx
        .run_tools(vec![tools.view_header(input)], "checkpoint_header", None, vec![])
        .await?;
    let header = genome_core::header::SamHeader::parse(&h.stdout_text());
    let rid = ctx.param_str("reference_id").ok_or_else(conflict)?;
    let reference_rows = crate::references::contigs(&ctx.app, &rid).await?;
    // A registered FASTA can have been replaced since verification.
    let fasta = reference.clone();
    let cancel = ctx.cancel.clone();
    let fresh = tokio::task::spawn_blocking(move || {
        genome_core::fasta::digest_fasta(std::io::BufReader::new(File::open(fasta)?), |_| !cancel.is_cancelled())
    })
    .await
    .map_err(AppError::internal)??;
    ctx.check_cancel()?;
    if fresh != reference_rows {
        return Err(AppError::new(ErrorCode::ReferenceMismatch).into());
    }
    let report = genome_core::reference::match_contigs(&header.sequences, &reference_rows);
    if (decode && !report.allows_cram_decode()) || (!decode && !report.allows_cram_encode()) {
        return Err(AppError::new(ErrorCode::ReferenceMismatch).into());
    }
    let chunks = groups(&header)?;
    cp.total = chunks.len();
    // Stale work directories may survive an unclean shutdown. They are never trusted.
    let temp = tempfile::tempdir_in(&cp.root)?;
    let index = temp.path().join(if decode { "source.crai" } else { "source.csi" });
    ctx.run_tools(
        vec![tools.index(input, &index, !decode, ctx.threads())],
        "checkpoint_index",
        Some(input.into()),
        vec![],
    )
    .await?;
    let mut parts = Vec::new();
    let ext = if decode { "bam" } else { "cram" };
    for (n, group) in chunks.into_iter().enumerate() {
        ctx.check_cancel()?;
        let stage = format!("checkpoint {}/{}", n + 1, cp.total);
        let dest = cp.root.join(format!("{n}.{ext}"));
        let digest = dest.with_extension("sha256");
        let valid = dest.is_file()
            && digest.is_file()
            && fs::read_to_string(&digest)? == hash_file(ctx, &dest, HashAlgo::Sha256).await?;
        if valid {
            cp.reused += 1;
            ctx.stage(
                &format!("reused {}/{}", n + 1, cp.total),
                ProgressKind::Exact,
                Some((n + 1) as f64 / cp.total as f64),
            )
            .await;
        } else {
            for path in [&dest, &digest] {
                if path.try_exists()? {
                    fs::remove_file(path)?;
                }
            }
            check_space(&ctx.app, &cp.root, 1).await?;
            let tmp = temp.path().join(format!("{n}.part"));
            let cmd = tools
                .sam()
                .args([
                    "view",
                    "--no-PG",
                    "-@",
                    &ctx.threads().saturating_sub(1).to_string(),
                    if decode { "-b" } else { "-C" },
                    "-T",
                ])
                .arg(&reference)
                .arg("-o")
                .arg(&tmp)
                .arg("-X")
                .arg(input)
                .arg(&index)
                .args(group);
            ctx.run_tools(vec![cmd], &stage, None, vec![tmp.clone()]).await?;
            ctx.run_tools(vec![tools.quickcheck(&tmp)], "checkpoint_verify", None, vec![])
                .await?;
            let sha = hash_file(ctx, &tmp, HashAlgo::Sha256).await?;
            ctx.check_cancel()?;
            finalize(&tmp, &dest)?;
            save(&digest, sha.as_bytes())?;
        }
        parts.push(dest);
    }
    ctx.check_cancel()?;
    let joined_size = parts
        .iter()
        .try_fold(0u64, |sum, p| fs::metadata(p).map(|m| sum.saturating_add(m.len())))?;
    check_space(&ctx.app, part.parent().ok_or_else(conflict)?, joined_size).await?;
    // Avoid command-line length limits on deep Windows paths.
    let list = temp.path().join("segments.list");
    let mut files = String::new();
    for file in &parts {
        let name = file
            .to_str()
            .filter(|s| !s.contains(['\n', '\r']))
            .ok_or_else(conflict)?;
        files.push_str(name);
        files.push('\n');
    }
    save(&list, files.as_bytes())?;
    let cmd = tools.sam().args(["cat", "--no-PG", "-o"]).arg(part).arg("-b").arg(list);
    ctx.run_tools(vec![cmd], "checkpoint_join", None, vec![part.into()])
        .await?;
    cp.records = count(ctx, tools, input, &reference).await?;
    if cp.records != count(ctx, tools, part, &reference).await? {
        return Err(AppError::invalid("分段合并后记录数不一致", "Record count changed after joining").into());
    }
    for (key, path) in [
        ("input", input),
        ("reference", reference.as_path()),
        ("fai", fai.as_path()),
    ] {
        if identity[key] != hash_file(ctx, path, HashAlgo::Sha256).await? {
            return Err(conflict().into());
        }
    }
    Ok(cp)
}
