// SPDX-License-Identifier: AGPL-3.0-only
//! Opt-in recovery. Keep only coordinate-sorted BAM shards in the existing
//! private, locked checkpoint store. Re-extract and hash the read pairs on retry.
use super::*;
use jobs::checkpoint::{conflict, save, Session};

const READS_PER_SHARD: u64 = 8_000_000;

async fn digest(ctx: &Ctx, path: &Path) -> FResult<String> {
    ctx.check_cancel()?;
    jobs::hash_file(ctx, path, jobs::HashAlgo::Sha256).await
}

fn bind(root: &Path, identity: &Value) -> AppResult<()> {
    let key = root.join("source.json");
    let bytes = serde_json::to_vec(identity).map_err(AppError::internal)?;
    if key.is_symlink() {
        return Err(conflict());
    }
    if key.try_exists()? {
        if !key.is_file() || key.metadata()?.len() != bytes.len() as u64 || fs::read(key)? != bytes {
            return Err(conflict());
        }
    } else {
        if fs::read_dir(root)?.next().is_some() {
            return Err(conflict());
        }
        save(&key, &bytes)?;
    }
    Ok(())
}

// samtools fastq emits four lines per record. Keep both ends together,
// never split at a byte offset, and require equal names and synchronized EOF.
struct Streams {
    readers: Vec<BufReader<File>>,
    dir: PathBuf,
}
impl Streams {
    fn open(dir: &Path, paired: bool) -> AppResult<Self> {
        let mut readers = vec![];
        let names: &[&str] = if paired { &["r1.fq", "r2.fq"] } else { &["single.fq"] };
        for name in names {
            readers.push(BufReader::with_capacity(1 << 20, File::open(dir.join(name))?));
        }
        Ok(Self {
            readers,
            dir: dir.to_owned(),
        })
    }
    fn take_batch(&mut self, units: u64, last: bool, token: &CancellationToken) -> AppResult<String> {
        let mut outputs = Vec::new();
        for i in 0..self.readers.len() {
            outputs.push(BufWriter::with_capacity(
                1 << 20,
                File::create_new(self.dir.join(format!("chunk{i}.fq")))?,
            ));
        }
        let mut hash = Sha256::new();
        let mut line = Vec::with_capacity(2048);
        let mut name = Vec::new();
        for _ in 0..units {
            check(token)?;
            for (end, (reader, out)) in self.readers.iter_mut().zip(&mut outputs).enumerate() {
                let mut len = 0;
                for part in 0..4 {
                    line.clear();
                    reader.by_ref().take(4096).read_until(b'\n', &mut line)?;
                    if line.last() != Some(&b'\n') {
                        return Err(unsupported());
                    }
                    let raw = &line[..line.len() - 1];
                    let data = raw.strip_suffix(b"\r").unwrap_or(raw);
                    match part {
                        0 if data.first() != Some(&b'@') || data.len() < 2 => return Err(unsupported()),
                        0 if end == 0 => {
                            name.clear();
                            name.extend_from_slice(data);
                        }
                        0 if data != name => return Err(unsupported()),
                        1 => len = data.len(),
                        2 if data.first() != Some(&b'+') => return Err(unsupported()),
                        3 if data.len() != len => return Err(unsupported()),
                        _ => {}
                    }
                    hash.update(&line);
                    out.write_all(&line)?;
                }
            }
        }
        if last {
            for reader in &mut self.readers {
                if !reader.fill_buf()?.is_empty() {
                    return Err(unsupported());
                }
            }
        }
        for out in &mut outputs {
            out.flush()?;
        }
        Ok(hex::encode(hash.finalize()))
    }
}

async fn valid(ctx: &Ctx, bam: &Path, meta: &Path, key: &str) -> FResult<bool> {
    if meta.is_symlink() || bam.is_symlink() {
        return Err(conflict().into());
    }
    if !(bam.is_file() && meta.is_file() && meta.metadata()?.len() == 129) {
        return Ok(false);
    }
    let saved = fs::read(meta)?;
    Ok(saved == format!("{key} {}", digest(ctx, bam).await?).as_bytes())
}

pub(super) async fn resume(
    work: &Alignment<'_>,
    input_hash: &str,
    src: &Reference,
    dst: &Reference,
    reads: u64,
) -> FResult<Session> {
    let Alignment {
        ctx,
        tools,
        dir,
        mm,
        paired,
        plan,
        ..
    } = *work;
    let mut cp = Session::open(&ctx.app, &ctx.job)?;
    let width = if paired { 2 } else { 1 };
    if reads == 0 || !reads.is_multiple_of(width) {
        return Err(unsupported().into());
    }
    let units = reads / width;
    // Bound the number of simultaneous open files during the final merge.
    let chunk = units
        .div_ceil(256)
        .max((READS_PER_SHARD / width).min(units.div_ceil(2)));
    let total = units.div_ceil(chunk);
    cp.total = total as usize;
    cp.records = reads;
    let identity = json!({
        "schema":"sr-1","source":src.sha,"target":dst.sha,"reads":input_hash,
        "samtools":digest(ctx,&tools.samtools).await?,"minimap2":digest(ctx,&mm.path).await?,
        "paired":paired,"primary":reads,"units_per_shard":chunk,"preset":"sr --secondary=no -I 4G"
    });
    bind(&cp.root, &identity)?;
    let mut streams = Streams::open(dir, paired)?;
    let mut list = String::new();
    let mut indexed = false;
    for i in 0..total {
        ctx.check_cancel()?;
        let size = chunk.min(units - i * chunk);
        let label = format!("{}/{}", i + 1, total);
        ctx.stage(
            &format!("FASTQ · {label}"),
            ProgressKind::Exact,
            Some(i as f64 / total as f64),
        )
        .await;
        let token = ctx.cancel.clone();
        let (next, res) = tokio::task::spawn_blocking(move || {
            let key = streams.take_batch(size, i + 1 == total, &token);
            (streams, key)
        })
        .await
        .map_err(AppError::internal)?;
        streams = next;
        ctx.check_cancel()?;
        let key = res?;
        let bam = cp.root.join(format!("{i}.bam"));
        let meta = cp.root.join(format!("{i}.sha256"));
        if valid(ctx, &bam, &meta, &key).await? {
            cp.reused += 1;
        } else {
            for f in [&meta, &bam] {
                if f.try_exists()? {
                    fs::remove_file(f)?;
                }
            }
            let tmp = tempfile::tempdir_in(&cp.root)?;
            let temp = tmp.path().join("shard.bam");
            let mut estimated = 1 << 20;
            for end in 0..width {
                estimated += dir.join(format!("chunk{end}.fq")).metadata()?.len();
            }
            jobs::check_space(&ctx.app, &cp.root, estimated).await?;
            if !indexed {
                work.build_index().await?;
                indexed = true;
            }
            work.map(true, &temp, &format!("Minimap2 · {label}")).await?;
            run(ctx, tools.quickcheck(&temp), "Verify shard").await?;
            let n = count(
                ctx,
                tools.sam().args(["view", "-c", "-F", "0x900"]),
                &temp,
                "Primary count",
            )
            .await?;
            if n != size * width {
                return Err(unsupported().into());
            }
            let sha = digest(ctx, &temp).await?;
            ctx.check_cancel()?;
            File::options().write(true).open(&temp)?.sync_all()?;
            jobs::finalize(&temp, &bam)?;
            save(&meta, format!("{key} {sha}").as_bytes())?;
        }
        for end in 0..width {
            fs::remove_file(dir.join(format!("chunk{end}.fq")))?;
        }
        ctx.stage(
            &format!("BAM · {label}"),
            ProgressKind::Exact,
            Some((i + 1) as f64 / total as f64),
        )
        .await;
        list.push_str(&format!("{i}.bam\n"));
    }
    ctx.check_cancel()?;
    // Merge by target coordinate (not concatenation), keeping the shared RG.
    let mut files = tempfile::NamedTempFile::new_in(&cp.root)?;
    files.write_all(list.as_bytes())?;
    files.flush()?;
    let sorted = dir.join("sorted.bam");
    let cmd = tools
        .sam()
        .current_dir(&cp.root)
        .args([
            "merge",
            "--no-PG",
            "-c",
            "-p",
            "-@",
            &plan.threads.saturating_sub(1).to_string(),
            "-b",
        ])
        .arg(files.path())
        .arg(&sorted);
    run(ctx, cmd, "Merge · BAM").await?;
    Ok(cp)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paired_stream_rejects_unsynchronized_or_truncated_reads() {
        let first = "@a\nACT\n+\nIII\n";
        for bad in [
            "@b\nACT\n+\nIII\n",
            "@a\nACT\n+\nII\n",
            "@a\nACT\n+\n",
            "",
            &first.repeat(2),
        ] {
            let dir = tempfile::tempdir().unwrap();
            fs::write(dir.path().join("r1.fq"), first).unwrap();
            fs::write(dir.path().join("r2.fq"), bad).unwrap();
            let mut pair = Streams::open(dir.path(), true).unwrap();
            assert!(pair.take_batch(1, true, &CancellationToken::new()).is_err());
        }
    }

    #[test]
    fn input_or_engine_change_invalidates_session() {
        let dir = tempfile::tempdir().unwrap();
        let id = json!({"source":"one", "engine":"v1"});
        bind(dir.path(), &id).unwrap();
        bind(dir.path(), &id).unwrap();
        for changed in [
            json!({"source":"two", "engine":"v1"}),
            json!({"source":"one", "engine":"v2"}),
        ] {
            assert!(bind(dir.path(), &changed).is_err());
        }
    }
}
