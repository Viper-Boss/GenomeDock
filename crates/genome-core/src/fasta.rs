// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Viper-Boss and GenomeDock contributors

//! FASTA sequence digests. The MD5 of each sequence is computed exactly as
//! the SAM specification defines `@SQ M5`: bytes outside `!`..`~` are
//! removed and lower case is converted to upper case before hashing.
//! These digests are what CRAM decoding is checked against.

use md5::{Digest, Md5};
use serde::{Deserialize, Serialize};
use std::io::{self, BufRead, Read};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ContigDigest {
    pub name: String,
    pub length: u64,
    pub md5: String,
}

const MAX_HEADER_BYTES: usize = 64 * 1024;
// A valid header always fits in one chunk, including '>' and CRLF. A longer
// header must be rejected before its tail can be mistaken for sequence data.
const CHUNK: usize = MAX_HEADER_BYTES + 3;
const REPORT_BYTES: u64 = 1 << 20;

/// Stream a FASTA file and return one digest per sequence. Header text is
/// limited to 64 KiB. Sequence lines may be arbitrarily long.
///
/// `progress` is called periodically with the number of input bytes consumed
/// so far; returning `false` aborts with `io::ErrorKind::Interrupted`.
pub fn digest_fasta<R: BufRead>(mut reader: R, mut progress: impl FnMut(u64) -> bool) -> io::Result<Vec<ContigDigest>> {
    let mut out = Vec::new();
    let mut current: Option<(String, u64, Md5)> = None;
    let mut chunk = Vec::with_capacity(CHUNK);
    let mut line_start = true;
    let mut consumed: u64 = 0;
    let mut next_report = REPORT_BYTES;

    loop {
        chunk.clear();
        let n = reader.by_ref().take(CHUNK as u64).read_until(b'\n', &mut chunk)?;
        if n == 0 {
            break;
        }
        consumed += n as u64;
        if consumed >= next_report {
            next_report = consumed + REPORT_BYTES;
            if !progress(consumed) {
                return Err(io::Error::new(io::ErrorKind::Interrupted, "cancelled"));
            }
        }
        let is_header = line_start && chunk.first() == Some(&b'>');
        line_start = chunk.last() == Some(&b'\n');
        if is_header {
            let text = chunk[1..].strip_suffix(b"\n").unwrap_or(&chunk[1..]);
            let text = text.strip_suffix(b"\r").unwrap_or(text);
            if text.len() > MAX_HEADER_BYTES {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "FASTA header exceeds 64 KiB",
                ));
            }
            if let Some((name, len, h)) = current.take() {
                out.push(ContigDigest {
                    name,
                    length: len,
                    md5: hex::encode(h.finalize()),
                });
            }
            let header = String::from_utf8_lossy(text);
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
            if chunk.iter().all(|b| b.is_ascii_whitespace()) {
                continue;
            }
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "sequence data before first '>' header",
            ));
        };
        chunk.retain(u8::is_ascii_graphic);
        chunk.make_ascii_uppercase();
        *len += chunk.len() as u64;
        h.update(&chunk);
    }
    if let Some((name, len, h)) = current.take() {
        out.push(ContigDigest {
            name,
            length: len,
            md5: hex::encode(h.finalize()),
        });
    }
    if !progress(consumed) {
        return Err(io::Error::new(io::ErrorKind::Interrupted, "cancelled"));
    }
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
    fn unwrapped_sequence_streams_without_buffering_a_whole_contig() {
        use std::io::BufReader;
        let blocks = 2049;
        let block = [b'A'; 4096];
        let size = block.len() as u64 * blocks;
        let source = b">chrX\n".as_slice().chain(io::repeat(b'a').take(size));
        let mut expected = Md5::new();
        for _ in 0..blocks {
            expected.update(block);
        }
        let mut reports = Vec::new();
        let rows = digest_fasta(BufReader::new(source), |n| {
            reports.push(n);
            true
        })
        .unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].length, size);
        assert_eq!(rows[0].md5, hex::encode(expected.finalize()));
        assert_eq!(reports.last(), Some(&(size + 6)));
        assert!(reports[0] <= REPORT_BYTES + CHUNK as u64);
        assert!(reports.windows(2).all(|w| w[1] - w[0] <= REPORT_BYTES + CHUNK as u64));
    }

    #[test]
    fn chunk_boundaries_preserve_line_starts_and_normalisation() {
        use std::io::BufReader;
        let mut fa = b" \r\n>first\tinfo\r\n".to_vec();
        fa.extend(std::iter::repeat_n(b'a', CHUNK));
        // A '>' at a chunk boundary inside a sequence is a printable byte.
        fa.extend_from_slice(b">c\x00\x7f\xff g\tT!~\n");
        fa.extend(std::iter::repeat_n(b' ', CHUNK - 1));
        fa.extend_from_slice(b"\r\n>second\n>third");
        let mut bases = vec![b'A'; CHUNK];
        bases.extend_from_slice(b">CGT!~");
        for capacity in [1, 17, CHUNK, CHUNK + 1] {
            let rows = digest_fasta(BufReader::with_capacity(capacity, fa.as_slice()), |_| true).unwrap();
            assert_eq!(rows.len(), 3);
            assert_eq!(rows[0].name, "first");
            assert_eq!(rows[0].length, bases.len() as u64);
            assert_eq!(rows[0].md5, hex::encode(Md5::digest(&bases)));
            assert_eq!(rows[1].name, "second");
            assert_eq!(rows[2].name, "third");
            assert_eq!((rows[1].length, rows[2].length), (0, 0));
        }
    }

    #[test]
    fn bounded_header_accepts_crlf_at_limit_and_never_truncates() {
        let header = format!(">id {}", "x".repeat(MAX_HEADER_BYTES - 3));
        for ending in ["\r\n", "\n", ""] {
            let valid = format!("{header}{ending}");
            assert_eq!(digest_fasta(valid.as_bytes(), |_| true).unwrap()[0].name, "id");
            let invalid = format!("{header}x{ending}");
            let err = digest_fasta(invalid.as_bytes(), |_| true).unwrap_err();
            assert_eq!(err.kind(), io::ErrorKind::InvalidData);
        }
        let mut source = std::io::BufReader::new(b">id ".as_slice().chain(io::repeat(b'x').take(1 << 24)));
        assert_eq!(
            digest_fasta(&mut source, |_| true).unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
        assert!(!source.fill_buf().unwrap().is_empty());
    }

    #[test]
    fn cancellation_does_not_wait_for_newline_and_applies_to_short_files() {
        let mut source = std::io::BufReader::new(b">s\n".as_slice().chain(io::repeat(b'n').take(1 << 24)));
        let err = digest_fasta(&mut source, |_| false).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::Interrupted);
        assert!(!source.fill_buf().unwrap().is_empty());
        let err = digest_fasta(b">s\nAC".as_slice(), |_| false).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::Interrupted);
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
