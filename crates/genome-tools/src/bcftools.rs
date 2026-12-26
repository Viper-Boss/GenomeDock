// SPDX-License-Identifier: AGPL-3.0-only
//! Fixed, local-only BCFtools templates. User input never becomes a shell command
//! or an unrestricted BCFtools expression (expressions can read external files).

use crate::ToolCommand;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum VariantType {
    #[default]
    All,
    Snps,
    Indels,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct VcfOptions {
    pub region: String,
    pub variant_id: String,
    pub variant_type: VariantType,
    pub pass_only: bool,
    pub min_qual: Option<f64>,
}

impl VcfOptions {
    pub fn validate(&self) -> Result<(), &'static str> {
        let region = self.region.trim();
        if region.len() > 160 || self.variant_id.len() > 200 {
            return Err("query is too long");
        }
        if !region.is_empty() {
            let (contig, range) = region.split_once(':').map_or((region, None), |(c, r)| (c, Some(r)));
            if contig.is_empty() || !contig.bytes().all(|c| c.is_ascii_alphanumeric() || b"_.-".contains(&c)) {
                return Err("invalid chromosome name");
            }
            if let Some(range) = range {
                let (start, end) = range.split_once('-').unwrap_or((range, range));
                let start = start.parse::<u64>().ok().filter(|v| *v > 0);
                let end = end.parse::<u64>().ok().filter(|v| *v > 0);
                if !matches!((start, end), (Some(s), Some(e)) if s <= e) {
                    return Err("use chromosome:start-end with positive, ordered coordinates");
                }
            }
        }
        if !self
            .variant_id
            .trim()
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"_.:-".contains(&c))
        {
            return Err("invalid variant ID");
        }
        if self
            .min_qual
            .is_some_and(|q| !q.is_finite() || !(0.0..=1e9).contains(&q))
        {
            return Err("invalid minimum QUAL");
        }
        Ok(())
    }

    fn apply(&self, mut cmd: ToolCommand, indexed: bool) -> ToolCommand {
        if !self.region.trim().is_empty() {
            // Use indexed random-access (--regions) when a .tbi/.csi index is
            // present; fall back to streaming --targets for unindexed/plain VCFs.
            let flag = if indexed { "--regions" } else { "--targets" };
            cmd = cmd.args([flag, self.region.trim()]);
        }
        let mut expressions = Vec::new();
        if !self.variant_id.trim().is_empty() {
            expressions.push(format!("ID=\"{}\"", self.variant_id.trim()));
        }
        if let Some(q) = self.min_qual {
            expressions.push(format!("QUAL>={q}"));
        }
        match self.variant_type {
            VariantType::Snps => expressions.push("TYPE=\"snp\"".into()),
            VariantType::Indels => expressions.push("TYPE=\"indel\"".into()),
            VariantType::All => {}
        }
        if self.pass_only {
            expressions.push("FILTER=\"PASS\"".into());
        }
        if !expressions.is_empty() {
            cmd = cmd.args(["--include", &expressions.join(" && ")]);
        }
        cmd
    }

    pub fn query(&self, engine: &Path, input: &Path, indexed: bool) -> ToolCommand {
        self.apply(
            ToolCommand::new(engine).args([
                "query",
                "--allow-undef-tags",
                "--format",
                "%CHROM\t%POS\t%ID\t%REF\t%ALT\t%QUAL\t%FILTER\t%INFO/DP\n",
            ]),
            indexed,
        )
        .arg(input)
    }

    pub fn filter(&self, engine: &Path, input: &Path, output: &Path, threads: u32, indexed: bool) -> ToolCommand {
        self.apply(
            ToolCommand::new(engine).args([
                "view",
                "--no-version",
                "--output-type",
                "z",
                "--threads",
                &threads.saturating_sub(1).to_string(),
            ]),
            indexed,
        )
        .arg(input)
        .stdout_to(output)
    }
}

pub fn view_header(engine: &Path, input: &Path) -> ToolCommand {
    ToolCommand::new(engine)
        .args(["view", "--header-only", "--no-version"])
        .arg(input)
}

pub fn stats(engine: &Path, input: &Path) -> ToolCommand {
    ToolCommand::new(engine).args(["stats", "-s", "-"]).arg(input)
}

pub fn index(engine: &Path, input: &Path, output: &Path) -> ToolCommand {
    ToolCommand::new(engine)
        .args(["index", "--csi", "--output"])
        .arg(output)
        .arg(input)
}

pub fn index_tbi(engine: &Path, input: &Path, output: &Path) -> ToolCommand {
    ToolCommand::new(engine)
        .args(["index", "--tbi", "--output"])
        .arg(output)
        .arg(input)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VcfSummary {
    pub counts: BTreeMap<String, u64>,
    pub transitions: Option<u64>,
    pub transversions: Option<u64>,
    pub ti_tv: Option<f64>,
    pub missing_fraction: Option<f64>,
}

pub fn parse_stats(text: &str) -> Option<VcfSummary> {
    let mut result = VcfSummary {
        counts: BTreeMap::new(),
        transitions: None,
        transversions: None,
        ti_tv: None,
        missing_fraction: None,
    };
    let mut missing = 0u64;
    let mut rows = 0u64;
    let mut column = None;
    for line in text.lines() {
        let cols: Vec<_> = line.split('\t').collect();
        if line.starts_with("# PSC") {
            column = cols.iter().position(|s| s.ends_with("nMissing"));
        } else if line.starts_with("PSC\t0\t") {
            if let Some(n) = column.and_then(|i| cols.get(i)).and_then(|n| n.parse::<u64>().ok()) {
                missing = missing.checked_add(n)?;
                rows += 1;
            }
        }
        if cols.first() == Some(&"SN") && cols.get(1) == Some(&"0") && cols.len() >= 4 {
            if let Ok(n) = cols[3].parse() {
                result.counts.insert(cols[2].trim_end_matches(':').to_string(), n);
            }
        } else if cols.first() == Some(&"TSTV") && cols.get(1) == Some(&"0") && cols.len() >= 5 {
            result.transitions = cols[2].parse().ok();
            result.transversions = cols[3].parse().ok();
            result.ti_tv = cols[4].parse::<f64>().ok().filter(|v| v.is_finite());
        }
    }
    let records = *result.counts.get("number of records")?;
    if rows > 0 && result.counts.get("number of samples") == Some(&rows) && records > 0 {
        let calls = records.checked_mul(rows)?;
        if missing <= calls {
            result.missing_fraction = Some(missing as f64 / calls as f64);
        }
    }
    Some(result)
}

#[derive(Debug, Serialize)]
pub struct VcfRow {
    pub chromosome: String,
    pub position: u64,
    pub id: String,
    pub reference: String,
    pub alternate: String,
    pub qual: Option<f64>,
    pub filter: String,
    /// Site-level INFO/DP, not per-sample FORMAT/DP.
    pub info_depth: Option<u64>,
}

pub fn parse_row(line: &str) -> Option<VcfRow> {
    let cols: Vec<_> = line.split('\t').collect();
    if cols.len() != 8 {
        return None;
    }
    Some(VcfRow {
        chromosome: cols[0].into(),
        position: cols[1].parse().ok()?,
        id: cols[2].into(),
        reference: cols[3].into(),
        alternate: cols[4].into(),
        qual: cols[5].parse::<f64>().ok().filter(|v| v.is_finite()),
        filter: cols[6].into(),
        info_depth: cols[7].parse().ok(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_expression_and_file_injection() {
        for id in ["rs1\" || QUAL>0", "@/private/file", "rs1\nrs2"] {
            assert!(VcfOptions {
                variant_id: id.into(),
                ..Default::default()
            }
            .validate()
            .is_err());
        }
        for region in ["chr1:0-10", "chr1:20-10", "../secret", "chr1:1-2,chr2"] {
            assert!(VcfOptions {
                region: region.into(),
                ..Default::default()
            }
            .validate()
            .is_err());
        }
        assert!(VcfOptions {
            region: "chr1:10-20".into(),
            variant_id: "rs123".into(),
            min_qual: Some(30.0),
            ..Default::default()
        }
        .validate()
        .is_ok());
    }

    #[test]
    fn uses_regions_when_indexed_and_targets_otherwise() {
        let opts = VcfOptions {
            region: "chr1:10-20".into(),
            ..Default::default()
        };
        let q_idx = opts.query(Path::new("bcftools"), Path::new("a.vcf.gz"), true);
        assert!(q_idx.args.iter().any(|a| a == "--regions"));
        assert!(!q_idx.args.iter().any(|a| a == "--targets"));

        let q_plain = opts.query(Path::new("bcftools"), Path::new("a.vcf"), false);
        assert!(q_plain.args.iter().any(|a| a == "--targets"));
        assert!(!q_plain.args.iter().any(|a| a == "--regions"));

        let f_idx = opts.filter(
            Path::new("bcftools"),
            Path::new("a.vcf.gz"),
            Path::new("out.vcf.gz"),
            2,
            true,
        );
        assert!(f_idx.args.iter().any(|a| a == "--regions"));

        let tbi = index_tbi(Path::new("bcftools"), Path::new("a.vcf.gz"), Path::new(".part.tbi"));
        assert!(tbi.args.iter().any(|a| a == "--tbi"));
        assert!(tbi.args.iter().any(|a| a == "--output"));

        let hdr = view_header(Path::new("bcftools"), Path::new("a.vcf.gz"));
        assert!(hdr.args.iter().any(|a| a == "--header-only"));
    }

    #[test]
    fn parses_missing_fields_and_stats() {
        let row = parse_row("chr1\t10\t.\tA\tG\t.\tPASS\t.").unwrap();
        assert_eq!(row.qual, None);
        assert_eq!(row.info_depth, None);
        let stats =
            parse_stats("SN\t0\tnumber of records:\t3\nSN\t0\tnumber of SNPs:\t2\nTSTV\t0\t2\t1\t2.00\t2\t1\t2.00\n")
                .unwrap();
        assert_eq!(stats.counts["number of records"], 3);
        assert_eq!(stats.ti_tv, Some(2.0));
        assert!(stats.missing_fraction.is_none());
        let synthetic = parse_stats("SN\t0\tnumber of records:\t4\nSN\t0\tnumber of samples:\t1\n# PSC\t[2]id\t[3]sample\t[4]nMissing\nPSC\t0\ttest\t1\n").unwrap();
        assert_eq!(synthetic.missing_fraction, Some(0.25));
        assert!(parse_stats("invalid output").is_none());
    }
}
