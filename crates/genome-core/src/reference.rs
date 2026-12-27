// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Viper-Boss and GenomeDock contributors

//! Matching of an alignment file's `@SQ` lines against a local reference.
//!
//! The rule is *fail closed*: a reference is only "exact" when every
//! sequence the file declares is present with identical content (by M5) —
//! names like "GRCh37" or "hg19" are never enough on their own.

use crate::fasta::ContigDigest;
use crate::header::SequenceLine;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MatchStatus {
    /// Every declared sequence is present with identical content.
    Exact,
    /// No conflicts, but some declared sequences are absent from the reference.
    Partial,
    /// At least one sequence has the same name but different content/length.
    Mismatch,
    /// The file declares no sequences.
    Unknown,
}

impl MatchStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            MatchStatus::Exact => "exact",
            MatchStatus::Partial => "partial",
            MatchStatus::Mismatch => "mismatch",
            MatchStatus::Unknown => "unknown",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ContigMatchKind {
    /// Same MD5 (content identical; name may differ, e.g. `chr1` vs `1`).
    Md5,
    /// File has no M5; name (or chr alias) and length agree.
    NameLength,
    Missing,
    Conflict,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ContigMatchRow {
    pub name: String,
    pub length: u64,
    pub md5: Option<String>,
    pub reference_name: Option<String>,
    pub reference_length: Option<u64>,
    pub reference_md5: Option<String>,
    pub kind: ContigMatchKind,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MatchReport {
    pub status: MatchStatus,
    /// True when every matched row was verified by MD5 (not just name/length).
    pub md5_verified: bool,
    pub total: usize,
    pub matched_md5: usize,
    pub matched_name_length: usize,
    pub missing: usize,
    pub conflicts: usize,
    pub rows: Vec<ContigMatchRow>,
}

impl MatchReport {
    /// Safe to decode a CRAM with this reference.
    pub fn allows_cram_decode(&self) -> bool {
        self.status == MatchStatus::Exact && self.md5_verified
    }

    /// Safe to encode a BAM/SAM into CRAM against this reference. BAM files
    /// often lack M5, so name+length is accepted (samtools then computes and
    /// embeds M5 from the reference itself).
    pub fn allows_cram_encode(&self) -> bool {
        self.status == MatchStatus::Exact
    }
}

/// `chr1` <-> `1`, `chrM` <-> `MT`.
pub fn alias_name(name: &str) -> Option<String> {
    match name {
        "chrM" => return Some("MT".into()),
        "MT" => return Some("chrM".into()),
        _ => {}
    }
    if let Some(rest) = name.strip_prefix("chr") {
        Some(rest.to_string())
    } else if name.chars().next().is_some_and(|c| c.is_ascii_digit()) || matches!(name, "X" | "Y") {
        Some(format!("chr{name}"))
    } else {
        None
    }
}

pub fn match_contigs(file: &[SequenceLine], reference: &[ContigDigest]) -> MatchReport {
    let by_md5: HashMap<&str, &ContigDigest> = reference.iter().map(|c| (c.md5.as_str(), c)).collect();
    let by_name: HashMap<&str, &ContigDigest> = reference.iter().map(|c| (c.name.as_str(), c)).collect();
    let find_name = |n: &str| {
        by_name
            .get(n)
            .copied()
            .or_else(|| alias_name(n).and_then(|a| by_name.get(a.as_str()).copied()))
    };

    let mut rows = Vec::with_capacity(file.len());
    for sq in file {
        let (kind, r) = match &sq.md5 {
            // Several contigs may have identical sequence. Prefer an exact
            // named match before falling back to digest-only aliases.
            Some(m5) => match by_name
                .get(sq.name.as_str())
                .filter(|r| r.length == sq.length && r.md5 == *m5)
                .or_else(|| by_md5.get(m5.as_str()))
            {
                Some(r) if r.length == sq.length || sq.length == 0 => (ContigMatchKind::Md5, Some(*r)),
                Some(r) => (ContigMatchKind::Conflict, Some(*r)),
                None => match find_name(&sq.name) {
                    Some(r) => (ContigMatchKind::Conflict, Some(r)),
                    None => (ContigMatchKind::Missing, None),
                },
            },
            None => match find_name(&sq.name) {
                Some(r) if r.length == sq.length => (ContigMatchKind::NameLength, Some(r)),
                Some(r) => (ContigMatchKind::Conflict, Some(r)),
                None => (ContigMatchKind::Missing, None),
            },
        };
        rows.push(ContigMatchRow {
            name: sq.name.clone(),
            length: sq.length,
            md5: sq.md5.clone(),
            reference_name: r.map(|r| r.name.clone()),
            reference_length: r.map(|r| r.length),
            reference_md5: r.map(|r| r.md5.clone()),
            kind,
        });
    }

    let count = |k: ContigMatchKind| rows.iter().filter(|r| r.kind == k).count();
    let matched_md5 = count(ContigMatchKind::Md5);
    let matched_name_length = count(ContigMatchKind::NameLength);
    let missing = count(ContigMatchKind::Missing);
    let conflicts = count(ContigMatchKind::Conflict);
    let status = if rows.is_empty() {
        MatchStatus::Unknown
    } else if conflicts > 0 {
        MatchStatus::Mismatch
    } else if missing > 0 {
        MatchStatus::Partial
    } else {
        MatchStatus::Exact
    };
    MatchReport {
        status,
        md5_verified: matched_md5 == rows.len() && matched_md5 > 0,
        total: rows.len(),
        matched_md5,
        matched_name_length,
        missing,
        conflicts,
        rows,
    }
}

/// Human readable guess of the assembly family from `@SQ` names/lengths.
/// This is only a *candidate* hint and is never shown as verified.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct BuildGuess {
    /// "GRCh38", "GRCh37", "T2T-CHM13" or "unknown"
    pub build: String,
    /// "ucsc" (chr1) or "ensembl" (1)
    pub naming: Option<String>,
    /// Extra components found: "hs37d5", "decoy", "alt", "hla", "ebv"
    pub components: Vec<String>,
}

pub fn guess_build(seqs: &[SequenceLine]) -> BuildGuess {
    let chr1 = seqs.iter().find(|s| s.name == "chr1" || s.name == "1");
    let build = match chr1.map(|s| s.length) {
        Some(248_956_422) => "GRCh38",
        Some(249_250_621) => "GRCh37",
        Some(248_387_328) => "T2T-CHM13",
        _ => "unknown",
    };
    let naming = chr1.map(|s| if s.name.starts_with("chr") { "ucsc" } else { "ensembl" }.to_string());
    let mut components = Vec::new();
    let any = |f: &dyn Fn(&str) -> bool| seqs.iter().any(|s| f(&s.name));
    if any(&|n| n == "hs37d5") {
        components.push("hs37d5".to_string());
    }
    if any(&|n| n.ends_with("_decoy") || n.starts_with("chrUn_JTFH")) {
        components.push("decoy".to_string());
    }
    if any(&|n| n.ends_with("_alt")) {
        components.push("alt".to_string());
    }
    if any(&|n| n.starts_with("HLA-")) {
        components.push("hla".to_string());
    }
    if any(&|n| n == "chrEBV" || n == "NC_007605") {
        components.push("ebv".to_string());
    }
    BuildGuess {
        build: build.to_string(),
        naming,
        components,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sq(name: &str, len: u64, md5: Option<&str>) -> SequenceLine {
        SequenceLine {
            name: name.into(),
            length: len,
            md5: md5.map(Into::into),
            ..Default::default()
        }
    }
    fn rc(name: &str, len: u64, md5: &str) -> ContigDigest {
        ContigDigest {
            name: name.into(),
            length: len,
            md5: md5.into(),
        }
    }

    #[test]
    fn identical_sequences_prefer_the_exact_contig_without_relaxing_m5() {
        let file = [sq("a", 5, Some("aa")), sq("b", 5, Some("aa"))];
        let refs = [rc("a", 5, "aa"), rc("b", 5, "aa")];
        let report = match_contigs(&file, &refs);
        assert!(report.allows_cram_decode());
        assert!(report.rows.iter().all(|s| s.reference_name.as_ref() == Some(&s.name)));
        for changed in [sq("a", 4, Some("aa")), sq("a", 5, Some("bb")), sq("a", 5, None)] {
            assert!(!match_contigs(&[changed], &refs).allows_cram_decode());
        }
    }

    #[test]
    fn exact_by_md5_even_with_different_names() {
        let file = vec![sq("chr1", 10, Some("aa")), sq("chrM", 5, Some("bb"))];
        let refs = vec![rc("1", 10, "aa"), rc("MT", 5, "bb"), rc("extra", 1, "cc")];
        let r = match_contigs(&file, &refs);
        assert_eq!(r.status, MatchStatus::Exact);
        assert!(r.md5_verified);
        assert!(r.allows_cram_decode());
    }

    #[test]
    fn same_name_different_md5_is_mismatch() {
        let file = vec![sq("chr1", 10, Some("aa"))];
        let refs = vec![rc("chr1", 10, "zz")];
        let r = match_contigs(&file, &refs);
        assert_eq!(r.status, MatchStatus::Mismatch);
        assert_eq!(r.conflicts, 1);
        assert!(!r.allows_cram_decode());
        assert!(!r.allows_cram_encode());
    }

    #[test]
    fn missing_contig_is_partial() {
        let file = vec![sq("chr1", 10, Some("aa")), sq("chrUn", 3, Some("dd"))];
        let r = match_contigs(&file, &[rc("chr1", 10, "aa")]);
        assert_eq!(r.status, MatchStatus::Partial);
        assert!(!r.allows_cram_decode());
    }

    #[test]
    fn name_length_only_allows_encode_not_decode() {
        let file = vec![sq("1", 10, None)];
        let r = match_contigs(&file, &[rc("chr1", 10, "aa")]);
        assert_eq!(r.status, MatchStatus::Exact);
        assert!(!r.md5_verified);
        assert!(r.allows_cram_encode());
        assert!(!r.allows_cram_decode());
        let r2 = match_contigs(&[sq("1", 11, None)], &[rc("chr1", 10, "aa")]);
        assert_eq!(r2.status, MatchStatus::Mismatch);
    }

    #[test]
    fn empty_header_is_unknown() {
        assert_eq!(match_contigs(&[], &[rc("a", 1, "x")]).status, MatchStatus::Unknown);
    }

    #[test]
    fn guesses_builds() {
        let g = guess_build(&[sq("1", 249_250_621, None), sq("hs37d5", 35_477_943, None)]);
        assert_eq!(g.build, "GRCh37");
        assert_eq!(g.naming.as_deref(), Some("ensembl"));
        assert_eq!(g.components, vec!["hs37d5"]);
        let g = guess_build(&[
            sq("chr1", 248_956_422, None),
            sq("HLA-A*01:01:01:01", 3503, None),
            sq("chrEBV", 171823, None),
        ]);
        assert_eq!(g.build, "GRCh38");
        assert!(g.components.contains(&"hla".to_string()));
        assert!(g.components.contains(&"ebv".to_string()));
        assert_eq!(guess_build(&[]).build, "unknown");
    }

    #[test]
    fn aliases() {
        assert_eq!(alias_name("chr1").as_deref(), Some("1"));
        assert_eq!(alias_name("X").as_deref(), Some("chrX"));
        assert_eq!(alias_name("chrM").as_deref(), Some("MT"));
        assert_eq!(alias_name("GL000192.1"), None);
    }

    #[test]
    fn partial_m5_is_not_verified() {
        let r = match_contigs(&[sq("1", 12, Some("abc")), sq("2", 13, None)], &[rc("chr1", 12, "abc")]);
        assert_eq!(r.status, MatchStatus::Partial);
        assert!(!r.md5_verified);
    }
}
