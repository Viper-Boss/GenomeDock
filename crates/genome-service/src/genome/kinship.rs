// SPDX-License-Identifier: AGPL-3.0-only
//! Local pair/trio comparisons with an optional fixed-panel likelihood model.
//! No relationship classification, sample identifiers in results or saved reports.
use super::{
    explore::single_sample,
    frequencies,
    window::{vcf_source, VcfHeader, SLOTS},
    *,
};
use genome_core::{fasta::ContigDigest, model::ValidationStatus};
use genome_tools::runner::{hide_console, ProcessTreeGuard};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashSet},
    process::Stdio,
    time::Duration,
};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, BufReader},
    process::{Child, ChildStdout, Command},
};

pub mod chip;
mod chip_alignment;
mod chip_input;
mod chip_wgs;
mod joint;
mod linkage;
mod model;
#[cfg(test)]
mod tests;

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Minor {
    None,
    Authorized,
    Unauthorized,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    left_id: String,
    right_id: String,
    third_id: Option<String>,
    reference_id: String,
    consent_left: bool,
    consent_right: bool,
    #[serde(default)]
    consent_third: bool,
    minor: Minor,
    research_only: bool,
    panel_id: Option<String>,
    #[serde(default)]
    confirm_model: bool,
    linkage: Option<linkage::Input>,
    #[serde(default)]
    confirm_linkage: bool,
    joint: Option<joint::Input>,
    #[serde(default)]
    confirm_joint: bool,
    #[serde(default)]
    confirm_regularization: bool,
}

fn invalid() -> AppError {
    AppError::invalid(
        "请核对单样本 VCF、排序、索引和 GT、GQ、DP 字段",
        "Check single-sample VCFs, sorting, indexes and GT, GQ, DP fields",
    )
}
fn duplicate() -> AppError {
    AppError::invalid(
        "文件或样本标识重复，请核对来源",
        "Duplicate file or sample ID. Check sample provenance.",
    )
}
impl Request {
    fn consent(&self) -> AppResult<Vec<&str>> {
        if !self.consent_left
            || !self.consent_right
            || !self.research_only
            || self.panel_id.is_some() != self.confirm_model
            || self.linkage.is_some() != self.confirm_linkage
            || self.joint.is_some() != self.confirm_joint
            || self.joint.as_ref().is_some_and(|j| j.regularize) != self.confirm_regularization
            || (self.confirm_joint && self.confirm_linkage)
            || ((self.confirm_linkage || self.confirm_joint) && !self.confirm_model)
            || matches!(self.minor, Minor::Unauthorized)
            || (self.third_id.is_some() && !self.consent_third)
        {
            return Err(AppError::new(ErrorCode::Forbidden));
        }
        let mut ids = vec![self.left_id.as_str(), self.right_id.as_str()];
        if let Some(id) = &self.third_id {
            ids.push(id);
        }
        if ids.iter().collect::<HashSet<_>>().len() != ids.len() {
            return Err(duplicate());
        }
        Ok(ids)
    }
}

fn autosome(name: &str) -> Option<u8> {
    let digits = name.strip_prefix("chr").unwrap_or(name);
    digits
        .parse::<u8>()
        .ok()
        .filter(|n| (1..=22).contains(n) && n.to_string() == digits)
}

fn dictionary(rows: &[ContigDigest]) -> AppResult<(&'static str, Vec<&ContigDigest>)> {
    let mut autosomes = rows.iter().filter(|r| autosome(&r.name).is_some()).collect::<Vec<_>>();
    autosomes.sort_by_key(|r| autosome(&r.name));
    if autosomes.is_empty()
        || autosomes
            .windows(2)
            .any(|w| autosome(&w[0].name) == autosome(&w[1].name))
    {
        return Err(mismatch());
    }
    let assembly = if rows.len() == autosomes.len() && rows.iter().all(|r| (1..=1_000_000).contains(&r.length)) {
        "sandbox"
    } else {
        crate::genes::assembly(rows).ok_or_else(mismatch)?
    };
    Ok((assembly, autosomes))
}

fn sample<'a>(bytes: &'a [u8], autosomes: &[&ContigDigest]) -> AppResult<&'a str> {
    single_sample(bytes)?;
    let header = VcfHeader::parse(bytes)?;
    for r in autosomes {
        header.check(&r.name, &r.md5, r.length)?;
    }
    let text = std::str::from_utf8(bytes).map_err(|_| invalid())?;
    for label in ["##FORMAT=<ID=GQ,", "##FORMAT=<ID=DP,"] {
        if !text
            .lines()
            .any(|l| l.starts_with(label) && l.contains(",Number=1,") && l.contains(",Type=Integer,"))
        {
            return Err(invalid());
        }
    }
    text.lines()
        .find(|s| s.starts_with("#CHROM\t"))
        .and_then(|l| l.rsplit('\t').next())
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != ".")
        .ok_or_else(invalid)
}

#[derive(Default, Serialize, Deserialize)]
struct Stats {
    records: u64,
    eligible: u64,
    filtered: u64,
    missing: u64,
    low_quality: u64,
    unsupported: u64,
    unpaired: u64,
    // Reported by calls(). Not part of the saved chip checkpoint format.
    #[serde(skip)]
    reference: u64,
    #[serde(skip)]
    unfiltered: u64,
}
impl Stats {
    // Eligible 0/0 calls, and eligible calls whose FILTER is "." (never
    // filtered). A file without 0/0 records cannot show opposite homozygotes.
    fn calls(&self) -> Value {
        json!({"reference": self.reference, "unfiltered": self.unfiltered})
    }
}
#[derive(Default, Serialize)]
struct Counts {
    comparable: u64,
    ibs0: u64,
    ibs1: u64,
    ibs2: u64,
    trio_comparable: u64,
    mendel_errors: u64,
    known_ibs0: u64,
}

#[derive(Clone, Copy, Debug)]
struct Call {
    pos: u64,
    bases: [u8; 2],
    dose: u8,
}

fn base(s: &str) -> Option<u8> {
    match s.as_bytes() {
        [c] if b"ACGT".contains(c) => Some(*c),
        _ => None,
    }
}

// Count one reason per excluded record. A position represented by multiple
// records is excluded wholesale, even if one of them passes the other gates.
fn genotype(line: &str, stats: &mut Stats) -> AppResult<Option<Call>> {
    let mut cols = line.split('\t');
    let mut next = || cols.next().ok_or_else(invalid);
    let pos = next()?.parse().map_err(|_| invalid())?;
    let (r, a, filter, gt, gq, dp) = (next()?, next()?, next()?, next()?, next()?, next()?);
    let ft = cols.next();
    if cols.next().is_some() {
        return Err(invalid());
    }
    // VCF 4.x: "." means that no filters were applied, not that one failed.
    // Many single-sample callers write it. Depth and quality still apply, and
    // the report states how many of these calls were used.
    if !matches!(filter, "PASS" | ".") || ft.is_some_and(|v| v != "." && v != "PASS") {
        stats.filtered += 1;
        return Ok(None);
    }
    let (Some(r), Some(a)) = (base(r), base(a)) else {
        stats.unsupported += 1;
        return Ok(None);
    };
    if r == a {
        return Err(invalid());
    }
    if gt.contains('.') || gq == "." || dp == "." {
        stats.missing += 1;
        return Ok(None);
    }
    let [x @ (b'0' | b'1'), b'/' | b'|', y @ (b'0' | b'1')] = gt.as_bytes() else {
        stats.unsupported += 1;
        return Ok(None);
    };
    let depth = dp.parse::<u32>().map_err(|_| invalid())?;
    let quality = gq.parse::<u32>().map_err(|_| invalid())?;
    if depth < 10 || quality < 20 {
        stats.low_quality += 1;
        return Ok(None);
    }
    let dose = (x - b'0') + (y - b'0');
    stats.eligible += 1;
    stats.reference += u64::from(dose == 0);
    stats.unfiltered += u64::from(filter == ".");
    Ok(Some(Call {
        pos,
        bases: [r, a],
        dose,
    }))
}

// Diploid biallelic subset of the PLINK 2 Mendel table:
// https://www.cog-genomics.org/plink/2.0/basic_stats#mendel
// Each homozygous ALT parent must pass ALT. Each non-reference
// parent can pass ALT. Every dosage between these bounds is possible.
fn mendel_error(child: u8, first: u8, second: u8) -> bool {
    let min = u8::from(first == 2) + u8::from(second == 2);
    let max = u8::from(first > 0) + u8::from(second > 0);
    !(min..=max).contains(&child)
}

impl Counts {
    fn record(&mut self, child: Call, first: Call, second: Option<Call>) {
        if child.bases != first.bases {
            return;
        }
        self.comparable += 1;
        // https://www.cog-genomics.org/plink/2.0/formats#kin0
        match first.dose.abs_diff(child.dose) {
            2 => self.ibs0 += 1,
            1 => self.ibs1 += 1,
            _ => self.ibs2 += 1,
        }
        if let Some(other) = second.filter(|s| s.bases == child.bases && s.pos == child.pos) {
            self.trio_comparable += 1;
            self.known_ibs0 += u64::from(other.dose.abs_diff(child.dose) == 2);
            self.mendel_errors += u64::from(mendel_error(child.dose, first.dose, other.dose));
        }
    }
}

struct Stream {
    child: Child,
    _guard: ProcessTreeGuard,
    diagnostics: tokio::task::JoinHandle<std::io::Result<u64>>,
    reader: BufReader<ChildStdout>,
    row: String,
    next_row: String,
    last: u64,
    length: u64,
}

impl Stream {
    fn start(engine: &Path, path: &Path, chr: &ContigDigest, region: &str) -> AppResult<Self> {
        let mut cmd = Command::new(engine);
        cmd.args([
            "query",
            "--allow-undef-tags",
            "--regions-overlap",
            "0",
            "-r",
            region,
            "-f",
            "%POS\t%REF\t%ALT\t%FILTER[\t%GT\t%GQ\t%DP\t%FT]\n",
        ])
        .arg(path)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
        hide_console(&mut cmd);
        let mut child = cmd.spawn().map_err(|_| invalid())?;
        let guard = ProcessTreeGuard::new();
        if let Some(pid) = child.id() {
            guard.assign(pid)
        }
        let reader = BufReader::with_capacity(64 * 1024, child.stdout.take().ok_or_else(invalid)?);
        // HTSlib can warn about truncated or malformed input and still
        // exit successfully. Reject such scans. Do not keep diagnostic text.
        let mut stderr = child.stderr.take().ok_or_else(invalid)?;
        let diagnostics = tokio::spawn(async move { tokio::io::copy(&mut stderr, &mut tokio::io::sink()).await });
        Ok(Self {
            diagnostics,
            child,
            _guard: guard,
            reader,
            row: String::new(),
            next_row: String::new(),
            last: 0,
            length: chr.length,
        })
    }
    async fn read(&mut self) -> AppResult<Option<u64>> {
        self.next_row.clear();
        let n = (&mut self.reader)
            .take(1 << 20)
            .read_line(&mut self.next_row)
            .await
            .map_err(|_| invalid())?;
        if n == 0 {
            return Ok(None);
        }
        if !self.next_row.ends_with('\n') {
            return Err(invalid());
        }
        let pos = self
            .next_row
            .split_once('\t')
            .and_then(|(s, _)| s.parse::<u64>().ok())
            .ok_or_else(invalid)?;
        if pos < self.last || pos == 0 || pos > self.length {
            return Err(invalid());
        }
        self.last = pos;
        Ok(Some(pos))
    }
    async fn next(&mut self, stats: &mut Stats) -> AppResult<Option<Call>> {
        if self.next_row.is_empty() && self.read().await?.is_none() {
            return Ok(None);
        }
        loop {
            std::mem::swap(&mut self.row, &mut self.next_row);
            let pos = self.last;
            let mut count = 1;
            while self.read().await? == Some(pos) {
                count += 1
            }
            stats.records += count;
            if count > 1 {
                stats.unsupported += count
            } else if let Some(call) = genotype(self.row.trim_end_matches(['\r', '\n']), stats)? {
                return Ok(Some(call));
            }
            if self.next_row.is_empty() {
                return Ok(None);
            }
        }
    }
}

// Merge sorted streams in constant space. Drain every stream and verify
// process exit, even if one sample has no eligible records on this chromosome.
async fn scan(
    engine: &Path,
    paths: &[PathBuf],
    chr: &ContigDigest,
    stats: &mut [Stats; 3],
    markers: Option<&BTreeMap<u64, &frequencies::Marker>>,
    evidence: &mut model::Evidence,
) -> AppResult<Counts> {
    // Query all preselected positions for this chromosome in one call.
    // A missing panel slice must never fall back to a whole-chromosome scan.
    let region = match markers {
        Some(map) if map.is_empty() => return Err(mismatch()),
        Some(map) => map
            .values()
            .map(|m| model::region(chr, m))
            .collect::<Vec<_>>()
            .join(","),
        None => chr.name.clone(),
    };
    let mut streams = paths
        .iter()
        .map(|p| Stream::start(engine, p, chr, &region))
        .collect::<AppResult<Vec<_>>>()?;
    let mut rows: [Option<Call>; 3] = [None; 3];
    for (i, s) in streams.iter_mut().enumerate() {
        rows[i] = s.next(&mut stats[i]).await?
    }
    let mut out = Counts::default();
    while let Some(pos) = rows.iter().flatten().map(|s| s.pos).min() {
        if let Some(map) = markers {
            let marker = map.get(&pos).ok_or_else(invalid)?;
            // Another stream may already be at the next marker. Its call is
            // missing here, not a REF/ALT disagreement at this position.
            let current = rows.map(|row| row.filter(|call| call.pos == pos));
            evidence.observe(marker, &chr.name, &current[..paths.len()]);
        }
        if let (Some(child), Some(first)) = (rows[0], rows[1]) {
            if child.pos == pos && first.pos == pos {
                out.record(child, first, rows[2]);
            }
        }
        for (i, s) in streams.iter_mut().enumerate() {
            if rows[i].is_some_and(|s| s.pos == pos) {
                rows[i] = s.next(&mut stats[i]).await?;
            }
        }
    }
    for mut s in streams {
        if !s.child.wait().await.map_err(|_| invalid())?.success()
            || s.diagnostics.await.map_err(|_| invalid())?.map_err(|_| invalid())? != 0
        {
            return Err(invalid());
        }
    }
    Ok(out)
}

async fn analyze(
    app: &App,
    ids: &[&str],
    reference_id: &str,
    panel_id: Option<&str>,
    linkage: Option<&linkage::Input>,
    joint: Option<&joint::Input>,
) -> AppResult<Value> {
    let reference = references::get(app, reference_id).await?;
    if reference.validation_status != ValidationStatus::Verified {
        return Err(mismatch());
    }
    let fasta = fasta_index(app, &reference.fasta_path)?;
    let rows = references::contigs(app, reference_id).await?;
    let (assembly, mut autosomes) = dictionary(&rows)?;
    let panel = if let Some(id) = panel_id {
        let panel = frequencies::get(app, id).await?;
        if panel.id != id {
            return Err(mismatch());
        }
        model::verify(app, &panel, assembly, &fasta, &autosomes).await?;
        autosomes.retain(|chr| panel.markers.iter().any(|m| autosome(&chr.name) == Some(m.chromosome)));
        Some(panel)
    } else {
        None
    };
    let mut evidence = model::Evidence::for_panel(panel.as_ref(), linkage)?;
    if let (Some(input), Some(pair)) = (linkage, &mut evidence.linkage) {
        pair.builtin = input.matches_snapshot(app).await;
    }
    if let Some(input) = joint {
        let selected = panel.as_ref().ok_or_else(invalid)?;
        let cm = crate::genome::recombination::positions(app, selected).await?;
        evidence.joint = Some(input.prepare(selected, &cm)?);
    }
    let engine = crate::vcf::engine(app).await?;
    let mut samples = Vec::new();
    let mut paths = Vec::new();
    for id in ids {
        if files::get(app, id).await?.gvcf {
            return Err(invalid());
        }
        let (_, path, bytes) = vcf_source(app, id).await?;
        let tag = sample(&bytes, &autosomes)?.to_owned();
        if paths.contains(&path) || samples.contains(&tag) {
            return Err(duplicate());
        }
        samples.push(tag);
        paths.push(path);
    }
    let mut stats = [Stats::default(), Stats::default(), Stats::default()];
    let mut per_chromosome = Vec::new();
    let mut total = Counts::default();
    let mut represented = 0;
    for chr in &autosomes {
        let markers = panel.as_ref().map(|p| {
            p.markers
                .iter()
                .filter(|m| autosome(&chr.name) == Some(m.chromosome))
                .map(|m| (m.pos, m))
                .collect::<BTreeMap<_, _>>()
        });
        let count = scan(&engine, &paths, chr, &mut stats, markers.as_ref(), &mut evidence).await?;
        let mut value = json!(count);
        value["chrom"] = json!(chr.name);
        per_chromosome.push(value);
        represented += usize::from(count.comparable > 0);
        total.comparable += count.comparable;
        total.ibs0 += count.ibs0;
        total.ibs1 += count.ibs1;
        total.ibs2 += count.ibs2;
        total.trio_comparable += count.trio_comparable;
        total.mendel_errors += count.mendel_errors;
        total.known_ibs0 += count.known_ibs0;
    }
    for (i, id) in ids.iter().enumerate() {
        let (_, path, bytes) = vcf_source(app, id).await?;
        if path != paths[i] || sample(&bytes, &autosomes)? != samples[i] {
            return Err(invalid());
        }
    }
    let calls = stats[..ids.len()].iter().map(Stats::calls).collect::<Vec<_>>();
    let [mut left, mut right, mut third] = stats;
    left.unpaired = left.eligible - total.comparable;
    right.unpaired = right.eligible - total.comparable;
    third.unpaired = third.eligible - total.trio_comparable;
    let mut report = json!(total);
    if let Some(panel) = panel {
        report["model"] = evidence.report(&panel, ids.len() == 3);
    }
    report["assembly"] = json!(assembly);
    report["calls"] = json!(calls);
    report["left"] = json!(left);
    report["right"] = json!(right);
    report["third"] = json!((ids.len() == 3).then_some(third));
    report["identical"] = json!(total.comparable > 0 && total.ibs2 == total.comparable);
    report["chromosomes"] = json!(per_chromosome.len());
    report["represented"] = json!(represented);
    report["per_chromosome"] = json!(per_chromosome);
    Ok(report)
}

pub async fn compare(app: &App, req: Request) -> AppResult<Value> {
    let ids = req.consent()?;
    let _slot = SLOTS.try_acquire().map_err(|_| AppError::new(ErrorCode::Conflict))?;
    let scan = analyze(
        app,
        &ids,
        &req.reference_id,
        req.panel_id.as_deref(),
        req.linkage.as_ref(),
        req.joint.as_ref(),
    );
    tokio::select! {
        _ = app.shutdown.cancelled() => Err(AppError::new(ErrorCode::JobInterrupted)),
        res = tokio::time::timeout(Duration::from_secs(180), scan) =>
            res.map_err(|_| AppError::new(ErrorCode::EngineFailed).with_messages(
                "亲缘比较超过三分钟，未生成报告",
                "Comparison timed out after three minutes. No report generated."
            ))?,
    }
}
