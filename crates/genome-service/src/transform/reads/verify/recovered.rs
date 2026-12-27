// SPDX-License-Identifier: AGPL-3.0-only
//! Check extracted payloads against a ZIP job or an explicit local receipt.
//! Never open a ZIP or manifest here. No proof of independent backup media.
use super::*;
use genome_core::paths::PathPolicy;
use progress::Meter;

fn same_input() -> AppError {
    AppError::new(ErrorCode::SameFile).with_messages(
        "请选择独立的解包目录，不能使用原始输入目录",
        "Choose a separate extracted folder, not the original input folder.",
    )
}

fn missing_second() -> AppError {
    AppError::invalid(
        "原 R2 文件登记不可用，无法排除误选原件。请改用 ZIP 成品复查。",
        "The original R2 registration is unavailable. To avoid checking the original, verify the ZIP itself instead.",
    )
}

struct Payload {
    name: &'static str,
    bytes: u64,
    digest: String,
}

pub(super) fn fixed_name(index: usize, entry: &str) -> Option<&'static str> {
    let names = [["R1.fastq", "R1.fastq.gz"], ["R2.fastq", "R2.fastq.gz"]];
    names.get(index)?.iter().copied().find(|&s| s == entry)
}

fn reads(result: &Value, paired: bool) -> AppResult<Vec<Payload>> {
    let entries = result["files"].as_array().ok_or_else(invalid)?;
    if entries.len() != if paired { 2 } else { 1 } {
        return Err(invalid());
    }
    let mut total = 0u64;
    let mut reads = Vec::new();
    for (i, entry) in entries.iter().enumerate() {
        // No untrusted string becomes a path component, even for an old job.
        let name = fixed_name(i, entry["entry"].as_str().ok_or_else(invalid)?).ok_or_else(invalid)?;
        let bytes = entry["bytes"].as_u64().filter(|&n| n > 0).ok_or_else(invalid)?;
        let digest = entry["sha256"]
            .as_str()
            .filter(|s| valid_digest(s))
            .ok_or_else(invalid)?;
        total = total.checked_add(bytes).ok_or_else(invalid)?;
        reads.push(Payload {
            name,
            bytes,
            digest: digest.to_owned(),
        });
    }
    if result["input_bytes"] != total {
        return Err(invalid());
    }
    Ok(reads)
}

struct Plan {
    source_id: String,
    kind: JobKind,
    from_receipt: bool,
    expected: Value,
    originals: Vec<PathBuf>,
    reads: Vec<Payload>,
}

impl Plan {
    async fn load(app: &App, input: &jobs::RecoveredVerification) -> AppResult<Self> {
        let id = &input.source_job_id;
        if let Some(expected) = &input.receipt {
            let kind = receipt::bind(app, id, expected).await?;
            let reads = match kind {
                JobKind::ReadsZip => reads(expected, expected["files"].as_array().is_some_and(|v| v.len() == 2))?,
                JobKind::InstrumentZip => vec![],
                _ => return Err(invalid()),
            };
            // No original registration exists in the portable workflow.
            // Keep this provenance distinct on every snapshot and result.
            return Ok(Self {
                source_id: id.clone(),
                kind,
                from_receipt: true,
                expected: expected.clone(),
                originals: vec![],
                reads,
            });
        }
        let source = recorded(app, id).await?;
        let result = source.result.ok_or_else(invalid)?;
        let mut originals = vec![PathBuf::from(folder::source(app, id).await?)];
        let reads = match source.kind {
            JobKind::InstrumentZip if result["inventory_sha256"].as_str().is_some_and(valid_digest) => vec![],
            JobKind::ReadsZip => {
                let entries = reads(&result, result["paired"].as_bool().ok_or_else(invalid)?)?;
                if entries.len() == 2 {
                    let second = source.params["second_file_id"]
                        .as_str()
                        .ok_or_else(missing_second)?
                        .to_owned();
                    let file = app
                        .db
                        .call(move |c| genome_storage::files::get(c, &second))
                        .await?
                        .ok_or_else(missing_second)?;
                    originals.push(PathBuf::from(file.path));
                }
                entries
            }
            _ => return Err(invalid()),
        };
        Ok(Self {
            source_id: source.id,
            kind: source.kind,
            from_receipt: false,
            expected: result,
            originals,
            reads,
        })
    }

    fn check_root(&self, policy: &PathPolicy, directory: &Path) -> AppResult<PathBuf> {
        let root = instrument::checked_root(policy, directory)?;
        let recursive = self.kind == JobKind::InstrumentZip;
        for path in &self.originals {
            let original = if recursive {
                path.as_path()
            } else {
                path.parent().ok_or_else(invalid)?
            };
            if !original.is_absolute() {
                return Err(invalid());
            }
            policy.check_resolved(original)?;
            if original == root || recursive && (root.starts_with(original) || original.starts_with(&root)) {
                return Err(same_input());
            }
            if !original.try_exists()? {
                continue;
            }
            let original = instrument::checked_directory(policy, original)?;
            // Compare identities too (case aliases and mounted directories).
            if same_file::is_same_file(&root, &original)?
                || recursive && (has_ancestor(&root, &original)? || has_ancestor(&original, &root)?)
            {
                return Err(same_input());
            }
        }
        Ok(root)
    }

    fn check(&self, policy: &PathPolicy, root: &Path, meter: &Meter) -> AppResult<Value> {
        if self.check_root(policy, root)? != root {
            return Err(changed());
        }
        let pin = Handle::from_path(root)?;
        let summary = if self.kind == JobKind::InstrumentZip {
            instrument::verify_recovered(policy, root, &self.expected, meter)?
        } else {
            check_reads(policy, root, &self.reads, &self.originals, meter)?
        };
        if self.check_root(policy, root)? != root || Handle::from_path(root)? != pin {
            return Err(changed());
        }
        let mut receipt = json!({
            "verified":true, "recovered":true, "source_job_id":self.source_id,
            "source_kind":self.kind, "files":summary["files"],
            "bytes":summary["bytes"], "skipped":summary["skipped"]
        });
        if self.from_receipt {
            receipt["from_receipt"] = json!(true);
        }
        // The scan of a restored folder can skip fewer entries because the
        // original run included items that were never archived.
        if self.kind == JobKind::InstrumentZip {
            let skipped = self.expected["skipped"]
                .as_u64()
                .filter(|s| *s <= 100_000)
                .ok_or_else(invalid)?;
            receipt["source_skipped"] = json!(skipped);
        }
        Ok(receipt)
    }
}

fn has_ancestor(directory: &Path, other: &Path) -> AppResult<bool> {
    let expected = Handle::from_path(other)?;
    for parent in directory.ancestors().skip(1) {
        if Handle::from_path(parent)? == expected {
            return Ok(true);
        }
    }
    Ok(false)
}

fn open_read(policy: &PathPolicy, root: &Path, read: &Payload) -> AppResult<Stamp> {
    let path = root.join(read.name);
    policy.check_resolved(&path)?;
    let meta = fs::symlink_metadata(&path)?;
    if !meta.is_file() || policy.check_existing(&path)? != path {
        return Err(denied());
    }
    let file = instrument::open_fixed(root, read.name)?;
    let actual = file.metadata()?;
    if actual.len() != read.bytes {
        return Err(mismatch(true));
    }
    Ok(Stamp {
        path,
        handle: Handle::from_file(file)?,
        bytes: actual.len(),
        modified: actual.modified()?,
    })
}

// A bind-mounted file can be reachable from a separate directory with
// a link count of one. Compare the pinned files to both known originals.
fn distinct(policy: &PathPolicy, originals: &[PathBuf], stamps: &[Stamp]) -> AppResult<()> {
    for path in originals {
        policy.check_resolved(path)?;
        let meta = match fs::symlink_metadata(path) {
            Ok(m) => m,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => return Err(e.into()),
        };
        if !meta.is_file() || policy.check_existing(path)? != *path {
            return Err(denied());
        }
        #[cfg(windows)]
        {
            let identity = Handle::from_path(path)?;
            if stamps.iter().any(|stamp| stamp.handle == identity) {
                return Err(same_input());
            }
        }
        #[cfg(unix)]
        for stamp in stamps {
            use std::os::unix::fs::MetadataExt;
            let file = stamp.handle.as_file().metadata()?;
            if (file.dev(), file.ino()) == (meta.dev(), meta.ino()) {
                return Err(same_input());
            }
        }
    }
    Ok(())
}

fn check_reads(
    policy: &PathPolicy,
    root: &Path,
    reads: &[Payload],
    originals: &[PathBuf],
    meter: &Meter,
) -> AppResult<Value> {
    let bytes = reads.iter().map(|r| r.bytes).sum::<u64>();
    meter.recovered(bytes);
    let stamps = reads
        .iter()
        .map(|r| open_read(policy, root, r))
        .collect::<AppResult<Vec<_>>>()?;
    distinct(policy, originals, &stamps)?;
    let mut buf = vec![0u8; 1 << 20];
    for (read, stamp) in reads.iter().zip(&stamps) {
        let mut hash = Sha256::new();
        let mut file = stamp.handle.as_file();
        let mut remaining = read.bytes;
        loop {
            if meter.cancel.is_cancelled() {
                return Err(AppError::new(ErrorCode::JobInterrupted));
            }
            let n = file.read(&mut buf)?;
            if n == 0 {
                break;
            }
            remaining = remaining.checked_sub(n as u64).ok_or_else(changed)?;
            hash.update(&buf[..n]);
            meter.advance(n);
        }
        if remaining != 0 || !read.digest.eq_ignore_ascii_case(&hex::encode(hash.finalize())) {
            return Err(mismatch(true));
        }
    }
    // Keep both handles live until *both* paths are rechecked.
    for (read, stamp) in reads.iter().zip(&stamps) {
        if open_read(policy, root, read)? != *stamp {
            return Err(changed());
        }
    }
    distinct(policy, originals, &stamps)?;
    Ok(json!({"files":reads.len(), "bytes":bytes, "skipped":0}))
}

pub(super) async fn prepare(app: &App, input: &jobs::RecoveredVerification, params: &mut Value) -> AppResult<PathBuf> {
    let plan = Plan::load(app, input).await?;
    params["recovered"] = json!(true);
    if plan.from_receipt {
        params["from_receipt"] = json!(true);
    }
    params["source_job_id"] = json!(plan.source_id);
    params["source_kind"] = json!(plan.kind);
    params["create_index"] = json!(false);
    params["quickcheck_after"] = json!(false);
    let directory = PathBuf::from(&input.directory);
    let policy = app.policy.clone();
    tokio::task::spawn_blocking(move || plan.check_root(&policy, &directory))
        .await
        .map_err(AppError::internal)?
        .map_err(clean_error)
}

pub(super) async fn execute(ctx: &Ctx, root: PathBuf, input: &jobs::RecoveredVerification) -> FResult<Value> {
    ctx.check_cancel()?;
    let plan = Plan::load(&ctx.app, input).await?;
    if ctx.job.params["source_kind"] != json!(plan.kind) {
        return Err(invalid().into());
    }
    let policy = ctx.app.policy.clone();
    ctx.set_state(JobState::Verifying, "verifying").await?;
    progress::run(ctx, move |meter| plan.check(&policy, &root, meter).map_err(clean_error)).await
}
