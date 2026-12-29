// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Viper-Boss and GenomeDock contributors

//! Fixed command templates for Samtools / HTSlib tools, plus parsers for
//! their text output. Templates are pinned to the Samtools 1.2x CLI.
//!
//! Every template that may decode CRAM sets `REF_PATH`/`REF_CACHE` to a
//! local directory so HTSlib never silently downloads reference sequences
//! from the Internet (privacy + reproducibility): decoding either uses the
//! verified FASTA passed with `-T/--reference` or fails.

use crate::runner::ToolCommand;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Paths of the engines used by the templates.
#[derive(Debug, Clone)]
pub struct Tools {
    pub samtools: PathBuf,
    pub bgzip: Option<PathBuf>,
    pub tabix: Option<PathBuf>,
    /// Local, offline reference cache directory (REF_PATH/REF_CACHE).
    pub ref_cache: PathBuf,
}

fn threads_arg(threads: u32) -> String {
    // `-@` is the number of *additional* threads.
    threads.saturating_sub(1).to_string()
}

impl Tools {
    pub fn sam(&self) -> ToolCommand {
        let cache = self.ref_cache.join("%2s").join("%2s").join("%s");
        let cache = cache.to_string_lossy().to_string();
        ToolCommand::new(&self.samtools)
            .env("REF_PATH", &cache)
            .env("REF_CACHE", &cache)
    }

    pub fn view_header(&self, input: &Path) -> ToolCommand {
        self.sam().args(["view", "-H", "--no-PG"]).arg(input)
    }

    pub fn quickcheck(&self, input: &Path) -> ToolCommand {
        self.sam().args(["quickcheck", "-v"]).arg(input)
    }

    pub fn faidx(&self, fasta: &Path) -> ToolCommand {
        self.sam().arg("faidx").arg(fasta)
    }

    /// Build FASTA index (and optional `.gzi` for BGZF-compressed FASTA) at
    /// explicit output paths so callers can stage through `.part` files.
    pub fn faidx_to(&self, fasta: &Path, fai_out: &Path, gzi_out: Option<&Path>) -> ToolCommand {
        let mut c = self.sam().args(["faidx", "--fai-idx"]).arg(fai_out);
        if let Some(gzi) = gzi_out {
            c = c.arg("--gzi-idx").arg(gzi);
        }
        c.arg(fasta)
    }

    /// BAM/CRAM index. `csi` for contigs longer than 2^29 (BAI limit).
    /// `output` lets the index be written under a temporary name first.
    pub fn index(&self, input: &Path, output: &Path, csi: bool, threads: u32) -> ToolCommand {
        let mut c = self.sam().arg("index");
        if csi {
            c = c.arg("-c");
        }
        c.args(["-@", &threads_arg(threads), "-o"]).arg(output).arg(input)
    }

    /// CRAM → BAM using a verified external reference.
    ///
    /// Conversions use `--no-PG`: the @PG line would otherwise record the full
    /// command, including local directory names, inside the output file.
    pub fn cram_to_bam(&self, input: &Path, reference: &Path, output: &Path, threads: u32) -> ToolCommand {
        self.sam()
            .args(["view", "--no-PG", "-@", &threads_arg(threads), "-b", "-T"])
            .arg(reference)
            .arg("-o")
            .arg(output)
            .arg(input)
    }

    /// BAM/SAM → CRAM (reference identified by M5 only, not the sequence).
    ///
    /// The encoder always writes the absolute FASTA path to @SQ UR. `header` is
    /// a file made by [`cram_header`] that replaces it on the fly, so no copy
    /// with the path ever reaches the disk.
    pub fn to_cram(
        &self,
        input: &Path,
        reference: &Path,
        header: &Path,
        output: &Path,
        threads: u32,
    ) -> Vec<ToolCommand> {
        let encode = self
            .sam()
            .args(["view", "--no-PG", "-@", &threads_arg(threads), "-C", "-T"])
            .arg(reference)
            .args(["-o", "-"])
            .arg(input);
        let clean = self
            .sam()
            .args(["reheader", "-P"])
            .arg(header)
            .arg("-")
            .stdout_to(output);
        vec![encode, clean]
    }

    pub fn to_sam(&self, input: &Path, reference: Option<&Path>, output: &Path, threads: u32) -> ToolCommand {
        let mut c = self.sam().args(["view", "--no-PG", "-@", &threads_arg(threads), "-h"]);
        if let Some(r) = reference {
            c = c.arg("-T").arg(r);
        }
        c.arg("-o").arg(output).arg(input)
    }

    pub fn sam_to_bam(&self, input: &Path, output: &Path, threads: u32) -> ToolCommand {
        self.sam()
            .args(["view", "--no-PG", "-@", &threads_arg(threads), "-b", "-o"])
            .arg(output)
            .arg(input)
    }

    /// `samtools collate -u -O in | samtools fastq -1 R1 -2 R2 -0 other -s singleton -`
    ///
    /// Collating groups mates together, so coordinate sorted input is split
    /// into pairs correctly. Output files ending in `.gz` are compressed.
    pub fn to_fastq(
        &self,
        input: &Path,
        reference: Option<&Path>,
        out: &FastqOutputs,
        tmp_prefix: &Path,
        threads: u32,
    ) -> Vec<ToolCommand> {
        let mut collate = self.sam().args(["collate", "-@", &threads_arg(threads), "-u", "-O"]);
        if let Some(r) = reference {
            collate = collate.arg("--reference").arg(r);
        }
        let collate = collate.arg(input).arg(tmp_prefix);
        let fastq = self
            .sam()
            .args(["fastq", "-@", &threads_arg(threads), "-1"])
            .arg(&out.r1)
            .arg("-2")
            .arg(&out.r2)
            .arg("-0")
            .arg(&out.other)
            .arg("-s")
            .arg(&out.singleton)
            .arg("-");
        vec![collate, fastq]
    }

    pub fn flagstat(&self, input: &Path, reference: Option<&Path>, threads: u32) -> Vec<ToolCommand> {
        // flagstat has no --reference switch. Decode CRAM explicitly in a
        // checked pipeline, so the reference stays a separate, redacted arg.
        let stat = self.sam().args(["flagstat", "-O", "json"]);
        if let Some(r) = reference {
            let decode = self
                .sam()
                .args([
                    "view",
                    "--no-PG",
                    "-u",
                    "-@",
                    &threads_arg(threads.saturating_sub(1)),
                    "-T",
                ])
                .arg(r)
                .arg(input);
            vec![decode, stat.arg("-")]
        } else {
            vec![stat.args(["-@", &threads_arg(threads)]).arg(input)]
        }
    }

    /// Skips the same reads as `samtools coverage`, so the depth distribution
    /// and the mean depth describe the same data. Totals including duplicates
    /// come from flagstat.
    pub fn stats(&self, input: &Path, reference: Option<&Path>, threads: u32) -> ToolCommand {
        let mut c = self
            .sam()
            .args(["stats", "-@", &threads_arg(threads), "-F", STATS_FILTER]);
        if let Some(r) = reference {
            c = c.arg("--reference").arg(r);
        }
        c.arg(input)
    }

    pub fn coverage(&self, input: &Path, reference: Option<&Path>) -> ToolCommand {
        let mut c = self.sam().arg("coverage");
        if let Some(r) = reference {
            c = c.arg("--reference").arg(r);
        }
        c.arg(input)
    }

    /// Re-compress a VCF (plain or ordinary gzip) into BGZF: `bgzip -dc | bgzip -c > out`.
    pub fn vcf_to_bgzf(&self, input: &Path, gz_input: bool, output: &Path, threads: u32) -> Option<Vec<ToolCommand>> {
        let bgzip = self.bgzip.as_ref()?;
        let t = threads.max(1).to_string();
        let compress = ToolCommand::new(bgzip).args(["-@", &t, "-c"]).stdout_to(output);
        if gz_input {
            Some(vec![ToolCommand::new(bgzip).args(["-d", "-c"]).arg(input), compress])
        } else {
            Some(vec![compress.arg(input)])
        }
    }

    pub fn tabix_vcf(&self, input: &Path) -> Option<ToolCommand> {
        Some(
            ToolCommand::new(self.tabix.as_ref()?)
                .args(["-p", "vcf", "-f"])
                .arg(input),
        )
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FastqOutputs {
    pub r1: PathBuf,
    pub r2: PathBuf,
    pub other: PathBuf,
    pub singleton: PathBuf,
}

impl FastqOutputs {
    pub fn all(&self) -> [&PathBuf; 4] {
        [&self.r1, &self.r2, &self.other, &self.singleton]
    }
}

/// Secondary, QC-failed and duplicate reads. Unmapped reads have no depth.
pub const STATS_FILTER: &str = "0x700";

/// Header for a new CRAM: the source header with the verified M5 of every
/// sequence and without any @SQ UR. `None` if a sequence is not in the
/// reference or has another M5.
pub fn cram_header<'a>(source: &str, md5: impl Fn(&str) -> Option<&'a str>) -> Option<String> {
    let mut out = String::with_capacity(source.len());
    for line in source.lines() {
        if !line.starts_with("@SQ\t") {
            out.push_str(line);
            out.push('\n');
            continue;
        }
        let expected = md5(line.split('\t').find_map(|f| f.strip_prefix("SN:"))?)?;
        let mut found = false;
        for (i, field) in line.split('\t').enumerate() {
            if field.starts_with("UR:") {
                continue;
            }
            if let Some(value) = field.strip_prefix("M5:") {
                if !value.eq_ignore_ascii_case(expected) {
                    return None;
                }
                found = true;
            }
            if i > 0 {
                out.push('\t');
            }
            out.push_str(field);
        }
        if !found {
            out.push_str("\tM5:");
            out.push_str(expected);
        }
        out.push('\n');
    }
    Some(out)
}

/// Parsed `samtools stats` summary numbers (`SN` section). Counters that are
/// always zero because of [`STATS_FILTER`] are left out: a zero there would
/// read as "no duplicates". The raw total is left out as well. With a filter
/// it also counts secondary alignments, so it is not a number of reads.
pub fn parse_stats_sn(text: &str) -> BTreeMap<String, f64> {
    text.lines()
        .filter_map(|l| l.strip_prefix("SN\t"))
        .filter_map(|l| {
            let mut it = l.split('\t');
            let key = it.next()?.trim_end_matches(':').trim().to_string();
            if matches!(
                key.as_str(),
                "raw total sequences"
                    | "filtered sequences"
                    | "reads duplicated"
                    | "bases duplicated"
                    | "reads QC failed"
                    | "non-primary alignments"
            ) {
                return None;
            }
            let val = it.next()?.trim().parse::<f64>().ok()?;
            Some((key, val))
        })
        .collect()
}

/// samtools stats -c 1,1000,1 (default). Only report observed COV
/// positions. Never infer uncovered bases by subtracting a different scope.
pub fn depth_bins(text: &str) -> Option<[u64; 6]> {
    let mut bins = [0u64; 6];
    let mut seen = false;
    for line in text.lines().filter_map(|s| s.strip_prefix("COV\t")) {
        let mut cols = line.split('\t');
        let label = cols.next()?;
        let depth: u64 = cols.next()?.parse().ok()?;
        let bases: u64 = cols.next()?.parse().ok()?;
        let index = match depth {
            _ if label.starts_with('>') => 5,
            0 => continue,
            1..=4 => 0,
            5..=9 => 1,
            10..=19 => 2,
            20..=29 => 3,
            30..=49 => 4,
            _ => 5,
        };
        bins[index] = bins[index].checked_add(bases)?;
        seen = true;
    }
    seen.then_some(bins)
}

#[test]
fn observed_depth_bins() {
    assert_eq!(
        depth_bins("COV\t[1-1]\t1\t9\nCOV\t[30-30]\t30\t2\nCOV\t>1000\t1001\t1"),
        Some([9, 0, 0, 0, 2, 1])
    );
    assert!(depth_bins("COV\t[1-1]\t1").is_none());
    assert!(depth_bins("SN\tx").is_none());
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct CoverageRow {
    pub name: String,
    pub end: u64,
    pub num_reads: u64,
    pub cov_bases: u64,
    pub coverage_pct: f64,
    pub mean_depth: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct CoverageSummary {
    /// Length-weighted mean depth over the primary chromosomes (1-22, X, Y)
    /// when present, otherwise over all sequences.
    pub mean_depth: f64,
    pub scope: String,
    pub total_length: u64,
    pub rows: Vec<CoverageRow>,
}

fn is_primary(name: &str) -> bool {
    let n = name.strip_prefix("chr").unwrap_or(name);
    matches!(n, "X" | "Y") || n.parse::<u32>().is_ok_and(|v| (1..=22).contains(&v))
}

/// Parse `samtools coverage` TSV output.
pub fn parse_coverage(text: &str) -> Option<CoverageSummary> {
    let rows: Vec<CoverageRow> = text
        .lines()
        .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
        .filter_map(|l| {
            let c: Vec<&str> = l.split('\t').collect();
            if c.len() < 7 {
                return None;
            }
            Some(CoverageRow {
                name: c[0].to_string(),
                end: c[2].parse().ok()?,
                num_reads: c[3].parse().ok()?,
                cov_bases: c[4].parse().ok()?,
                coverage_pct: c[5].parse().ok()?,
                mean_depth: c[6].parse().ok()?,
            })
        })
        .collect();
    let mut names = std::collections::HashSet::new();
    if rows.is_empty()
        || rows.len()
            != text
                .lines()
                .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
                .count()
        || rows.iter().any(|row| {
            !names.insert(&row.name)
                || row.end == 0
                || row.cov_bases > row.end
                || !row.mean_depth.is_finite()
                || row.mean_depth < 0.0
                || !(0.0..=100.0).contains(&row.coverage_pct)
        })
    {
        return None;
    }
    let primary: Vec<&CoverageRow> = rows.iter().filter(|r| is_primary(&r.name)).collect();
    let (scope, set): (&str, Vec<&CoverageRow>) = if primary.is_empty() {
        ("all", rows.iter().collect())
    } else {
        ("primary_chromosomes", primary)
    };
    let total = set.iter().try_fold(0u64, |n, r| n.checked_add(r.end))?;
    let weighted: f64 = set.iter().map(|r| r.mean_depth * r.end as f64).sum();
    Some(CoverageSummary {
        mean_depth: if total > 0 { weighted / total as f64 } else { 0.0 },
        scope: scope.into(),
        total_length: total,
        rows,
    })
}

/// Whether BAI can index these sequences (max length 2^29 - 1).
pub fn needs_csi(max_seq_len: u64) -> bool {
    max_seq_len >= (1 << 29)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tools() -> Tools {
        Tools {
            samtools: "/e/samtools".into(),
            bgzip: Some("/e/bgzip".into()),
            tabix: None,
            ref_cache: "/app/refcache".into(),
        }
    }

    #[test]
    fn cram_to_bam_template() {
        let c = tools().cram_to_bam(
            Path::new("/d/s.cram"),
            Path::new("/r/g.fa"),
            Path::new("/o/.s.bam.part"),
            4,
        );
        let args: Vec<String> = c.args.iter().map(|a| a.to_string_lossy().to_string()).collect();
        assert_eq!(
            args,
            [
                "view",
                "--no-PG",
                "-@",
                "3",
                "-b",
                "-T",
                "/r/g.fa",
                "-o",
                "/o/.s.bam.part",
                "/d/s.cram"
            ]
        );
        // offline reference resolution
        assert!(c
            .envs
            .iter()
            .any(|(k, v)| k == "REF_PATH" && v.to_string_lossy().starts_with("/app/refcache")));
    }

    #[test]
    fn cram_header_drops_paths_and_fails_closed() {
        let source =
            "@HD\tVN:1.6\n@SQ\tSN:1\tLN:9\tUR:/home/private/g.fa\tAS:x\n@SQ\tSN:2\tLN:9\tM5:BB\n@CO\tUR:kept\n";
        let md5 = |name: &str| match name {
            "1" => Some("aa"),
            "2" => Some("bb"),
            _ => None,
        };
        assert_eq!(
            cram_header(source, md5).unwrap(),
            "@HD\tVN:1.6\n@SQ\tSN:1\tLN:9\tAS:x\tM5:aa\n@SQ\tSN:2\tLN:9\tM5:BB\n@CO\tUR:kept\n"
        );
        assert!(cram_header("@SQ\tSN:3\tLN:9\n", md5).is_none());
        assert!(cram_header("@SQ\tSN:2\tLN:9\tM5:cc\n", md5).is_none());
    }

    #[test]
    fn stats_skip_the_reads_coverage_skips() {
        let c = tools().stats(Path::new("/d/s.bam"), None, 1);
        assert!(c.args.windows(2).any(|w| w[0] == "-F" && w[1] == STATS_FILTER));
        let sn = parse_stats_sn("SN\traw total sequences:\t12\nSN\treads mapped:\t9\nSN\treads duplicated:\t0\n");
        assert_eq!(sn.keys().collect::<Vec<_>>(), ["reads mapped"]);
    }

    #[test]
    fn fastq_pipeline_template() {
        let out = FastqOutputs {
            r1: "/o/R1.fastq.gz".into(),
            r2: "/o/R2.fastq.gz".into(),
            other: "/o/other.fastq.gz".into(),
            singleton: "/o/single.fastq.gz".into(),
        };
        let p = tools().to_fastq(Path::new("/d/s.bam"), None, &out, Path::new("/o/tmp"), 1);
        assert_eq!(p.len(), 2);
        assert_eq!(p[0].args[0], "collate");
        assert_eq!(p[1].args.last().unwrap(), "-");
        assert!(tools().tabix_vcf(Path::new("/x.vcf.gz")).is_none());
    }

    #[test]
    fn parses_stats_and_coverage() {
        let sn = parse_stats_sn("CHK\tx\nSN\tsequences:\t1000\t# c\nSN\treads mapped:\t990\n");
        assert_eq!(sn["sequences"], 1000.0);
        assert_eq!(sn["reads mapped"], 990.0);

        let cov = "#rname\tstartpos\tendpos\tnumreads\tcovbases\tcoverage\tmeandepth\tmeanbaseq\tmeanmapq\n\
chr1\t1\t100\t10\t90\t90\t30\t35\t60\n\
chr2\t1\t300\t10\t90\t90\t10\t35\t60\n\
chrUn_x\t1\t1000\t0\t0\t0\t0\t0\t0\n";
        let s = parse_coverage(cov).unwrap();
        assert_eq!(s.scope, "primary_chromosomes");
        assert!((s.mean_depth - 15.0).abs() < 1e-9);
        assert!(parse_coverage("#header only\n").is_none());
    }

    #[test]
    fn csi_threshold() {
        assert!(!needs_csi(248_956_422));
        assert!(needs_csi(1 << 29));
    }
}
