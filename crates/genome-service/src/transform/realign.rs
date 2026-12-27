// SPDX-License-Identifier: AGPL-3.0-only
//! Local short-read realignment. Restore reads from primary records only.
//! Never map existing alignment coordinates or reuse the input dictionary.
mod quality;
pub(crate) mod resources;
mod shards;
use super::*;
use genome_core::header::SamHeader;
use genome_tools::samtools::{FastqOutputs, Tools};
use quality::Quality;
use resources::Plan;

fn unsupported() -> AppError {
    AppError::invalid(
        "仅支持单样本、完整双端或纯单端短读段。请检查缺失序列、质量值、硬剪切、同名读段或孤立端",
        "Expected one sample of intact paired or single short reads. Check missing bases, qualities, hard clips, duplicate names and orphan mates",
    )
}
fn incompatible() -> AppError {
    AppError::new(ErrorCode::ReferenceMismatch).with_messages(
        "请核对源参考的逐序列名称、长度、M5，并选择不同的目标参考",
        "Check each source name, length and M5 and choose a distinct target reference",
    )
}
fn verify_error() -> AppError {
    AppError::new(ErrorCode::EngineFailed)
        .with_messages("重新比对结果未通过完整性校验", "Realigned BAM failed integrity checks")
}
pub(super) async fn aligner(app: &App) -> AppResult<EngineInfo> {
    let m = app.engines.read().await.minimap2.clone();
    if !m.ok || m.version.as_deref() != Some("2.31-r1302") {
        return Err(AppError::new(ErrorCode::EngineNotFound).with_detail("Minimap2 2.31-r1302"));
    }
    Ok(m)
}

fn destinations(app: &App, file: &Path) -> AppResult<(PathBuf, PathBuf)> {
    let out = app.policy.check_new_file(file)?;
    let base = out
        .to_str()
        .and_then(|p| p.strip_suffix(".bam"))
        .ok_or_else(|| AppError::invalid("请使用 .bam 后缀", "Expected .bam suffix"))?;
    for ext in [".bam", ".bam.csi", ".bam.bai", ".bai", ".csi"] {
        let path = app.policy.check_new_file(Path::new(&format!("{base}{ext}")))?;
        if path.try_exists()? || path.is_symlink() {
            return Err(AppError::new(ErrorCode::OutputExists));
        }
    }
    let idx = PathBuf::from(format!("{base}.bam.csi"));
    Ok((out, idx))
}

pub(crate) async fn prepare(
    app: &App,
    req: &CreateJobRequest,
    rid: &str,
    out: &Path,
    params: &mut Value,
) -> AppResult<()> {
    app.tools().await?;
    aligner(app).await?;
    destinations(app, out)?;
    let target = req.target_reference_id.as_deref().ok_or_else(incompatible)?;
    let src = reference(app, rid).await?;
    let dst = reference(app, target).await?;
    if src == dst || req.chain_path.is_some() || req.chain_id.is_some() {
        return Err(incompatible());
    }
    params["reference_id"] = json!(rid);
    params["target_reference_id"] = json!(target);
    params["staging_bytes"] = json!(src
        .metadata()?
        .len()
        .saturating_add(dst.metadata()?.len())
        .saturating_add(128 << 20));
    if req.resumable {
        let extra = dst.metadata()?.len().saturating_mul(4);
        params["staging_bytes"] = json!(params["staging_bytes"].as_u64().unwrap_or(0).saturating_add(extra));
    }
    params["create_index"] = json!(true);
    params["quickcheck_after"] = json!(true);
    Ok(())
}

async fn count(ctx: &Ctx, cmd: ToolCommand, path: &Path, stage: &str) -> FResult<u64> {
    ctx.check_cancel()?;
    let res = ctx.run_tools(vec![cmd.arg(path)], stage, None, vec![]).await?;
    Ok(res.stdout_text().trim().parse().map_err(|_| verify_error())?)
}

fn check_source(header: &SamHeader, src: &Reference) -> AppResult<()> {
    let mut names = HashSet::new();
    if header.sequences.is_empty()
        || header.sequences.iter().any(|r| {
            !names.insert(&r.name)
                || !src
                    .rows
                    .get(&r.name)
                    .is_some_and(|row| row.length == r.length && r.md5.as_ref() == Some(&row.md5))
        })
    {
        return Err(incompatible());
    }
    let samples = header.read_groups.iter().map(|r| &r.sample).collect::<HashSet<_>>();
    if samples.len() > 1 || (header.read_groups.len() > 1 && header.read_groups[0].sample.is_none()) {
        return Err(unsupported());
    }
    Ok(())
}

async fn recover(
    ctx: &Ctx,
    tools: &Tools,
    dir: &Path,
    reads: &Path,
    src: &Reference,
    plan: Plan,
) -> FResult<(bool, Quality)> {
    let primary = tools.sam().args(["view", "-c", "-F", "0x900", "-T"]).arg(&src.path);
    let before = Quality::measure(ctx, tools, reads, Some(&src.path), plan.threads).await?;
    // samtools fastq fabricates qualities if QUAL is missing. Reject these records before extraction.
    let bad = r#"length(seq) < 30 || length(seq) > 1000 || cigar =~ "H" || !length(qual) || max(qual)>93 || !exists(avg(qual)) || seq =~ "[^ACGTN]" || (flag.paired && ((!flag.read1 && !flag.read2) || (flag.read1 && flag.read2))) || (!flag.paired && (flag.read1 || flag.read2))"#;
    if count(ctx, primary.args(["-e", bad]), reads, "SEQ · QUAL · CIGAR").await? != 0 {
        return Err(unsupported().into());
    }
    let files = FastqOutputs {
        r1: dir.join("r1.fq"),
        r2: dir.join("r2.fq"),
        other: dir.join("single.fq"),
        singleton: dir.join("orphan.fq"),
    };
    let mut cmds = tools.to_fastq(
        reads,
        Some(&src.path),
        &files,
        &dir.join("collate"),
        (plan.threads / 2).max(1),
    );
    if ctx.job.params["checkpoint_id"].is_string() {
        // Stable read order across retries, independent of input coordinate order.
        cmds[0] = tools
            .sam()
            .args([
                "sort",
                "-n",
                "--no-PG",
                "-u",
                "-O",
                "BAM",
                "-m",
                &format!("{}M", plan.sort_mib),
                "--reference",
            ])
            .arg(&src.path)
            .arg("-T")
            .arg(dir.join("names"))
            .arg(reads);
    }
    ctx.run_tools(
        cmds,
        "FASTQ",
        Some(reads.into()),
        files.all().into_iter().cloned().collect(),
    )
    .await?;
    let paired = files.r1.metadata()?.len() != 0;
    if files.singleton.metadata()?.len() != 0
        || paired != (files.r2.metadata()?.len() != 0)
        || paired == (files.other.metadata()?.len() != 0)
    {
        return Err(unsupported().into());
    }
    if before.paired != if paired { before.primary } else { 0 } {
        return Err(unsupported().into());
    }
    Ok((paired, before))
}

// Check minimap2's dictionary in order before adding the verified target M5s.
// Use only fixed filenames in @PG. Never pass sample metadata as a CLI argument.
fn target_header(dir: &Path, h: &SamHeader, dst: &Reference, source: Option<&SamHeader>) -> AppResult<()> {
    let dict = fs::read_to_string(dst.path.with_extension("dict"))?;
    let expected = SamHeader::parse(&dict);
    if h.sort_order.as_deref() != Some("coordinate")
        || h.sequences.len() != expected.sequences.len()
        || h.sequences
            .iter()
            .zip(&expected.sequences)
            .any(|(a, b)| a.name != b.name || a.length != b.length)
    {
        return Err(verify_error());
    }
    let mut header = BufWriter::new(File::create_new(dir.join("target.sam"))?);
    writeln!(header, "@HD\tVN:1.6\tSO:coordinate")?;
    for row in dict.lines().skip(1) {
        writeln!(header, "{row}")?;
    }
    if let Some(rg) = source.and_then(|h| h.read_groups.first()) {
        write!(header, "@RG\tID:gd")?;
        if let Some(name) = &rg.sample {
            if name.chars().any(char::is_control) {
                return Err(unsupported());
            }
            write!(header, "\tSM:{name}")?;
        }
        writeln!(header)?;
    }
    write!(header, "@PG\tID:minimap2\tPN:minimap2\tVN:2.31-r1302")?;
    if source.is_some() {
        write!(header, "\tCL:minimap2 -ax sr --secondary=no")?;
    }
    writeln!(header)?;
    header.flush()?;
    Ok(())
}

struct Alignment<'a> {
    ctx: &'a Ctx,
    tools: &'a Tools,
    dir: &'a Path,
    mm: &'a EngineInfo,
    paired: bool,
    has_rg: bool,
    plan: Plan,
}
impl Alignment<'_> {
    async fn build_index(&self) -> FResult<()> {
        let cmd = self.mm.command().current_dir(self.dir).args([
            "-x",
            "sr",
            "-I",
            "4G",
            "-t",
            &self.plan.threads.to_string(),
            "-d",
            "target.mmi",
            "target_reference_id.fa",
        ]);
        run(self.ctx, cmd, "Minimap2 · index").await
    }
    async fn map(&self, shard: bool, output: &Path, stage: &str) -> FResult<()> {
        let mut align = self.mm.command().current_dir(self.dir).args([
            "-ax",
            "sr",
            "--secondary=no",
            "-I",
            "4G",
            "-t",
            &self.plan.threads.to_string(),
            "-K",
            &format!("{}M", self.plan.batch_mb),
        ]);
        if self.has_rg {
            align = align.args(["-R", r"@RG\tID:gd"]);
        }
        align = match (shard, self.paired) {
            (false, true) => align.args(["target_reference_id.fa", "r1.fq", "r2.fq"]),
            (false, false) => align.args(["target_reference_id.fa", "single.fq"]),
            (true, true) => align.args(["target.mmi", "chunk0.fq", "chunk1.fq"]),
            (true, false) => align.args(["target.mmi", "chunk0.fq"]),
        };
        let sort = self
            .tools
            .sam()
            .current_dir(self.dir)
            .args([
                "sort",
                "--no-PG",
                "-m",
                &format!("{}M", self.plan.sort_mib),
                "-T",
                "sort",
                "-o",
            ])
            .arg(output)
            .arg("-");
        self.ctx.check_cancel()?;
        self.ctx
            .run_tools(vec![align, sort], stage, None, vec![output.to_owned()])
            .await?;
        Ok(())
    }
}

// Accept only normalized FASTQ in the caller's private scratch directory.
// The alignment, memory budget and target dictionary checks are shared with
// cross-reference realignment. A raw input has no source header or read group.
pub(super) async fn align_reads(ctx: &Ctx, dir: &Path, dst: &Reference, paired: bool, plan: Plan) -> FResult<()> {
    let tools = ctx.app.tools().await?;
    let mm = aligner(&ctx.app).await?;
    let work = Alignment {
        ctx,
        tools: &tools,
        dir,
        mm: &mm,
        paired,
        has_rg: false,
        plan,
    };
    let sorted = dir.join("sorted.bam");
    work.map(false, &sorted, "Minimap2 · FASTQ → BAM").await?;
    ctx.check_cancel()?;
    let hdr = crate::files::read_header(&ctx.app, &sorted).await?;
    target_header(dir, &hdr, dst, None)?;
    Ok(())
}

pub(super) async fn check_reads(
    ctx: &Ctx,
    path: &Path,
    dst: &Reference,
    n: u64,
    paired: bool,
    plan: Plan,
) -> FResult<u64> {
    let tools = ctx.app.tools().await?;
    let hdr = crate::files::read_header(&ctx.app, path).await?;
    check_source(&hdr, dst)?;
    let counts = Quality::measure(ctx, &tools, path, Some(&dst.path), plan.threads).await?;
    if hdr.sort_order.as_deref() != Some("coordinate")
        || hdr.sequences.len() != dst.rows.len()
        || hdr.sequences.iter().any(|s| s.uri.is_some())
        || !hdr.read_groups.is_empty()
        || hdr.programs.iter().any(|program| program.command_line.is_some())
        || counts.primary != n
        || counts.paired != if paired { n } else { 0 }
    {
        return Err(verify_error().into());
    }
    if counts.mapped == 0 {
        return Err(AppError::new(ErrorCode::ReferenceMismatch)
            .with_messages(
                "没有读段比对到所选参考，请核对参考或使用原样归档",
                "No reads mapped to the selected reference. Check the reference or use a ZIP archive.",
            )
            .into());
    }
    Ok(counts.mapped)
}

pub(crate) async fn execute(ctx: &Ctx, input: PathBuf) -> FResult<Value> {
    let app = &ctx.app;
    let _lock = app.tool_lock.read().await;
    let mm = aligner(app).await?;
    let tools = app.tools().await?;
    let (out, idx) = destinations(app, Path::new(ctx.job.output_path.as_deref().ok_or_else(incompatible)?))?;
    let parent = out.parent().ok_or_else(incompatible)?;
    jobs::check_space(
        app,
        parent,
        ctx.job.params["estimated_output_bytes"].as_u64().unwrap_or(0),
    )
    .await?;
    let target_id = ctx.param_str("target_reference_id").ok_or_else(incompatible)?;
    let bases = references::get(app, &target_id).await?.total_length;
    let plan = Plan::for_job(ctx, bases).await?;
    ctx.stage(
        &format!("Minimap2 · {} threads · ~{} MiB", plan.threads, plan.estimated_mib),
        ProgressKind::Unsupported,
        None,
    )
    .await;
    let mut builder = tempfile::Builder::new();
    builder.prefix(".realign-part-");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        builder.permissions(fs::Permissions::from_mode(0o700));
    }
    let dir = builder.tempdir_in(parent)?;
    let p = dir.path();
    let src = stage_ref(ctx, p, "reference_id").await?;
    let dst = stage_ref(ctx, p, "target_reference_id").await?;
    if src.rows == dst.rows
        || dst
            .rows
            .values()
            .try_fold(0u64, |sum, r| sum.checked_add(r.length))
            .is_none_or(|n| n > 4_000_000_000)
    {
        return Err(incompatible().into());
    }
    // A private snapshot binds all validation passes to the same bytes.
    ctx.stage("BAM / CRAM · SHA-256", ProgressKind::Unsupported, None).await;
    let reads = p.join("reads.hts");
    let path = reads.clone();
    let cancel = ctx.cancel.clone();
    let hash = tokio::task::spawn_blocking(move || snapshot(&input, &path, &cancel))
        .await
        .map_err(AppError::internal)?;
    ctx.check_cancel()?;
    let hash = hash?;
    let format = format::detect_path(&reads)?.format;
    if !matches!(format, format::FileFormat::Bam | format::FileFormat::Cram)
        || ctx.param_str("input_format").as_deref() != Some(format.as_str())
    {
        return Err(unsupported().into());
    }
    run(ctx, tools.quickcheck(&reads), "quickcheck").await?;
    let h = crate::files::read_header(app, &reads).await?;
    check_source(&h, &src)?;
    let (paired, before) = recover(ctx, &tools, p, &reads, &src, plan).await?;
    let n = before.primary;
    fs::remove_file(&reads)?;
    let work = Alignment {
        ctx,
        tools: &tools,
        dir: p,
        mm: &mm,
        paired,
        has_rg: !h.read_groups.is_empty(),
        plan,
    };
    let sorted = p.join("sorted.bam");
    let checkpoint = if ctx.job.params["checkpoint_id"].is_string() {
        Some(shards::resume(&work, &hash, &src, &dst, n).await?)
    } else {
        work.map(false, &sorted, "Minimap2 · sr → BAM").await?;
        None
    };
    ctx.check_cancel()?;
    let hdr = crate::files::read_header(app, &sorted).await?;
    target_header(p, &hdr, &dst, Some(&h))?;
    let bam = p.join("result.bam");
    let csi = p.join("result.bam.csi");
    run(
        ctx,
        tools
            .sam()
            .current_dir(p)
            .args(["reheader", "-P", "target.sam", "sorted.bam"])
            .stdout_to(&bam),
        "Target M5",
    )
    .await?;
    run(ctx, tools.quickcheck(&bam), "quickcheck").await?;
    let final_header = crate::files::read_header(app, &bam).await?;
    check_source(&final_header, &dst)?;
    let after = Quality::measure(ctx, &tools, &bam, None, plan.threads).await?;
    let mapped = after.mapped;
    if after.primary != n
        || before.paired != after.paired
        || mapped == 0
        || final_header.sort_order.as_deref() != Some("coordinate")
    {
        return Err(unsupported()
            .with_messages(
                "读段数量不一致或未比对到目标，请检查输入和目标参考",
                "Read count changed or no reads mapped to target",
            )
            .into());
    }
    run(ctx, tools.index(&bam, &csi, true, plan.threads), "CSI").await?;
    if csi.metadata()?.len() == 0 {
        return Err(verify_error().into());
    }
    for file in [&csi, &bam] {
        File::options().write(true).open(file)?.sync_all()?;
    }
    let mut record = json!({
        "tool_id": "Minimap2 · samtools",
        "resources":plan,
        "quality":{"before":before,"after":after},
        "minimap2": mm.version,
        "input_sha256": hash,
        "source_sha256": src.sha,
        "source_build_hint": src.build,
        "target_sha256": dst.sha,
        "target_build_hint": dst.build,
        "paired": paired,
        "primary_reads": n,
        "mapped_reads": mapped,
        "unmapped_reads": n-mapped,
        "bytes": bam.metadata()?.len()
    });
    ctx.check_cancel()?;
    destinations(app, &out)?;
    jobs::publish_batch(&[(&csi, &idx), (&bam, &out)])?;
    if let Some(cp) = checkpoint {
        record["checkpoint"] =
            json!({"total":cp.total,"reused":cp.reused,"records":cp.records,"cleaned":cp.clear().is_ok()});
    }
    if let Ok(f) = crate::files::register(app, &out.to_string_lossy(), true).await {
        record["output_file_id"] = json!(f.id);
    }
    app.emit(crate::events::Event::FilesChanged);
    Ok(record)
}
