// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Viper-Boss and GenomeDock contributors

//! FASTA sequence digests. The MD5 of each sequence is computed exactly as
//! the SAM specification defines `@SQ M5`: bytes outside `!`..`~` are
//! removed and lower case is converted to upper case before hashing.
//! These digests are what CRAM decoding is checked against.

use md5::{Digest, Md5};
use serde::{Deserialize, Serialize};
use std::io::{self, BufRead};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ContigDigest {
    pub name: String,
    pub length: u64,
    pub md5: String,
}

/// Stream a FASTA file and return one digest per sequence.
///
/// `progress` is called periodically with the number of input bytes consumed
/// so far; returning `false` aborts with `io::ErrorKind::Interrupted`.
pub fn digest_fasta<R: BufRead>(mut reader: R, mut progress: impl FnMut(u64) -> bool) -> io::Result<Vec<ContigDigest>> {
    let mut out = Vec::new();
    let mut current: Option<(String, u64, Md5)> = None;
    let mut line = Vec::with_capacity(256);
    let mut consumed: u64 = 0;
    let mut next_report: u64 = 8 << 20;
    let mut norm = Vec::with_capacity(256);

    loop {
        line.clear();
        let n = reader.read_until(b'\n', &mut line)?;
        if n == 0 {
            break;
        }
        consumed += n as u64;
        if consumed >= next_report {
            next_report = consumed + (8 << 20);
            if !progress(consumed) {
                return Err(io::Error::new(io::ErrorKind::Interrupted, "cancelled"));
            }
        }
        if line.first() == Some(&b'>') {
            if let Some((name, len, h)) = current.take() {
                out.push(ContigDigest {
                    name,
                    length: len,
                    md5: hex::encode(h.finalize()),
                });
            }
            let header = String::from_utf8_lossy(&line[1..]);
            let name = header
                .split(|c: char| c.is_whitespace())
                .next()
                .unwrap_or("")
                .to_string();
            if name.is_empty() {
                return Err(io::Error::new(io::ErrorKind::InvalidData, "empty FASTA sequence name"));
            }
            current = Some((name, 0, Md5::new()));
            continue;
        }
        let Some((_, len, h)) = current.as_mut() else {
            if line.iter().all(|b| b.is_ascii_whitespace()) {
                continue;
            }
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "sequence data before first '>' header",
            ));
        };
        norm.clear();
        norm.extend(
            line.iter()
                .filter(|&&b| (33..=126).contains(&b))
                .map(|b| b.to_ascii_uppercase()),
        );
        *len += norm.len() as u64;
        h.update(&norm);
    }
    if let Some((name, len, h)) = current.take() {
        out.push(ContigDigest {
            name,
            length: len,
            md5: hex::encode(h.finalize()),
        });
    }
    progress(consumed);
    Ok(out)
}

/// A `.fai` entry (only name and length are needed here).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FaiEntry {
    pub name: String,
    pub length: u64,
}

pub fn parse_fai(text: &str) -> Vec<FaiEntry> {
    text.lines()
        .filter_map(|l| {
            let mut it = l.split('\t');
            let name = it.next()?.to_string();
            let length = it.next()?.parse().ok()?;
            Some(FaiEntry { name, length })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn md5_matches_sam_spec_normalisation() {
        // "ACGT" upper-cased; whitespace and line breaks removed
        let fa = b">seq1 description here\nacgt\nAC GT\n>seq2\nNNNN\n";
        let d = digest_fasta(&fa[..], |_| true).unwrap();
        assert_eq!(d.len(), 2);
        assert_eq!(d[0].name, "seq1");
        assert_eq!(d[0].length, 8);
        // md5("ACGTACGT")
        assert_eq!(d[0].md5, format!("{:x}", Md5::digest(b"ACGTACGT")));
        assert_eq!(d[1].md5, format!("{:x}", Md5::digest(b"NNNN")));
    }

    #[test]
    fn rejects_garbage() {
        assert!(digest_fasta(&b"ACGT\n>x\nA\n"[..], |_| true).is_err());
        assert!(digest_fasta(&b">\nA\n"[..], |_| true).is_err());
    }

    #[test]
    fn parses_fai() {
        let e = parse_fai("chr1\t248956422\t112\t70\t71\nchrM\t16569\t1\t70\t71\n");
        assert_eq!(
            e[1],
            FaiEntry {
                name: "chrM".into(),
                length: 16569
            }
        );
    }
}
