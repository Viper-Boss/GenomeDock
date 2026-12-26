// SPDX-License-Identifier: AGPL-3.0-only
//! Offline evidence only. A dictionary never authorizes decoding a file.
use crate::{header::SequenceLine, reference::alias_name};
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

#[derive(Debug, Serialize)]
pub struct Evidence {
    pub release: &'static str,
    pub source: &'static str,
    pub exact: bool,
    pub matched: usize,
    pub total: usize,
    pub conflicts: usize,
    pub unknown: usize,
}

struct Dictionary {
    release: &'static str,
    source: &'static str,
    rows: HashMap<&'static str, (u64, &'static str)>,
}

static LIBRARY: LazyLock<Vec<Dictionary>> = LazyLock::new(|| {
    [
        ("GRCh37 · Broad assembly19 v0", include_str!("assembly19.tsv")),
        ("GRCh38 · Broad assembly38 v0", include_str!("assembly38.tsv")),
    ]
    .into_iter()
    .map(|(release, data)| {
        let mut lines = data.lines();
        let source = lines.next().unwrap().trim_start_matches("# ");
        let rows = lines
            .map(|line| {
                let mut cols = line.split('\t');
                (
                    cols.next().unwrap(),
                    (cols.next().unwrap().parse().unwrap(), cols.next().unwrap()),
                )
            })
            .collect();
        Dictionary { release, source, rows }
    })
    .collect()
});

pub fn identify(seqs: &[SequenceLine]) -> Vec<Evidence> {
    if seqs.is_empty() {
        return vec![];
    }
    LIBRARY
        .iter()
        .map(|d| {
            let mut seen = HashSet::new();
            let mut matched = 0;
            let mut conflicts = 0;
            for s in seqs {
                let Some((name, (length, md5))) = d
                    .rows
                    .get_key_value(s.name.as_str())
                    .or_else(|| alias_name(&s.name).and_then(|alt| d.rows.get_key_value(alt.as_str())))
                else {
                    continue;
                };
                if !seen.insert(name)
                    || s.length != *length
                    || s.md5.as_deref().is_some_and(|m| !m.eq_ignore_ascii_case(md5))
                {
                    conflicts += 1;
                } else if s.md5.is_some() {
                    matched += 1;
                }
            }
            let total = d.rows.len();
            Evidence {
                release: d.release,
                source: d.source,
                exact: matched == total && seqs.len() == total,
                matched,
                total,
                conflicts,
                unknown: seqs.len() - matched - conflicts,
            }
        })
        .collect()
}

/// Infer an assembly only from a discriminating primary sequence digest.
/// Identical sequences shared by both assemblies are inconclusive.
pub fn primary_assembly(row: &crate::fasta::ContigDigest) -> Option<&'static str> {
    let mut found = None;
    for (i, assembly) in ["GRCh37", "GRCh38"].into_iter().enumerate() {
        if primary_length(assembly, &row.name) != Some(row.length) {
            continue;
        }
        let map = &LIBRARY[i].rows;
        if map
            .get(row.name.as_str())
            .or_else(|| alias_name(&row.name).and_then(|a| map.get(a.as_str())))
            .is_some_and(|(_, md5)| row.md5.eq_ignore_ascii_case(md5))
        {
            if found.is_some() {
                return None;
            }
            found = Some(assembly);
        }
    }
    found
}

/// Exact name (or canonical alias), length and M5 for a specific assembly.
/// Unlike primary_assembly(), identical shared sequences can pass *after*
/// the direction is independently established by discriminating sequences.
pub fn matches_primary(assembly: &str, row: &crate::fasta::ContigDigest) -> bool {
    if primary_length(assembly, &row.name) != Some(row.length) {
        return false;
    }
    let d = &LIBRARY[usize::from(assembly == "GRCh38")];
    d.rows
        .get(row.name.as_str())
        .or_else(|| alias_name(&row.name).and_then(|v| d.rows.get(v.as_str())))
        .is_some_and(|(_, md5)| row.md5.eq_ignore_ascii_case(md5))
}

/// Known primary chromosome lengths for detecting contradictory VCF declarations.
/// Length alone never establishes assembly identity.
pub fn primary_length(assembly: &str, name: &str) -> Option<u64> {
    let d = match assembly {
        "GRCh37" => &LIBRARY[0],
        "GRCh38" => &LIBRARY[1],
        _ => return None,
    };
    let n = name.strip_prefix("chr").unwrap_or(name);
    if !matches!(n, "X" | "Y" | "M" | "MT") && !matches!(n.parse::<u8>(), Ok(1..=22)) {
        return None;
    }
    d.rows
        .get(name)
        .or_else(|| alias_name(name).and_then(|x| d.rows.get(x.as_str())))
        .map(|x| x.0)
}

#[test]
fn complete_dictionary_required() {
    for (idx, d) in LIBRARY.iter().enumerate() {
        assert_eq!(d.rows.len(), [85, 3366][idx]);
        let mut seqs: Vec<_> = d
            .rows
            .iter()
            .map(|(name, (length, md5))| SequenceLine {
                name: name.to_string(),
                length: *length,
                md5: Some(md5.to_uppercase()),
                ..Default::default()
            })
            .collect();
        let first = seqs.iter_mut().find(|s| s.name == "1" || s.name == "chr1").unwrap();
        first.name = alias_name(&first.name).unwrap();
        assert!(identify(&seqs)[idx].exact);
        seqs.push(seqs[0].clone());
        assert!(!identify(&seqs)[idx].exact);
        assert_eq!(identify(&seqs)[idx].conflicts, 1);
        seqs.pop();
        seqs[0].md5 = None;
        assert!(!identify(&seqs)[idx].exact);
        seqs[0].md5 = Some("0".repeat(32));
        assert_eq!(identify(&seqs)[idx].conflicts, 1);
        assert!(!identify(&seqs[1..])[idx].exact);
    }
}

#[test]
fn assembly_hint_requires_sequence_content() {
    let mut r = crate::fasta::ContigDigest {
        name: "1".into(),
        length: 248956422,
        md5: "6aef897c3d6ff0c78aff06ac189178dd".into(),
    };
    assert_eq!(primary_assembly(&r), Some("GRCh38"));
    r.md5 = "1b22b98cdeb4a9304cb5d48026a85128".into();
    assert_eq!(primary_assembly(&r), None);
    r.length = 249250621;
    assert_eq!(primary_assembly(&r), Some("GRCh37"));
}
