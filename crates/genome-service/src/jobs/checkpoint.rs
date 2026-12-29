// SPDX-License-Identifier: AGPL-3.0-only
//! Opt-in chromosome checkpoints for sorted CRAM/BAM. Keep verified pieces in
//! private storage until publish or explicit discard. Never append to a stream.
use super::*;
use genome_tools::samtools::Tools;
use same_file::Handle;
use std::fs::{self, File};

// Close-on-exec still allows a concurrent fork to hold the same open file
// description briefly. Dropping the file alone may leave the next retry
// locked out. Release our lock explicitly, including on validation errors.
struct CheckpointLock(File);

impl Drop for CheckpointLock {
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}

pub(crate) struct Session {
    pub(crate) root: PathBuf,
    _lock: CheckpointLock,
    directory: Option<Handle>,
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
        Self::acquire(&app.cfg.private_dir(), checkpoint_id(job)?, true)
    }

    fn acquire(dir: &Path, id: &str, create: bool) -> AppResult<Self> {
        if !valid_id(id) {
            return Err(conflict());
        }
        let base = genome_core::paths::canonical(dir)?;
        if dir.is_symlink()
            || base
                != genome_core::paths::canonical(dir.parent().ok_or_else(conflict)?)?
                    .join(dir.file_name().ok_or_else(conflict)?)
        {
            return Err(conflict());
        }
        let root = base.join(id);
        let lock_path = base.join(format!("{id}.lock"));
        if lock_path.is_symlink() || (lock_path.try_exists()? && !lock_path.is_file()) {
            return Err(conflict());
        }
        let lock = File::options()
            .write(true)
            .create(true)
            .truncate(false)
            .open(&lock_path)?;
        lock.try_lock().map_err(|_| conflict())?;
        let lock = CheckpointLock(lock);
        if root.is_symlink() || genome_core::paths::canonical(&lock_path)? != lock_path {
            return Err(conflict());
        }
        if create && !root.try_exists()? {
            let builder = &mut fs::DirBuilder::new();
            #[cfg(unix)]
            {
                use std::os::unix::fs::DirBuilderExt;
                builder.mode(0o700);
            }
            builder.create(&root)?;
        }
        let directory = if root.try_exists()? {
            if root.is_symlink() || !root.is_dir() || genome_core::paths::canonical(&root)? != root {
                return Err(conflict());
            }
            inspect(&root, false)?;
            Some(Handle::from_path(&root)?)
        } else {
            None
        };
        Ok(Self {
            root,
            _lock: lock,
            directory,
            reused: 0,
            total: 0,
            records: 0,
        })
    }
    pub(crate) fn clear(&self) -> AppResult<()> {
        let Some(handle) = self.directory.as_ref() else {
            return if self.root.is_symlink() || self.root.try_exists()? {
                Err(conflict())
            } else {
                Ok(())
            };
        };
        if self.root.is_symlink()
            || genome_core::paths::canonical(&self.root)? != self.root
            || &Handle::from_path(&self.root)? != handle
        {
            return Err(conflict());
        }
        // Never recursively remove an unchecked tree. A new, unknown entry
        // makes remove_dir fail instead of silently removing unrelated data.
        let entries = inspect(&self.root, false)?;
        for path in entries {
            if path.is_symlink()
                || genome_core::paths::canonical(&path)? != path
                || &Handle::from_path(&self.root)? != handle
            {
                return Err(conflict());
            }
            if path.is_dir() {
                fs::remove_dir(path)?;
            } else {
                fs::remove_file(path)?;
            }
        }
        if self.root.is_symlink() || &Handle::from_path(&self.root)? != handle {
            return Err(conflict());
        }
        fs::remove_dir(&self.root)?;
        Ok(())
    }
}

fn valid_id(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
}

fn checkpoint_id(job: &Job) -> AppResult<&str> {
    job.params["checkpoint_id"]
        .as_str()
        .filter(|id| valid_id(id))
        .ok_or_else(conflict)
}

// Temp directories from an interrupted conversion may still contain a staged
// index or a shard. Limit traversal to that one extra level.
fn inspect(dir: &Path, temporary: bool) -> AppResult<Vec<PathBuf>> {
    let mut allowed = Vec::new();
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        let name = entry.file_name();
        let name = name.to_str().ok_or_else(conflict)?;
        let kind = entry.file_type()?;
        if kind.is_symlink() || genome_core::paths::canonical(&path)? != path {
            return Err(conflict());
        }
        let tmp = name
            .strip_prefix(".tmp")
            .is_some_and(|s| s.len() == 6 && s.bytes().all(|b| b.is_ascii_alphanumeric()));
        let numbered = name.split_once('.').is_some_and(|(n, ext)| {
            n.parse::<u16>().is_ok_and(|i| i <= 257)
                && (if temporary {
                    ext == "part"
                } else {
                    matches!(ext, "bam" | "cram" | "sha256")
                })
        });
        if kind.is_dir() && tmp && !temporary {
            allowed.extend(inspect(&path, true)?);
        } else if !(kind.is_file()
            && (numbered
                || tmp
                || if temporary {
                    matches!(name, "source.csi" | "source.crai" | "shard.bam" | "segments.list")
                } else {
                    name == "source.json"
                }))
        {
            return Err(conflict());
        }
        allowed.push(path);
    }
    Ok(allowed)
}

pub async fn discard(app: &App, id: &str) -> AppResult<()> {
    let job = get(app, id).await?;
    if !job.state.is_terminal() {
        return Err(conflict());
    }
    let base = app.cfg.private_dir();
    let db = app.db.clone();
    // Claim the group first: a forbidden discard must never take a lock
    // away from a queued retry. Do not hold SQLite across file operations.
    let result = tokio::task::spawn_blocking(move || {
        let key = checkpoint_id(&job)?;
        db.with(|c| store::begin_discard(c, &job.id, key))?;
        let session = Session::acquire(&base, key, false)?;
        // Another request may have finished this cleanup between the
        // transaction and the nonblocking lock. Check again under the lock.
        let current = db.with(|c| store::get(c, &job.id))?.ok_or_else(conflict)?;
        if checkpoint_id(&current)? != key || current.params["discard_pending"] != true {
            return Err(conflict());
        }
        session.clear()?;
        db.with(|c| store::finish_discard(c, key))
    })
    .await
    .map_err(AppError::internal)?;
    let updates = match result {
        Ok(updates) => updates,
        Err(error) => {
            if let Ok(current) = get(app, id).await {
                app.emit(Event::JobUpdated(current));
            }
            return Err(error);
        }
    };
    for updated in updates {
        app.emit(Event::JobUpdated(updated));
    }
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

pub(super) async fn convert(
    ctx: &Ctx,
    tools: &Tools,
    input: &Path,
    reference: &Path,
    clean_header: Option<&Path>,
    part: &Path,
) -> FResult<Session> {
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
    let mut cmd = tools.sam().args(["cat", "--no-PG"]);
    if let Some(header) = clean_header {
        // CRAM segments carry the FASTA path in @SQ UR. The output must not.
        cmd = cmd.arg("-h").arg(header);
    }
    let cmd = cmd.arg("-o").arg(part).arg("-b").arg(list);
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

#[cfg(test)]
mod tests {
    use super::*;
    const ID: &str = "0123456789abcdef0123456789abcdef";

    #[test]
    fn releasing_a_checkpoint_does_not_wait_for_inherited_handles() -> AppResult<()> {
        let tmp = tempfile::tempdir()?;
        let base = tmp.path().join("local-analysis");
        fs::create_dir(&base)?;
        let first = Session::acquire(&base, ID, true)?;
        // Duplicate the open file description without racing a real fork.
        let inherited = first._lock.0.try_clone()?;
        assert!(Session::acquire(&base, ID, false).is_err());
        drop(first);
        let second = Session::acquire(&base, ID, false)?;
        drop(inherited);
        assert!(Session::acquire(&base, ID, false).is_err());
        second.clear()?;
        drop(second);
        Session::acquire(&base, ID, false)?.clear()?;
        Ok(())
    }

    #[test]
    fn lock_and_inventory_protect_adjacent_and_unexpected_files() -> AppResult<()> {
        let tmp = tempfile::tempdir()?;
        let base = tmp.path().join("local-analysis");
        fs::create_dir(&base)?;
        for key in ["", "..", "../outside", "0123456789abcdef0123456789abcde/"] {
            assert!(Session::acquire(&base, key, false).is_err());
        }
        let missing = Session::acquire(&base, ID, false)?;
        missing.clear()?;
        assert!(!missing.root.exists());
        drop(missing);
        let cp = Session::acquire(&base, ID, true)?;
        assert!(Session::acquire(&base, ID, false).is_err());
        let neighbor = Session::acquire(&base, "00000000000000000000000000000000", true)?;
        fs::write(neighbor.root.join("0.bam"), b"keep")?;
        for name in ["0.bam", "0.sha256", "source.json", ".tmp1234aB"] {
            fs::write(cp.root.join(name), b"segment")?;
        }
        let staging = cp.root.join(".tmpabc123");
        fs::create_dir(&staging)?;
        fs::write(staging.join("0.part"), b"part")?;
        fs::write(staging.join("unexpected"), b"keep")?;
        assert_eq!(cp.clear().unwrap_err().code, ErrorCode::Conflict);
        assert_eq!(fs::read(cp.root.join("0.bam"))?, b"segment");
        drop(cp);
        assert!(Session::acquire(&base, ID, false).is_err());
        assert_eq!(fs::read(staging.join("unexpected"))?, b"keep");
        fs::remove_file(staging.join("unexpected"))?;
        Session::acquire(&base, ID, false)?.clear()?;
        assert!(!base.join(ID).exists());
        assert_eq!(fs::read(neighbor.root.join("0.bam"))?, b"keep");
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn substituted_directory_and_symlinks_are_not_owned() -> AppResult<()> {
        use std::os::unix::fs::symlink;
        let tmp = tempfile::tempdir()?;
        let base = tmp.path().join("local-analysis");
        fs::create_dir(&base)?;
        let cp = Session::acquire(&base, ID, true)?;
        let original = base.join("original");
        fs::rename(&cp.root, &original)?;
        fs::create_dir(&cp.root)?;
        fs::write(cp.root.join("0.bam"), b"keep")?;
        assert_eq!(cp.clear().unwrap_err().code, ErrorCode::Conflict);
        assert_eq!(fs::read(cp.root.join("0.bam"))?, b"keep");
        drop(cp);
        fs::rename(base.join(ID), base.join("other"))?;
        symlink(base.join("other").join("0.bam"), original.join("0.bam"))?;
        symlink(&original, base.join(ID))?;
        assert!(Session::acquire(&base, ID, false).is_err());
        fs::remove_file(base.join(ID))?;
        fs::rename(original, base.join(ID))?;
        assert!(Session::acquire(&base, ID, false).is_err());
        Ok(())
    }
}
