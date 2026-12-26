// SPDX-License-Identifier: AGPL-3.0-only
//! Offline score calculation. No weights, personal genotypes or results are written here.
//! See docs/HEIGHT_PGS.md for data attribution, units and limitations.
use super::{capture, chromosome, evaluate_pair, mismatch, App, AppError, AppResult, Path, Source, ToolCommand, Value};
use crate::genome::height_models::{Model, MODELS};
use flate2::read::GzDecoder;
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::{BufRead, BufReader, BufWriter, Read, Write},
    path::PathBuf,
};

#[cfg(test)]
mod tests;

// Non-effect bases derived from Chiou et al., Tables 1-2 (CC0 data), joined on
// rsID, GRCh38 position and risk allele in *pinned file order*. No betas embedded.
const PARTNERS: &[u8;251] = b"CTGGCGCGTGAATGTGTTTCAGCTCTGCAGCCTTATATCCTACGGCATTCTCAGATAACATAGGAACTCGACGTCCGCCGGAAAGATCAAATAGGTCTGTCTTCTCCAGTCCGCACTGTTGGTGAAGTATAATCCGTACGCTATATCTTGTTCCATAAGTGATCGATCGGCCATCTGAGTCTACTCGCTCCTATCGCTGTTCGAAGGTATGGTGTAGTACGAAATAGTCTAAATTGTAGCAGACCAGTTCA";

#[derive(Clone, Copy)]
struct Panel {
    file: Model,
    build: &'static str,
    assembly: &'static str,
    variants: usize,
    zero: usize,
}
fn panel(id: &str) -> AppResult<Panel> {
    let file = MODELS.into_iter().find(|m| m.id == id).ok_or_else(invalid)?;
    match id {
        "PGS002748" => Ok(Panel {
            file,
            build: "GRCh38",
            assembly: "GRCh38",
            variants: 251,
            zero: 0,
        }),
        "PGS002803" => Ok(Panel {
            file,
            build: "hg19",
            assembly: "GRCh37",
            variants: 990_792,
            zero: 34_986,
        }),
        _ => Err(invalid()),
    }
}
fn invalid() -> AppError {
    AppError::invalid(
        "身高评分文件无效或校验失败，请重新获取官方版本",
        "Invalid height score file or checksum. Fetch the pinned version again.",
    )
}
#[derive(Clone, Copy)]
struct Marker {
    beta: f64,
    pos: u32,
    rs: u32, // 0 if the Catalog supplied only genomic coordinates
    chr: u8,
    effect: u8,
    other: u8,
}
fn base(raw: &str) -> Option<u8> {
    match raw.as_bytes() {
        [b @ (b'A' | b'C' | b'G' | b'T')] => Some(*b),
        _ => None,
    }
}
fn marker(row: &str, partner: Option<u8>) -> Option<Marker> {
    let mut fields = row.split('\t');
    let id = fields.next()?;
    let rs = if id.is_empty() {
        0
    } else {
        id.strip_prefix("rs")?.parse().ok()?
    };
    let chr = fields.next()?.parse().ok()?;
    let pos = fields.next()?.parse().ok()?;
    let effect = base(fields.next()?)?;
    let other = match partner {
        Some(b) => b,
        None => base(fields.next()?)?,
    };
    let beta = fields.next()?.parse::<f64>().ok()?;
    if partner.is_none() {
        fields.next()?;
    }
    ((1..=22).contains(&chr) && pos > 0 && fields.next().is_none() && beta.is_finite() && effect != other).then_some(
        Marker {
            beta,
            pos,
            rs,
            chr,
            effect,
            other,
        },
    )
}
fn load(path: &Path, model: Panel) -> AppResult<Vec<Marker>> {
    let meta = path.symlink_metadata().map_err(|_| invalid())?;
    let file = model.file;
    if !meta.is_file() || meta.len() != file.size as u64 {
        return Err(invalid());
    }
    // Hash exactly the same bytes that will be decompressed, even on a shared NAS.
    let mut raw = Vec::with_capacity(file.size);
    File::open(path)
        .map_err(|_| invalid())?
        .take(file.size as u64 + 1)
        .read_to_end(&mut raw)
        .map_err(|_| invalid())?;
    if raw.len() != file.size || hex::encode(Sha256::digest(&raw)) != file.sha {
        return Err(invalid());
    }
    parse(&raw, model)
}
fn parse(raw: &[u8], model: Panel) -> AppResult<Vec<Marker>> {
    let file = model.file;
    let mut reader = BufReader::new(GzDecoder::new(raw));
    let mut line = String::new();
    let mut header = String::new();
    let mut prev = (0, 0);
    let mut count = 0;
    let mut markers = Vec::with_capacity(model.variants - model.zero);
    loop {
        line.clear();
        if reader.read_line(&mut line).map_err(|_| invalid())? == 0 {
            break;
        }
        if line.starts_with('#') {
            header.push_str(&line);
            continue;
        }
        if line.starts_with("rsID\t") {
            continue;
        }
        let partner = if file.id == "PGS002748" {
            Some(*PARTNERS.get(count).ok_or_else(invalid)?)
        } else {
            None
        };
        let site = marker(line.trim_end_matches(['\r', '\n']), partner).ok_or_else(invalid)?;
        if (site.chr, site.pos) <= prev {
            return Err(invalid());
        }
        prev = (site.chr, site.pos);
        count += 1;
        if site.beta != 0. {
            markers.push(site);
        }
    }
    if count != model.variants
        || markers.len() != count - model.zero
        || !header.contains(&format!("#pgs_id={}\n", file.id))
        || !header.contains(&format!("#genome_build={}\n", model.build))
        || !header.contains("#weight_type=beta\n")
    {
        return Err(invalid());
    }
    Ok(markers)
}

#[derive(Default)]
struct Score {
    called: usize,
    missing: usize,
    genotype: usize,
    quality: usize,
    duplicate: usize,
    mismatch: usize,
    contig: usize,
    low: f64,
    high: f64,
    known: f64,
    unknown: f64,
}
impl Score {
    fn add(&mut self, beta: f64, result: Result<usize, &str>) {
        match result {
            Ok(dosage) => {
                self.called += 1;
                self.known += beta.abs();
                self.low += beta * dosage as f64;
                self.high += beta * dosage as f64;
                return;
            }
            Err("missing") => self.missing += 1,
            Err("quality") => self.quality += 1,
            Err("genotype") => self.genotype += 1,
            Err("duplicate") => self.duplicate += 1,
            Err("contig") => self.contig += 1,
            Err(_) => self.mismatch += 1,
        }
        self.unknown += beta.abs();
        self.low += 2. * beta.min(0.);
        self.high += 2. * beta.max(0.);
    }
    fn finish(&self, m: Panel) -> AppResult<Value> {
        let total = m.variants - m.zero;
        if self.called + self.missing + self.quality + self.genotype + self.duplicate + self.mismatch + self.contig
            != total
        {
            return Err(invalid());
        }
        Ok(json!({
            "model": m.file.id, "assembly": m.assembly, "edition": 1, "sha256": m.file.sha,
            "variants": m.variants, "zero": m.zero, "total": total, "called": self.called,
            "missing": self.missing, "genotype": self.genotype, "quality": self.quality,
            "duplicate": self.duplicate, "mismatch": self.mismatch, "contig": self.contig,
            "weight_coverage": self.known / (self.known + self.unknown),
            "score": (self.called == total).then_some(self.low),
            "min_score": self.low, "max_score": self.high
        }))
    }
}

fn dosage(site: Marker, chr: &str, reference: u8, line: &str) -> Result<usize, &'static str> {
    let (alt, flip) = if reference == site.effect {
        (site.other, true)
    } else if reference == site.other {
        (site.effect, false)
    } else {
        return Err("mismatch");
    };
    let id = (site.rs != 0).then(|| format!("rs{}", site.rs));
    let call = evaluate_pair(
        line.as_bytes(),
        id.as_deref(),
        std::str::from_utf8(&[reference]).map_err(|_| "mismatch")?,
        std::str::from_utf8(&[alt]).map_err(|_| "mismatch")?,
        chr,
        u64::from(site.pos),
    )?;
    Ok(if flip { 2 - call.copies } else { call.copies })
}

// BCFtools selects all overlaps, including deletions anchored before the target.
// Map spans back to *every* affected site. Never accept the first of two records.
fn score_chunk(score: &mut Score, sites: &[Marker], chr: &str, fa: &[u8], vcf: &[u8]) -> AppResult<()> {
    let mut rows = vec![Err("missing"); sites.len()];
    let mut overlaps = 0;
    for row in std::str::from_utf8(vcf).map_err(|_| mismatch())?.lines() {
        let mut fields = row.split('\t');
        if fields.next() != Some(chr) {
            return Err(mismatch());
        }
        let pos = fields
            .next()
            .and_then(|p| p.parse::<u32>().ok())
            .filter(|p| *p > 0)
            .ok_or_else(mismatch)?;
        let reference = fields.nth(1).filter(|r| !r.is_empty()).ok_or_else(mismatch)?;
        let info = fields.nth(3).ok_or_else(mismatch)?;
        let mut end = pos.saturating_add(reference.len() as u32 - 1);
        for raw in info.split(';').filter_map(|f| f.strip_prefix("END=")) {
            end = end.max(raw.parse::<u32>().map_err(|_| mismatch())?);
        }
        let first = sites.partition_point(|m| m.pos < pos);
        let last = sites.partition_point(|m| m.pos <= end);
        // Bound work for pathological sets of densely overlapping structural records.
        overlaps += last - first;
        if overlaps > 1_000_000 {
            return Err(crate::genome::window::dense());
        }
        for result in &mut rows[first..last] {
            *result = match *result {
                Err("missing") if pos == end => Ok(row),
                Err("missing") => Err("mismatch"),
                _ => Err("duplicate"),
            };
        }
    }
    let mut lines = std::str::from_utf8(fa).map_err(|_| mismatch())?.lines();
    for (site, row) in sites.iter().zip(rows) {
        let pos = site.pos;
        if lines.next() != Some(format!(">{chr}:{pos}-{pos}").as_str()) {
            return Err(mismatch());
        }
        let base = lines.next().filter(|b| b.len() == 1).ok_or_else(mismatch)?.as_bytes()[0].to_ascii_uppercase();
        let result = if base != site.effect && base != site.other {
            Err("mismatch")
        } else {
            row.and_then(|r| dosage(*site, chr, base, r))
        };
        score.add(site.beta, result);
    }
    if lines.next().is_some() {
        return Err(mismatch());
    }
    Ok(())
}

// Only public positions are placed in the temporary target lists. Calls remain
// in memory. Restrict indexed reads to the batch's genomic span; a million
// one-base indexed seeks are prohibitively slow on network storage.
fn targets(dir: &Path, chr: &str, sites: &[Marker]) -> AppResult<(tempfile::NamedTempFile, tempfile::NamedTempFile)> {
    let regions = tempfile::Builder::new().suffix(".regions").tempfile_in(dir)?;
    let targets = tempfile::Builder::new().suffix(".tsv").tempfile_in(dir)?;
    let mut fa = BufWriter::new(regions.as_file());
    let mut vcf = BufWriter::new(targets.as_file());
    for site in sites {
        let p = site.pos;
        writeln!(fa, "{chr}:{p}-{p}")?;
        writeln!(vcf, "{chr}\t{p}\t{p}")?;
    }
    fa.flush()?;
    vcf.flush()?;
    drop((fa, vcf));
    Ok((regions, targets))
}

fn command(engine: &Path, path: &Path, chr: &str, sites: &[Marker], tsv: &Path) -> ToolCommand {
    if sites.len() < 256 {
        // For sparse panels use indexed seeks rather than scanning an entire chromosome.
        return ToolCommand::new(engine)
            .args(["view", "-H", "--regions-overlap", "1", "-R"])
            .arg(tsv)
            .arg(path);
    }
    let region = format!("{chr}:{}-{}", sites[0].pos, sites[sites.len() - 1].pos);
    ToolCommand::new(engine)
        .args([
            "view",
            "-H",
            "--regions-overlap",
            "1",
            "--targets-overlap",
            "1",
            "-r",
            &region,
            "-T",
        ])
        .arg(tsv)
        .arg(path)
}
pub(in crate::genome) async fn inspect(app: &App, src: &Source, model: &str, path: PathBuf) -> AppResult<Value> {
    let m = panel(model)?;
    if src.assembly != Some(m.assembly) {
        return Err(mismatch());
    }
    let markers = tokio::task::spawn_blocking(move || load(&path, m))
        .await
        .map_err(|_| invalid())??;
    let mut score = Score::default();
    let tools = app.tools().await?;
    for group in markers.chunk_by(|a, b| a.chr == b.chr) {
        let Some(chr) = chromosome(&src.sequences, m.assembly, &group[0].chr.to_string()) else {
            for site in group {
                score.add(site.beta, Err("contig"));
            }
            continue;
        };
        for sites in group.chunks(12_000) {
            let (regions, tsv) = targets(&app.cfg.private_dir(), chr, sites)?;
            let sam = tools.sam().args(["faidx", "-r"]).arg(regions.path()).arg(&src.fasta);
            let bc = command(&src.engine, &src.path, chr, sites, tsv.path());
            let (fa, vcf) = tokio::try_join!(capture(app, sam), capture(app, bc))?;
            score_chunk(&mut score, sites, chr, &fa, &vcf)?;
        }
    }
    score.finish(m)
}
