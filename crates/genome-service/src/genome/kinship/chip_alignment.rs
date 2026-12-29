// SPDX-License-Identifier: AGPL-3.0-only
//! Local research preview. Only explicit calls at authorized chip targets are counted.
//! BCFtools performs the calling. No intermediate VCF, BCF or target list on disk.
mod checkpoint;
mod source;
pub(super) use checkpoint::{purge, remove_saved};
#[cfg(test)]
mod tests;
use super::{chip::Report, chip_input::Chip, *};
use source::Source;
use std::io::Write;
use tokio::io::AsyncWriteExt;

#[cfg(test)]
static PAUSE: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());
#[cfg(test)]
fn pause_after_first(id: &str) {
    PAUSE.lock().unwrap().push(id.to_owned())
}
#[cfg(test)]
pub(super) fn should_pause(id: &str) -> bool {
    let mut ids = PAUSE.lock().unwrap();
    if let Some(i) = ids.iter().position(|v| v == id) {
        ids.swap_remove(i);
        true
    } else {
        false
    }
}

#[derive(Serialize, Deserialize)]
pub(super) struct Coverage {
    chrom: u8,
    targets: u64,
    eligible: u64,
    comparable: u64,
    uncovered: u64,
}

#[derive(Serialize, Deserialize)]
pub(super) struct Summary {
    format: String,
    uncovered: u64,
}

fn failed() -> AppError {
    AppError::invalid(
        "未能完整读取目标位点。请检查 BAM/CRAM、索引、本地参考和 bcftools 版本。",
        "Could not complete targeted calling. Check the BAM/CRAM, index, local reference and bcftools version.",
    )
}

// PL is ordered 00, 01, 11 for a diploid, biallelic call. bcftools may
// omit GQ for 0/0. Never substitute depth or site QUAL for genotype evidence.
fn confident(pl: &str, dose: usize) -> bool {
    let mut scores = pl.split(',');
    for i in 0..3 {
        let Some(n) = scores.next().and_then(|s| s.parse::<u32>().ok()) else {
            return false;
        };
        if (i == dose && n != 0) || (i != dose && n < 20) {
            return false;
        }
    }
    scores.next().is_none()
}

fn record(fields: &[&str], pair: [u8; 2], chrom: u8, stats: &mut Stats, report: &mut Report) -> AppResult<()> {
    if !matches!(fields[6], "." | "PASS") {
        stats.filtered += 1;
        return Ok(());
    }
    let tags = fields[8].split(':').zip(fields[9].split(':'));
    let get = |key: &str| tags.clone().find(|(k, _)| *k == key).map(|(_, v)| v).unwrap_or(".");
    if tags.clone().next().map(|(k, _)| k) != Some("GT") {
        return Err(failed());
    }
    let gt = get("GT");
    if gt.contains('.') || get("DP") == "." {
        stats.missing += 1;
        return Ok(());
    }
    let Some(r) = base(fields[3]) else {
        stats.unsupported += 1;
        return Ok(());
    };
    let alt = match fields[4] {
        "<*>" | "<NON_REF>" | "." => None,
        s => match base(s) {
            Some(a) if a != r => Some(a),
            _ => {
                stats.unsupported += 1;
                return Ok(());
            }
        },
    };
    let dose = match gt {
        "0/0" | "0|0" => 0,
        "0/1" | "1/0" | "0|1" | "1|0" if alt.is_some() => 1,
        "1/1" | "1|1" if alt.is_some() => 2,
        _ => {
            stats.unsupported += 1;
            return Ok(());
        }
    };
    let depth = get("DP").parse::<u32>().map_err(|_| failed())?;
    if !(10..=250).contains(&depth)
        || !confident(get("PL"), dose)
        || (dose != 0 && !get("GQ").parse::<u32>().is_ok_and(|n| n >= 20))
    {
        stats.low_quality += 1;
        return Ok(());
    }
    stats.eligible += 1;
    // When B is 0/0 we do not know the chip probe's alternate allele.
    // A third distinct allele across the two calls is not comparable.
    let a = alt.unwrap_or(r);
    let other = if pair[0] != r { pair[0] } else { pair[1] };
    let candidate = alt.unwrap_or(other);
    if pair.iter().any(|&b| b != r && b != candidate) {
        report.incompatible += 1;
    } else {
        report.record(chrom, pair, [[r, r], [r, a], [a, a]][dose]);
    }
    Ok(())
}

fn command(src: &Source) -> Command {
    let mut c = Command::new(&src.bcf);
    let cache = src.cache.join("%2s").join("%2s").join("%s");
    c.stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .env("REF_PATH", &cache)
        .env("REF_CACHE", &cache)
        .env_remove("HTS_PATH")
        .env_remove("BCFTOOLS_PLUGINS")
        .env("LC_ALL", "C")
        .kill_on_drop(true);
    hide_console(&mut c);
    c
}

// Fail closed on HTS warnings even if the child happens to exit successfully.
// Version-specific informational lines only. Do not retain or log stderr.
async fn diagnostics(reader: tokio::process::ChildStderr) -> AppResult<()> {
    let mut data = Vec::new();
    reader.take(8193).read_to_end(&mut data).await?;
    if data.len() > 8192 {
        return Err(failed());
    }
    for message in std::str::from_utf8(&data).map_err(|_| failed())?.lines().map(str::trim) {
        if !(message.is_empty()
            || message == "[mpileup] 1 samples in 1 input files"
            || message == "[mpileup] maximum number of reads per input file set to -d 251"
            || message
                == "Warning: `bcftools call -m` emits all callable sites, not just variants; use -v for variants only")
        {
            return Err(failed());
        }
    }
    Ok(())
}

async fn parse_calls(
    reader: ChildStdout,
    chr: &ContigDigest,
    chip: &Chip,
    report: &mut Report,
    stats: &mut Stats,
    tracking: Tracking<'_>,
) -> AppResult<Vec<(u64, u8)>> {
    let n = autosome(&chr.name).ok_or_else(mismatch)?;
    let mut stream = BufReader::with_capacity(65536, reader);
    let mut line = String::new();
    let mut header = false;
    let mut header_size = 0;
    let mut refs = Vec::new();
    let mut last = 0;
    let mut scanned = 0;
    loop {
        line.clear();
        let bytes = (&mut stream)
            .take(1 << 20)
            .read_line(&mut line)
            .await
            .map_err(|_| failed())?;
        if bytes == 0 {
            break;
        }
        if !line.ends_with('\n') {
            return Err(failed());
        }
        if !header {
            header_size += bytes;
            if header_size > 8 << 20 {
                return Err(failed());
            }
            if line.starts_with("##") {
                continue;
            }
            if !line.starts_with("#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\tFORMAT\t")
                || line.split('\t').count() != 10
            {
                return Err(failed());
            }
            header = true;
            continue;
        }
        let fields: Vec<_> = line.trim_end_matches(['\r', '\n']).split('\t').take(11).collect();
        if fields.len() != 10 || fields[0] != chr.name {
            return Err(failed());
        }
        let pos = fields[1].parse::<u64>().map_err(|_| failed())?;
        if pos <= last || pos > chr.length {
            return Err(failed());
        }
        last = pos;
        while tracking.positions.get(scanned).is_some_and(|&target| target <= pos) {
            scanned += 1;
        }
        tracking.run.update(n, scanned, false)?;
        let pair = *chip.calls.get(&(n, pos)).ok_or_else(failed)?;
        let [r] = fields[3].as_bytes() else {
            return Err(mismatch());
        };
        refs.push((pos, *r));
        record(&fields, pair, n, stats, report)?;
    }
    if !header {
        return Err(failed());
    }
    Ok(refs)
}

struct Tracking<'a> {
    run: &'a chip::Run<'a>,
    positions: &'a [u64],
}

async fn run_chromosome(
    src: &Source,
    groups: &Path,
    chr: &ContigDigest,
    chip: &Chip,
    tracking: Tracking<'_>,
    report: &mut Report,
    stats: &mut Stats,
) -> AppResult<Vec<(u64, u8)>> {
    // Stream across a chromosome with -T rather than hundreds of thousands of index seeks.
    let positions = tracking.positions;
    let Some((&first, &last)) = positions.first().zip(positions.last()) else {
        return Err(failed());
    };
    if first == 0 || last > chr.length {
        return Err(mismatch());
    }
    let region = format!("{}:{first}-{last}", chr.name);
    let mut targets = Vec::with_capacity(positions.len() * 15);
    for pos in positions {
        writeln!(targets, "{}\t{pos}", chr.name)?;
    }
    // 3844 excludes unmapped, secondary, failed-QC, duplicate and supplementary reads.
    let mut pile = command(src)
        .args([
            "mpileup",
            "--no-version",
            "-Ou",
            "-I",
            "-q",
            "20",
            "-Q",
            "20",
            "-d",
            "251",
            "--skip-any-set",
            "3844",
            "-a",
            "FORMAT/DP",
            "-r",
            &region,
            "-T",
            "-",
            "-G",
        ])
        .arg(groups)
        .arg("-f")
        .arg(&src.fasta)
        .arg(format!("{}##idx##{}", src.path.display(), src.index.display()))
        .spawn()
        .map_err(|_| failed())?;
    let guard = ProcessTreeGuard::new();
    if let Some(pid) = pile.id() {
        guard.assign(pid)
    }
    // Retain PL for non-variant positions (including the symbolic unseen allele).
    let mut caller = command(src)
        .args([
            "call",
            "--no-version",
            "--ploidy",
            "2",
            "-m",
            "-A",
            "-*",
            "-a",
            "GQ",
            "-Ov",
        ])
        .spawn()
        .map_err(|_| failed())?;
    if let Some(pid) = caller.id() {
        guard.assign(pid)
    }
    let mut target_pipe = pile.stdin.take().ok_or_else(failed)?;
    let mut output = pile.stdout.take().ok_or_else(failed)?;
    let mut input = caller.stdin.take().ok_or_else(failed)?;
    let result = caller.stdout.take().ok_or_else(failed)?;
    let err1 = pile.stderr.take().ok_or_else(failed)?;
    let err2 = caller.stderr.take().ok_or_else(failed)?;
    let feed = async move {
        target_pipe.write_all(&targets).await.map_err(|_| failed())?;
        Ok::<(), AppError>(())
    };
    let pipe = async move {
        tokio::io::copy(&mut output, &mut input).await.map_err(|_| failed())?;
        Ok::<(), AppError>(())
    };
    let (_, _, _, _, refs) = tokio::try_join!(
        feed,
        pipe,
        diagnostics(err1),
        diagnostics(err2),
        parse_calls(result, chr, chip, report, stats, tracking)
    )?;
    if !pile.wait().await?.success() || !caller.wait().await?.success() {
        return Err(failed());
    }
    Ok(refs)
}

pub(super) async fn scan(
    app: &App,
    id: &str,
    reference_id: &str,
    chip: &Chip,
    run: &chip::Run<'_>,
    identity: (&[u8], &[u8; 32]),
) -> AppResult<Report> {
    let _guard = app.tool_lock.read().await;
    let src = source::inspect(app, id, reference_id, &chip.summary.assembly).await?;
    let offsets = chip_wgs::offsets(&src.fasta, &src.rows).await?;
    let mut fasta = tokio::fs::File::open(&src.fasta).await?;
    let store = checkpoint::Store::open(app, &src, run, identity).await?;
    let (mut report, mut stats) = store
        .as_ref()
        .map(|s| s.restore())
        .transpose()?
        .flatten()
        .unwrap_or_default();
    if store.is_some() && source::inspect(app, id, reference_id, &chip.summary.assembly).await? != src {
        return Err(AppError::new(ErrorCode::Conflict));
    }
    report.resumed = report.coverage.len();
    let mut targets = BTreeMap::<u8, Vec<u64>>::new();
    for &(chrom, pos) in chip.calls.keys() {
        targets.entry(chrom).or_default().push(pos)
    }
    let chromosomes = targets.len();
    for row in &report.coverage {
        if targets.remove(&row.chrom).map(|v| v.len() as u64) != Some(row.targets) {
            return Err(failed());
        }
    }
    let skipped = report.coverage.iter().map(|r| r.targets).sum();
    run.begin(
        chip.summary.eligible,
        chromosomes,
        store.as_ref().map(|s| s.path.as_path()),
        skipped,
        report.resumed,
    )?;
    // The only side file contains read group IDs. It is unlinked on drop.
    let dir = app.cfg.private_dir();
    if dir.is_symlink() || !dir.is_dir() {
        return Err(AppError::new(ErrorCode::PathForbidden));
    }
    let mut groups = tempfile::NamedTempFile::new_in(dir)?;
    for id in &src.rgs {
        writeln!(groups, "{id}")?;
    }
    groups.flush()?;
    for chr in &src.chromosomes {
        let chrom = autosome(&chr.name).ok_or_else(mismatch)?;
        let Some(mut positions) = targets.remove(&chrom) else {
            continue;
        };
        positions.sort_unstable();
        run.update(chrom, 0, false)?;
        let (eligible, comparable) = (stats.eligible, report.comparable);
        let refs = run_chromosome(
            &src,
            groups.path(),
            chr,
            chip,
            Tracking {
                run,
                positions: &positions,
            },
            &mut report,
            &mut stats,
        )
        .await?;
        run.update(chrom, positions.len(), true)?;
        chip_wgs::verify_ref(&mut fasta, *offsets.get(&chrom).ok_or_else(mismatch)?, chr, &refs).await?;
        let uncovered = (positions.len() - refs.len()) as u64;
        stats.missing += uncovered;
        report.coverage.push(Coverage {
            chrom,
            targets: positions.len() as u64,
            eligible: stats.eligible - eligible,
            comparable: report.comparable - comparable,
            uncovered,
        });
        if store.is_some() {
            src.check_snapshot(app)?;
        }
        run.commit(|| match &store {
            Some(s) => s.save(&report, &stats),
            None => Ok(()),
        })?;
    }
    if !targets.is_empty() {
        return Err(mismatch());
    }
    groups.close()?;
    if source::inspect(app, id, reference_id, &chip.summary.assembly).await? != src {
        return Err(AppError::new(ErrorCode::Conflict));
    }
    let uncovered = report.coverage.iter().map(|r| r.uncovered).sum();
    stats.records = chip.summary.eligible;
    stats.unpaired = stats.eligible - report.comparable;
    report.wgs = Some(stats);
    report.alignment = Some(Summary {
        format: src.format.to_owned(),
        uncovered,
    });
    Ok(report)
}
