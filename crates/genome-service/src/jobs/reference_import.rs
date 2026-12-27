// SPDX-License-Identifier: AGPL-3.0-only
//! Import local references without exposing partial FASTA or index files.
use super::*;
use genome_core::fasta::ContigDigest;
use genome_storage::references as refs;
use same_file::Handle;
use sha2::{Digest, Sha256};
use std::fs::File;
use std::io::{self, BufRead, BufReader, Seek};

fn changed() -> AppError {
    AppError::new(ErrorCode::Conflict).with_messages(
        "参考文件或索引已变更，请核对后重新导入",
        "The reference or its index changed. Check the files before importing again.",
    )
}

fn mismatch() -> AppError {
    AppError::new(ErrorCode::ChecksumFailed).with_messages(
        "参考序列与索引不一致，请保留原件并检查 FASTA 和 FAI",
        "The FASTA and its index disagree. Keep the originals and check both files.",
    )
}

// Called on the same DB connection as enqueue. An old job must never reset
// a later successful import or change the status of an active retry.
pub(super) fn check_available(db: &rusqlite::Connection, job: &NewJob) -> AppResult<()> {
    let id = job.params["reference_id"].as_str().ok_or_else(changed)?;
    let r = refs::get(db, id)?.ok_or_else(AppError::not_found)?;
    if r.validation_status == ValidationStatus::Verified
        || db
            .prepare_cached(
                "SELECT 1 FROM jobs WHERE type='reference_import'
        AND state NOT IN ('failed','cancelled','interrupted','completed')
        AND json_extract(params_json,'$.reference_id')=?1",
            )
            .and_then(|mut stmt| stmt.exists([id]))
            .map_err(AppError::internal)?
    {
        return Err(AppError::new(ErrorCode::InUse).with_messages(
            "参考已通过验证或正在导入，请刷新参考库",
            "This reference has been verified or is already being imported. Refresh the library.",
        ));
    }
    Ok(())
}

pub(super) fn mark_failed(db: &rusqlite::Connection, job: &Job) -> AppResult<()> {
    if let Some(id) = job.params["reference_id"].as_str() {
        db.execute(
            "UPDATE reference_genomes SET validation_status='failed'
                    WHERE id=?1 AND validation_status!='verified'",
            [id],
        )
        .map_err(AppError::internal)?;
    }
    Ok(())
}

pub(super) struct Source {
    path: PathBuf,
    handle: Handle,
    bytes: u64,
    version: String,
}

impl Source {
    pub(super) fn open(app: &App, path: &Path) -> AppResult<Self> {
        if path
            .to_str()
            .is_none_or(|s| s.contains("##idx##") || s.starts_with("//") || s.starts_with(r"\\"))
            || app.policy.check_existing(path)? != path
            || !path.symlink_metadata()?.is_file()
        {
            return Err(AppError::new(ErrorCode::PathForbidden));
        }
        let file = File::open(path)?;
        let meta = file.metadata()?;
        if !meta.is_file() || meta.len() == 0 {
            return Err(mismatch());
        }
        #[cfg(unix)]
        let identity = {
            use std::os::unix::fs::MetadataExt;
            (meta.dev(), meta.ino(), meta.ctime(), meta.ctime_nsec())
        };
        #[cfg(windows)]
        let identity = {
            let info = winapi_util::file::information(&file)?;
            (info.volume_serial_number(), info.file_index())
        };
        // Store only a change detector for jobs that wait in the queue.
        let stamp = format!("{identity:?} {:?} {}", meta.modified()?, meta.len());
        Ok(Self {
            path: path.to_owned(),
            handle: Handle::from_file(file)?,
            bytes: meta.len(),
            version: hex::encode(Sha256::digest(stamp)),
        })
    }
    pub(super) fn size(&self) -> u64 {
        self.bytes
    }
    pub(super) fn version(&self) -> &str {
        &self.version
    }

    fn reopen(&self, app: &App) -> AppResult<File> {
        let now = Self::open(app, &self.path)?;
        if now.handle != self.handle || now.version != self.version {
            return Err(changed());
        }
        Ok(now.handle.as_file().try_clone()?)
    }
}

// Interrupted is retried inside buffered readers and io::copy. Return an
// ordinary error at the compressed boundary and translate it outside flate2.
// Also poll on decoded blocks, even if the compressed input fits in RAM.
fn unpack(
    source: File,
    part: &Path,
    total: u64,
    progress: Arc<Mutex<u64>>,
    cancel: CancellationToken,
    reserve: u64,
) -> io::Result<()> {
    struct Counting {
        source: File,
        progress: Arc<Mutex<u64>>,
        cancel: CancellationToken,
    }
    impl Read for Counting {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            if self.cancel.is_cancelled() {
                return Err(io::Error::other("cancelled"));
            }
            let n = self.source.read(buf)?;
            *self.progress.lock().unwrap_or_else(|e| e.into_inner()) += n as u64;
            Ok(n)
        }
    }
    let input = Counting {
        source,
        progress: progress.clone(),
        cancel: cancel.clone(),
    };
    let mut stream = flate2::bufread::MultiGzDecoder::new(BufReader::with_capacity(1 << 20, input));
    let mut out = File::create_new(part)?;
    let mut block = vec![0; 1 << 20];
    let mut budget = 0;
    loop {
        if cancel.is_cancelled() {
            return Err(io::Error::from(io::ErrorKind::Interrupted));
        }
        let n = stream.read(&mut block)?;
        if n == 0 {
            break;
        }
        if n > budget {
            budget = 64 << 20;
            if crate::volume_space(part).is_some_and(|(_, avail)| avail < reserve.saturating_add(budget as u64)) {
                return Err(io::ErrorKind::StorageFull.into());
            }
        }
        out.write_all(&block[..n])?;
        budget -= n;
    }
    if *progress.lock().unwrap_or_else(|e| e.into_inner()) != total {
        return Err(io::ErrorKind::InvalidData.into());
    }
    out.sync_all()
}

async fn decompress(ctx: &Ctx, src: &Source, part: PathBuf) -> FResult<()> {
    ctx.stage("decompressing", ProgressKind::Exact, Some(0.0)).await;
    let settings: StorageSettings = ctx.app.get_setting(KEY_STORAGE).await?;
    let progress = Arc::new(Mutex::new(0));
    let (p, cancel, file, total) = (progress.clone(), ctx.cancel.clone(), src.reopen(&ctx.app)?, src.size());
    let task = tokio::task::spawn_blocking(move || {
        let result = unpack(file, &part, total, p, cancel.clone(), settings.low_water_bytes);
        if cancel.is_cancelled() {
            return Err(io::ErrorKind::Interrupted.into());
        }
        Ok(result)
    });
    match report_progress_until(ctx, task, progress, total).await? {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == io::ErrorKind::StorageFull => Err(AppError::new(ErrorCode::DiskSpaceLow).into()),
        Err(e)
            if matches!(
                e.kind(),
                io::ErrorKind::UnexpectedEof | io::ErrorKind::InvalidData | io::ErrorKind::InvalidInput
            ) =>
        {
            Err(AppError::new(ErrorCode::ChecksumFailed)
                .with_messages(
                    "无法解压参考，请检查 gzip 文件是否完整",
                    "Cannot unpack the reference. Check gzip integrity.",
                )
                .into())
        }
        Err(e) => Err(e.into()),
    }
}

// Without samtools, check the actual layout in one sequential pass. Matching
// names and M5 values alone cannot detect an index from a rewrapped FASTA.
fn check_layout(
    reader: &mut BufReader<File>,
    length: u64,
    offset: u64,
    bases: u64,
    width: u64,
    cancel: &CancellationToken,
) -> FResult<()> {
    let mut header = Vec::new();
    loop {
        if cancel.is_cancelled() {
            return Err(Fail::Cancelled);
        }
        header.clear();
        let n = reader.by_ref().take(65540).read_until(b'\n', &mut header)?;
        if n == 0 || n == 65540 {
            return Err(mismatch().into());
        }
        if !header.iter().all(u8::is_ascii_whitespace) {
            break;
        }
    }
    if !header.starts_with(b">") || reader.stream_position()? != offset {
        return Err(mismatch().into());
    }
    let mut remaining = length;
    while remaining > 0 {
        let mut line = bases.min(remaining);
        remaining -= line;
        while line > 0 {
            if cancel.is_cancelled() {
                return Err(Fail::Cancelled);
            }
            let block = reader.fill_buf()?;
            let n = line.min(block.len() as u64) as usize;
            if n == 0 || !block[..n].iter().all(u8::is_ascii_graphic) {
                return Err(mismatch().into());
            }
            reader.consume(n);
            line -= n as u64;
        }
        let mut ch = [0];
        if reader.read(&mut ch)? == 0 {
            if remaining != 0 {
                return Err(mismatch().into());
            }
            break;
        }
        let crlf = ch[0] == b'\r';
        if crlf {
            reader.read_exact(&mut ch).map_err(|_| mismatch())?;
        }
        if ch[0] != b'\n' || (remaining > 0 && width - bases != 1 + u64::from(crlf)) {
            return Err(mismatch().into());
        }
    }
    Ok(())
}

fn check_index(
    file: File,
    generated: Option<File>,
    fallback: Option<File>,
    rows: &[ContigDigest],
    size: u64,
    cancel: &CancellationToken,
) -> FResult<()> {
    fn row(reader: &mut BufReader<File>, buf: &mut String) -> AppResult<()> {
        buf.clear();
        let n = reader.by_ref().take(1 << 17).read_line(buf).map_err(|_| mismatch())?;
        if n == 0 || n == 1 << 17 {
            return Err(mismatch());
        }
        Ok(())
    }
    let mut existing = BufReader::new(file);
    let mut generated = generated.map(BufReader::new);
    let mut fallback = fallback.map(|f| BufReader::with_capacity(64 << 10, f));
    let (mut a, mut b) = (String::new(), String::new());
    let mut last = 0;
    if rows.is_empty() {
        return Err(mismatch().into());
    }
    for seq in rows {
        if cancel.is_cancelled() {
            return Err(Fail::Cancelled);
        }
        row(&mut existing, &mut a)?;
        let text = a.trim_end_matches(['\r', '\n']);
        if let Some(generated) = &mut generated {
            row(generated, &mut b)?;
            if text != b.trim_end_matches(['\r', '\n']) {
                return Err(mismatch().into());
            }
        }
        let mut fields = text.split('\t');
        if fields.next() != Some(seq.name.as_str()) {
            return Err(mismatch().into());
        }
        let mut next = || fields.next().and_then(|s| s.parse::<u64>().ok()).ok_or_else(mismatch);
        let (length, offset, bases, width) = (next()?, next()?, next()?, next()?);
        if fields.next().is_some()
            || length != seq.length
            || length == 0
            || offset <= last
            || bases == 0
            || bases > length
            || width < bases
            || width > bases.saturating_add(2)
            || (width == bases && length > bases)
        {
            return Err(mismatch().into());
        }
        last = ((length - 1) / bases)
            .checked_mul(width)
            .and_then(|n| n.checked_add(offset))
            .and_then(|n| n.checked_add((length - 1) % bases))
            .filter(|n| *n < size)
            .ok_or_else(mismatch)?;
        if let Some(reader) = fallback.as_mut() {
            check_layout(reader, length, offset, bases, width, cancel)?;
        }
    }
    if !existing.fill_buf()?.is_empty() {
        return Err(mismatch().into());
    }
    if let Some(mut f) = generated {
        if !f.fill_buf()?.is_empty() {
            return Err(mismatch().into());
        }
    }
    Ok(())
}

async fn checksum(ctx: &Ctx, src: &Source) -> FResult<Value> {
    let (algo, expected) = match (ctx.param_str("checksum_algo"), ctx.param_str("checksum_expected")) {
        (None, None) => return Ok(Value::Null),
        (Some(a), Some(b)) => (a, b),
        _ => return Err(mismatch().into()),
    };
    let method = match algo.as_str() {
        "md5" => HashAlgo::Md5,
        "sha256" => HashAlgo::Sha256,
        _ => return Err(mismatch().into()),
    };
    ctx.stage("verifying_checksum", ProgressKind::Exact, Some(0.0)).await;
    let value = hash_open(ctx, src.reopen(&ctx.app)?, method).await?;
    if !value.eq_ignore_ascii_case(&expected) {
        return Err(AppError::new(ErrorCode::ChecksumFailed).into());
    }
    Ok(json!({"algo":algo,"value":value,"verified":true}))
}

async fn digests(ctx: &Ctx, fasta: &Source) -> FResult<Vec<ContigDigest>> {
    ctx.stage("computing_md5", ProgressKind::Exact, Some(0.0)).await;
    let progress = Arc::new(Mutex::new(0));
    let (p, cancel, file) = (progress.clone(), ctx.cancel.clone(), fasta.reopen(&ctx.app)?);
    let task = tokio::task::spawn_blocking(move || {
        genome_core::fasta::digest_fasta(BufReader::with_capacity(4 << 20, file), |n| {
            *p.lock().unwrap_or_else(|x| x.into_inner()) = n;
            !cancel.is_cancelled()
        })
    });
    report_progress_until(ctx, task, progress, fasta.size()).await
}

pub(super) async fn execute(ctx: &Ctx) -> FResult<Value> {
    let app = &ctx.app;
    let rid = ctx.param_str("reference_id").ok_or_else(changed)?;
    let id = rid.clone();
    app.db
        .call(move |db| {
            let r = refs::get(db, &id)?.ok_or_else(AppError::not_found)?;
            if r.validation_status == ValidationStatus::Verified {
                return Err(changed());
            }
            refs::set_status(db, &id, ValidationStatus::Validating)
        })
        .await?;
    app.emit(Event::ReferencesChanged);
    let result = import(ctx, rid).await;
    if result.is_ok() {
        let owner = app.clone();
        tokio::spawn(async move { crate::references::rematch_unbound(&owner).await });
    } else {
        let job = ctx.job.clone();
        app.db.call(move |db| mark_failed(db, &job)).await?;
    }
    app.emit(Event::ReferencesChanged);
    if result.is_err() && ctx.cancel.is_cancelled() {
        return Err(Fail::Cancelled);
    }
    result
}

async fn import(ctx: &Ctx, id: String) -> FResult<Value> {
    let app = &ctx.app;
    ctx.check_cancel()?;
    let path = PathBuf::from(ctx.param_str("source_path").ok_or_else(changed)?);
    let recorded = PathBuf::from(ctx.param_str("fasta_path").ok_or_else(changed)?);
    let src = Source::open(app, &path)?;
    if ctx.param_str("source_version").is_some_and(|v| v != src.version()) {
        return Err(changed().into());
    }
    let compressed = path != recorded;
    let fasta = if compressed {
        if recorded.parent() != Some(app.cfg.references_dir().as_path()) {
            return Err(AppError::new(ErrorCode::PathForbidden).into());
        }
        // A configured Windows directory can still have an 8.3 spelling.
        let canonical = app.policy.check_new_file(&recorded)?;
        if canonical.try_exists()? || canonical.is_symlink() {
            return Err(AppError::new(ErrorCode::OutputExists).into());
        }
        canonical
    } else {
        recorded
    };
    let fai = PathBuf::from(format!("{}.fai", fasta.display()));
    let old = if fai.try_exists()? || fai.is_symlink() {
        Some(Source::open(app, &fai)?)
    } else {
        if app.policy.check_new_file(&fai)? != fai {
            return Err(changed().into());
        }
        None
    };
    // When the original and its FAI are read-only, even a temporary verification
    // index must stay outside their directory.
    let scratch_root = if compressed || old.is_none() {
        fasta.parent().ok_or_else(changed)?.to_owned()
    } else {
        app.cfg.private_dir()
    };
    let mut builder = tempfile::Builder::new();
    builder.prefix(".reference-part-");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        builder.permissions(std::fs::Permissions::from_mode(0o700));
    }
    let scratch = builder.tempdir_in(scratch_root)?;
    let checksum = checksum(ctx, &src).await?;
    ctx.check_cancel()?;
    let work = if compressed {
        let part = scratch.path().join("input.fa");
        decompress(ctx, &src, part.clone()).await?;
        part
    } else {
        path.clone()
    };
    let target = Source::open(app, &work)?;
    if genome_core::format::detect_path(&work)?.format != FileFormat::Fasta {
        return Err(AppError::new(ErrorCode::FormatUnsupported).into());
    }
    ctx.check_cancel()?;
    let index = scratch.path().join("input.fa.fai");
    let tools = app.tools().await;
    let generated = if tools.is_ok() || old.is_none() {
        let tools = tools?;
        ctx.run_tools(
            vec![tools.faidx_to(&work, &index, Some(&scratch.path().join("input.fa.gzi")))],
            "faidx",
            Some(work.clone()),
            vec![index.clone()],
        )
        .await?;
        Some(File::open(&index)?)
    } else {
        None
    };
    ctx.check_cancel()?;
    ctx.set_state(JobState::Verifying, "verifying").await?;
    let rows = digests(ctx, &target).await?;
    let fallback = if generated.is_none() {
        Some(target.reopen(app)?)
    } else {
        None
    };
    let (index_file, comparison) = match &old {
        Some(prior) => (prior.reopen(app)?, generated),
        None => (generated.ok_or_else(mismatch)?, None),
    };
    let (size, token) = (target.size(), ctx.cancel.clone());
    let rows = tokio::task::spawn_blocking(move || {
        check_index(index_file, comparison, fallback, &rows, size, &token)?;
        Ok::<_, Fail>(rows)
    })
    .await
    .map_err(AppError::internal)??;
    let mut outputs = Vec::new();
    if let Some(existing) = old {
        existing.reopen(app)?;
    } else {
        if app.policy.check_new_file(&fai)? != fai {
            return Err(changed().into());
        }
        File::options().write(true).open(&index)?.sync_all()?;
        outputs.push((index.as_path(), fai.as_path()));
    }
    if compressed {
        if app.policy.check_new_file(&fasta)? != fasta {
            return Err(changed().into());
        }
        outputs.push((work.as_path(), fasta.as_path()));
    }
    src.reopen(app)?;
    target.reopen(app)?;
    ctx.begin_publish().await?;
    let handles = outputs
        .iter()
        .map(|(part, _)| Handle::from_path(part))
        .collect::<io::Result<Vec<_>>>()?;
    publish_batch(&outputs)?;
    let (count, bases) = (rows.len(), rows.iter().map(|r| r.length).sum::<u64>());
    let index_path = fai.to_string_lossy().to_string();
    if let Err(e) = app
        .db
        .call(move |db| refs::store_contigs(db, &id, &rows, Some(&index_path), size))
        .await
    {
        for ((_, dest), handle) in outputs.iter().zip(&handles) {
            rollback_output(dest, handle);
        }
        return Err(e.into());
    }
    Ok(json!({"sequences":count,"total_length":bases,"fasta":redact_path(&fasta),"checksum":checksum}))
}
