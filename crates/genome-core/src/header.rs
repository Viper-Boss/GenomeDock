// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Viper-Boss and GenomeDock contributors

//! SAM text header parsing (the output of `samtools view -H`).
//!
//! Sample names (`@RG SM:`) and full `@PG CL:` command lines may contain
//! personal information; they are kept in the parsed struct for display to
//! the owner but [`SamHeader::redacted`] removes them for logs/diagnostics.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct SequenceLine {
    /// @SQ SN
    pub name: String,
    /// @SQ LN
    pub length: u64,
    /// @SQ M5 (lower case hex), if present
    pub md5: Option<String>,
    /// @SQ UR
    pub uri: Option<String>,
    /// @SQ AS
    pub assembly: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct ReadGroup {
    pub id: String,
    pub sample: Option<String>,
    pub platform: Option<String>,
    pub library: Option<String>,
    pub center: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct ProgramLine {
    pub id: String,
    pub name: Option<String>,
    pub version: Option<String>,
    pub command_line: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct SamHeader {
    pub version: Option<String>,
    pub sort_order: Option<String>,
    pub sequences: Vec<SequenceLine>,
    pub read_groups: Vec<ReadGroup>,
    pub programs: Vec<ProgramLine>,
    pub comment_count: usize,
}

impl SamHeader {
    pub fn parse(text: &str) -> SamHeader {
        let mut h = SamHeader::default();
        for line in text.lines() {
            let mut fields = line.split('\t');
            let Some(kind) = fields.next() else { continue };
            let tags: Vec<(&str, &str)> = fields
                .filter_map(|f| {
                    let (k, v) = f.split_once(':')?;
                    (k.len() == 2).then_some((k, v))
                })
                .collect();
            let get = |k: &str| tags.iter().find(|(tk, _)| *tk == k).map(|(_, v)| v.to_string());
            match kind {
                "@HD" => {
                    h.version = get("VN");
                    h.sort_order = get("SO");
                }
                "@SQ" => {
                    let Some(name) = get("SN") else { continue };
                    let length = get("LN").and_then(|v| v.parse().ok()).unwrap_or(0);
                    h.sequences.push(SequenceLine {
                        name,
                        length,
                        md5: get("M5").map(|m| m.to_ascii_lowercase()),
                        uri: get("UR"),
                        assembly: get("AS"),
                    });
                }
                "@RG" => h.read_groups.push(ReadGroup {
                    id: get("ID").unwrap_or_default(),
                    sample: get("SM"),
                    platform: get("PL"),
                    library: get("LB"),
                    center: get("CN"),
                }),
                "@PG" => h.programs.push(ProgramLine {
                    id: get("ID").unwrap_or_default(),
                    name: get("PN"),
                    version: get("VN"),
                    command_line: get("CL"),
                }),
                "@CO" => h.comment_count += 1,
                _ => {}
            }
        }
        h
    }

    pub fn total_length(&self) -> u64 {
        self.sequences.iter().map(|s| s.length).sum()
    }

    pub fn has_md5(&self) -> bool {
        !self.sequences.is_empty() && self.sequences.iter().all(|s| s.md5.is_some())
    }

    /// Copy suitable for logs / diagnostics: no sample names, command lines
    /// or reference URIs (which often contain local paths).
    pub fn redacted(&self) -> SamHeader {
        let mut h = self.clone();
        for rg in &mut h.read_groups {
            if rg.sample.is_some() {
                rg.sample = Some("<redacted>".into());
            }
        }
        for pg in &mut h.programs {
            if pg.command_line.is_some() {
                pg.command_line = Some("<redacted>".into());
            }
        }
        for sq in &mut h.sequences {
            if let Some(u) = &sq.uri {
                sq.uri = Some(crate::paths::redact_uri(u));
            }
        }
        h
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HDR: &str = "@HD\tVN:1.6\tSO:coordinate\n\
@SQ\tSN:chr1\tLN:248956422\tM5:6AEF897C3D6FF0C78AFF06AC189178DD\tUR:file:///data/ref/GRCh38.fa\n\
@SQ\tSN:chrM\tLN:16569\n\
@RG\tID:L1\tSM:ZhangSan\tPL:ILLUMINA\n\
@PG\tID:bwa\tPN:bwa\tVN:0.7.17\tCL:bwa mem /home/x/ref.fa\n\
@CO\tuser comment\n";

    #[test]
    fn parses_header() {
        let h = SamHeader::parse(HDR);
        assert_eq!(h.version.as_deref(), Some("1.6"));
        assert_eq!(h.sort_order.as_deref(), Some("coordinate"));
        assert_eq!(h.sequences.len(), 2);
        assert_eq!(h.sequences[0].md5.as_deref(), Some("6aef897c3d6ff0c78aff06ac189178dd"));
        assert_eq!(h.sequences[1].md5, None);
        assert_eq!(h.total_length(), 248956422 + 16569);
        assert!(!h.has_md5());
        assert_eq!(h.read_groups[0].sample.as_deref(), Some("ZhangSan"));
        assert_eq!(h.programs[0].name.as_deref(), Some("bwa"));
        assert_eq!(h.comment_count, 1);
    }

    #[test]
    fn redaction_hides_personal_fields() {
        let r = SamHeader::parse(HDR).redacted();
        assert_eq!(r.read_groups[0].sample.as_deref(), Some("<redacted>"));
        assert_eq!(r.programs[0].command_line.as_deref(), Some("<redacted>"));
        assert!(!r.sequences[0].uri.as_ref().unwrap().contains("/data/ref"));
    }
}
