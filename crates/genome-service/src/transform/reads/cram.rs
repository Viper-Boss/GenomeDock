// SPDX-License-Identifier: AGPL-3.0-only
//! Map verified short reads, re-encode with the exact selected reference,
//! then decode the *final* CRAM and compare each mate in original orientation.
use super::*;
use genome_tools::samtools::Tools;
use realign::resources::Plan;

async fn read_back(ctx: &Ctx, tools: &Tools, dir: &Path, stats: &[Stats]) -> FResult<()> {
    let paired = stats.len() == 2;
    for (i, expected) in stats.iter().enumerate() {
        ctx.check_cancel()?;
        let flag = match (paired, i) {
            (false, _) => "0",
            (true, 0) => "65",
            _ => "129",
        };
        let sam = || tools.sam().current_dir(dir);
        // Split mates before fastq. Coordinate order may change, but each
        // original name, sequence and quality tuple must survive together.
        // -n keeps normalized names. The verifier consumes the entire pipe.
        let decode = sam().args([
            "view",
            "-u",
            "--no-PG",
            "-T",
            "target_reference_id.fa",
            "-F",
            "2304",
            "-f",
            flag,
            "result.cram",
        ]);
        let fastq = sam().args(["fastq", "-n", "-"]);
        let stage = if i == 0 {
            "CRAM · R1 · SEQ + QUAL"
        } else {
            "CRAM · R2 · SEQ + QUAL"
        };
        let result = ctx
            .run_tools_stream(
                vec![decode, fastq],
                stage,
                None,
                vec![],
                Some(expected.content.verifier()),
            )
            .await;
        match result {
            Err(Fail::Error(e)) if e.code == ErrorCode::ChecksumFailed => return Err(failed_verification().into()),
            other => {
                other?;
            }
        }
    }
    Ok(())
}

pub(super) async fn encode(ctx: &Ctx, dir: &Path, dst: &Reference, stats: &[Stats], plan: Plan) -> FResult<u64> {
    let reads = stats.iter().map(|s| s.reads).sum::<u64>();
    let paired = stats.len() == 2;
    let tools = ctx.app.tools().await?;
    let sam = || tools.sam().current_dir(dir);
    realign::align_reads(ctx, dir, dst, paired, plan).await?;
    ctx.check_cancel()?;
    // The expected summaries were collected during normalization. Release
    // private copies before writing CRAM; never touch the registered sources.
    let names: &[&str] = if paired { &["r1.fq", "r2.fq"] } else { &["single.fq"] };
    for name in names {
        fs::remove_file(dir.join(name))?;
    }
    let raw = dir.join("encoded.cram");
    let output = dir.join("result.cram");
    let idx = dir.join("result.cram.crai");
    // The encoder adds an absolute UR tag even with --no-PG. Replace only
    // the header of this new alignment, using the checked, ordered M5 list.
    let cmd = sam().args([
        "view",
        "--no-PG",
        "-C",
        "-T",
        "target_reference_id.fa",
        "-@",
        &plan.threads.saturating_sub(1).to_string(),
        "-o",
        "encoded.cram",
        "sorted.bam",
    ]);
    ctx.run_tools(
        vec![cmd],
        "CRAM · 压缩 / Encode",
        Some(dir.join("sorted.bam")),
        vec![raw.clone()],
    )
    .await?;
    fs::remove_file(dir.join("sorted.bam"))?;
    run(
        ctx,
        sam()
            .args(["reheader", "-P", "target.sam", "encoded.cram"])
            .stdout_to(&output),
        "CRAM · M5",
    )
    .await?;
    fs::remove_file(raw)?;
    run(ctx, tools.quickcheck(&output), "CRAM · quickcheck").await?;
    let mapped = realign::check_reads(ctx, &output, dst, reads, paired, plan).await?;
    read_back(ctx, &tools, dir, stats).await?;
    run(ctx, tools.index(&output, &idx, false, plan.threads), "CRAI").await?;
    if idx.metadata()?.len() == 0 {
        return Err(failed_verification().into());
    }
    for file in [&output, &idx] {
        let f = File::options().write(true).open(file)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            f.set_permissions(fs::Permissions::from_mode(0o600))?;
        }
        f.sync_all()?;
    }
    Ok(mapped)
}
