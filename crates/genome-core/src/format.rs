// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Viper-Boss and GenomeDock contributors

//! File format detection by magic number / first decompressed block.
//!
//! This only *identifies* files. Decoding of CRAM/BAM/VCF records is always
//! delegated to Samtools/HTSlib.

use flate2::read::MultiGzDecoder;
use serde::{Deserialize, Serialize};
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FileFormat {
    Cram,
    Bam,
    Sam,
    Vcf,
    VcfGz,
    Bcf,
    Fastq,
    FastqGz,
    Fasta,
    FastaGz,
    Bed,
    /// gzip container whose content is not one of the above (e.g. tar.gz)
    Gzip,
    TarGz,
    Tar,
    Zip,
    Bzip2,
    Xz,
    Unknown,
}

impl FileFormat {
    pub fn as_str(self) -> &'static str {
        match self {
            FileFormat::Cram => "cram",
            FileFormat::Bam => "bam",
            FileFormat::Sam => "sam",
            FileFormat::Vcf => "vcf",
            FileFormat::VcfGz => "vcf_gz",
            FileFormat::Bcf => "bcf",
            FileFormat::Fastq => "fastq",
            FileFormat::FastqGz => "fastq_gz",
            FileFormat::Fasta => "fasta",
            FileFormat::FastaGz => "fasta_gz",
            FileFormat::Bed => "bed",
            FileFormat::Gzip => "gzip",
            FileFormat::TarGz => "tar_gz",
            FileFormat::Tar => "tar",
            FileFormat::Zip => "zip",
            FileFormat::Bzip2 => "bzip2",
            FileFormat::Xz => "xz",
            FileFormat::Unknown => "unknown",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "cram" => FileFormat::Cram,
            "bam" => FileFormat::Bam,
            "sam" => FileFormat::Sam,
            "vcf" => FileFormat::Vcf,
            "vcf_gz" => FileFormat::VcfGz,
            "bcf" => FileFormat::Bcf,
            "fastq" => FileFormat::Fastq,
            "fastq_gz" => FileFormat::FastqGz,
            "fasta" => FileFormat::Fasta,
            "fasta_gz" => FileFormat::FastaGz,
            "bed" => FileFormat::Bed,
            "gzip" => FileFormat::Gzip,
            "tar_gz" => FileFormat::TarGz,
            "tar" => FileFormat::Tar,
            "zip" => FileFormat::Zip,
            "bzip2" => FileFormat::Bzip2,
            "xz" => FileFormat::Xz,
            "unknown" => FileFormat::Unknown,
            _ => return None,
        })
    }

    /// Alignment formats whose header can be read with `samtools view -H`.
    pub fn is_alignment(self) -> bool {
        matches!(self, FileFormat::Cram | FileFormat::Bam | FileFormat::Sam)
    }

    pub fn is_variant(self) -> bool {
        matches!(self, FileFormat::Vcf | FileFormat::VcfGz | FileFormat::Bcf)
    }

    /// Formats a user may register as a genome data file.
    pub fn is_registrable(self) -> bool {
        matches!(
            self,
            FileFormat::Cram
                | FileFormat::Bam
                | FileFormat::Sam
                | FileFormat::Vcf
                | FileFormat::VcfGz
                | FileFormat::Bcf
                | FileFormat::Fastq
                | FileFormat::FastqGz
                | FileFormat::Fasta
                | FileFormat::FastaGz
                | FileFormat::Bed
        )
    }

    /// Format implied by the file name alone (used only to warn on mismatch).
    pub fn from_extension(name: &str) -> FileFormat {
        let n = name.to_ascii_lowercase();
        let ends = |suffixes: &[&str]| suffixes.iter().any(|s| n.ends_with(s));
        if ends(&[".cram"]) {
            FileFormat::Cram
        } else if ends(&[".bam"]) {
            FileFormat::Bam
        } else if ends(&[".sam"]) {
            FileFormat::Sam
        } else if ends(&[".vcf.gz", ".vcf.bgz", ".gvcf.gz"]) {
            FileFormat::VcfGz
        } else if ends(&[".vcf", ".gvcf"]) {
            FileFormat::Vcf
        } else if ends(&[".bcf"]) {
            FileFormat::Bcf
        } else if ends(&[".fastq.gz", ".fq.gz"]) {
            FileFormat::FastqGz
        } else if ends(&[".fastq", ".fq"]) {
            FileFormat::Fastq
        } else if ends(&[".fa.gz", ".fasta.gz", ".fna.gz"]) {
            FileFormat::FastaGz
        } else if ends(&[".fa", ".fasta", ".fna"]) {
            FileFormat::Fasta
        } else if ends(&[".bed", ".bed.gz"]) {
            FileFormat::Bed
        } else if ends(&[".tar.gz", ".tgz"]) {
            FileFormat::TarGz
        } else if ends(&[".tar"]) {
            FileFormat::Tar
        } else if ends(&[".zip"]) {
            FileFormat::Zip
        } else if ends(&[".bz2"]) {
            FileFormat::Bzip2
        } else if ends(&[".xz"]) {
            FileFormat::Xz
        } else if ends(&[".gz"]) {
            FileFormat::Gzip
        } else {
            FileFormat::Unknown
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Detection {
    pub format: FileFormat,
    /// e.g. "3.1" for CRAM
    pub version: Option<String>,
    /// gzip data using BGZF blocks (required for indexing VCF/FASTA)
    pub bgzf: bool,
    /// VCF looks like a gVCF (has <NON_REF> / GVCFBlock)
    pub gvcf: bool,
    /// The file extension suggests a different format
    pub extension_mismatch: bool,
    pub extension_format: FileFormat,
}

const PEEK_BYTES: usize = 64 * 1024;

/// Detect the format of a file on disk. Reads at most a few tens of KiB.
pub fn detect_path(path: &Path) -> io::Result<Detection> {
    let mut f = File::open(path)?;
    let mut head = vec![0u8; PEEK_BYTES];
    let n = read_up_to(&mut f, &mut head)?;
    head.truncate(n);
    let name = path
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();
    Ok(detect_bytes(&head, &name))
}

fn read_up_to(r: &mut impl Read, buf: &mut [u8]) -> io::Result<usize> {
    let mut total = 0;
    while total < buf.len() {
        match r.read(&mut buf[total..]) {
            Ok(0) => break,
            Ok(k) => total += k,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            // A truncated gzip stream is fine for sniffing purposes.
            Err(e) if total > 0 && e.kind() == io::ErrorKind::UnexpectedEof => break,
            Err(e) => return Err(e),
        }
    }
    Ok(total)
}

/// Detect from the first bytes of a file plus its name.
pub fn detect_bytes(head: &[u8], file_name: &str) -> Detection {
    let ext = FileFormat::from_extension(file_name);
    let mut d = Detection {
        format: FileFormat::Unknown,
        version: None,
        bgzf: false,
        gvcf: false,
        extension_mismatch: false,
        extension_format: ext,
    };

    if head.len() >= 6 && &head[..4] == b"CRAM" {
        d.format = FileFormat::Cram;
        d.version = Some(format!("{}.{}", head[4], head[5]));
    } else if head.len() >= 2 && head[0] == 0x1f && head[1] == 0x8b {
        d.bgzf = is_bgzf(head);
        let mut inner = vec![0u8; PEEK_BYTES];
        let mut dec = MultiGzDecoder::new(head);
        let n = read_up_to(&mut dec, &mut inner).unwrap_or(0);
        inner.truncate(n);
        d.format = if inner.starts_with(b"BAM\x01") {
            FileFormat::Bam
        } else if inner.starts_with(b"BCF\x02") || inner.starts_with(b"BCF\x04") {
            d.version = Some(format!("2.{}", inner.get(4).copied().unwrap_or(0)));
            FileFormat::Bcf
        } else if inner.starts_with(b"##fileformat=VCF") {
            d.version = vcf_version(&inner);
            d.gvcf = looks_like_gvcf(&inner);
            FileFormat::VcfGz
        } else if inner.first() == Some(&b'>') {
            FileFormat::FastaGz
        } else if looks_like_fastq(&inner) {
            FileFormat::FastqGz
        } else if is_tar(&inner) {
            FileFormat::TarGz
        } else if ext == FileFormat::Bed {
            FileFormat::Bed
        } else {
            FileFormat::Gzip
        };
    } else if head.starts_with(b"BCF\x02") {
        d.format = FileFormat::Bcf;
    } else if head.starts_with(b"PK\x03\x04") {
        d.format = FileFormat::Zip;
    } else if head.starts_with(b"BZh") {
        d.format = FileFormat::Bzip2;
    } else if head.starts_with(&[0xFD, b'7', b'z', b'X', b'Z', 0x00]) {
        d.format = FileFormat::Xz;
    } else if is_tar(head) {
        d.format = FileFormat::Tar;
    } else if head.starts_with(b"##fileformat=VCF") {
        d.format = FileFormat::Vcf;
        d.version = vcf_version(head);
        d.gvcf = looks_like_gvcf(head);
    } else if head.first() == Some(&b'>') {
        d.format = FileFormat::Fasta;
    } else if looks_like_sam(head) {
        d.format = FileFormat::Sam;
        d.version = sam_hd_version(head);
    } else if looks_like_fastq(head) {
        d.format = FileFormat::Fastq;
    } else if ext == FileFormat::Bed {
        d.format = FileFormat::Bed;
    }

    d.extension_mismatch = ext != FileFormat::Unknown && d.format != FileFormat::Unknown && !compatible(ext, d.format);
    d
}

/// Extension/content pairs that are acceptable (e.g. `.gz` for any gzip).
fn compatible(ext: FileFormat, content: FileFormat) -> bool {
    if ext == content {
        return true;
    }
    matches!(
        (ext, content),
        (FileFormat::Gzip, FileFormat::VcfGz)
            | (FileFormat::Gzip, FileFormat::FastaGz)
            | (FileFormat::Gzip, FileFormat::FastqGz)
            | (FileFormat::Gzip, FileFormat::TarGz)
            | (FileFormat::Gzip, FileFormat::Bam)
            | (FileFormat::Gzip, FileFormat::Bcf)
    )
}

/// Standard 28-byte empty BGZF EOF block defined by the SAM/BAM/BGZF specification.
pub const BGZF_EOF_BLOCK: [u8; 28] = [
    0x1f, 0x8b, 0x08, 0x04, 0, 0, 0, 0, 0, 0xff, 0x06, 0, 0x42, 0x43, 0x02, 0, 0x1b, 0, 0x03, 0, 0, 0, 0, 0, 0, 0, 0, 0,
];

/// Fast O(1) check that a file starts with a BGZF header and ends with the
/// standard 28-byte BGZF EOF marker (detects truncated outputs).
pub fn has_bgzf_eof(path: &Path) -> io::Result<bool> {
    let mut f = File::open(path)?;
    let len = f.metadata()?.len();
    if len < BGZF_EOF_BLOCK.len() as u64 {
        return Ok(false);
    }
    let mut head = [0u8; 18];
    f.read_exact(&mut head)?;
    if !is_bgzf(&head) {
        return Ok(false);
    }
    f.seek(SeekFrom::End(-(BGZF_EOF_BLOCK.len() as i64)))?;
    let mut tail = [0u8; 28];
    f.read_exact(&mut tail)?;
    Ok(tail == BGZF_EOF_BLOCK)
}

pub fn is_bgzf(head: &[u8]) -> bool {
    // gzip header with FEXTRA flag and a "BC" subfield of length 2
    head.len() >= 18 && head[3] & 0x04 != 0 && head[12] == b'B' && head[13] == b'C' && head[14] == 2 && head[15] == 0
}

fn is_tar(buf: &[u8]) -> bool {
    buf.len() >= 262 && &buf[257..262] == b"ustar"
}

fn first_lines(buf: &[u8], n: usize) -> Vec<&[u8]> {
    buf.split(|&b| b == b'\n').take(n).collect()
}

fn looks_like_fastq(buf: &[u8]) -> bool {
    // A prefix is only a format hint. The read importer validates the full stream.
    if !buf.starts_with(b"@") {
        return false;
    }
    let head = &buf[..buf.len().min(PEEK_BYTES)];
    let mut lines = head.split(|&b| b == b'\n').map(|s| s.strip_suffix(b"\r").unwrap_or(s));
    let header = lines.next().unwrap_or_default();
    if !header.get(1).is_some_and(u8::is_ascii_graphic) {
        return false;
    }
    let Some(first) = lines.next() else { return false };
    if first.is_empty()
        || !first
            .iter()
            .all(|c| c.is_ascii_alphabetic() || matches!(c, b'.' | b'-'))
    {
        return false;
    }
    let Some(second) = lines.next() else { return false };
    if second.starts_with(b"+") {
        // Preserve the original sniffing rule for a conventional four-line record.
        return true;
    }
    // For wrapped records require nucleotide lines, a matching separator
    // and printable quality bytes. Do not scan past the bounded prefix.
    let dna = |s: &[u8]| !s.is_empty() && s.iter().all(|b| b"ACGTURYSWKMBDHVN".contains(&b.to_ascii_uppercase()));
    if !dna(first) || !dna(second) {
        return false;
    }
    let mut remaining = first.len() + second.len();
    loop {
        let Some(line) = lines.next() else { return false };
        if let Some(name) = line.strip_prefix(b"+") {
            let id = header[1..].split(u8::is_ascii_whitespace).next().unwrap_or_default();
            if !name.is_empty() && name != id && name != &header[1..] {
                return false;
            }
            break;
        }
        if !dna(line) {
            return false;
        }
        remaining += line.len();
    }
    for line in lines {
        if line.is_empty() {
            return head.len() == PEEK_BYTES && head.ends_with(b"\n");
        }
        if line.len() > remaining || !line.iter().all(u8::is_ascii_graphic) {
            return false;
        }
        remaining -= line.len();
        if remaining == 0 {
            return true;
        }
    }
    head.len() == PEEK_BYTES
}

fn looks_like_sam(buf: &[u8]) -> bool {
    for tag in [&b"@HD\t"[..], b"@SQ\t", b"@RG\t", b"@PG\t", b"@CO\t"] {
        if buf.starts_with(tag) {
            return true;
        }
    }
    // Headerless SAM: first line has >= 11 tab separated columns and numeric FLAG/POS
    if let Some(line) = first_lines(buf, 1).first() {
        let cols: Vec<&[u8]> = line.split(|&b| b == b'\t').collect();
        return cols.len() >= 11 && cols[1].iter().all(u8::is_ascii_digit) && cols[3].iter().all(u8::is_ascii_digit);
    }
    false
}

fn sam_hd_version(buf: &[u8]) -> Option<String> {
    let line = first_lines(buf, 1).into_iter().next()?;
    let s = std::str::from_utf8(line).ok()?;
    if !s.starts_with("@HD") {
        return None;
    }
    s.split('\t')
        .find_map(|f| f.strip_prefix("VN:"))
        .map(|v| v.trim().to_string())
}

fn vcf_version(buf: &[u8]) -> Option<String> {
    let line = first_lines(buf, 1).into_iter().next()?;
    let s = std::str::from_utf8(line).ok()?;
    s.strip_prefix("##fileformat=VCFv").map(|v| v.trim().to_string())
}

fn looks_like_gvcf(buf: &[u8]) -> bool {
    let s = String::from_utf8_lossy(buf);
    s.contains("##GVCFBlock") || s.contains("ID=NON_REF") || s.contains("<NON_REF>")
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::write::GzEncoder;
    use flate2::Compression;
    use std::io::Write;

    fn gz(data: &[u8]) -> Vec<u8> {
        let mut e = GzEncoder::new(Vec::new(), Compression::fast());
        e.write_all(data).unwrap();
        e.finish().unwrap()
    }

    #[test]
    fn detects_cram_with_version() {
        let mut h = b"CRAM".to_vec();
        h.extend_from_slice(&[3, 1]);
        h.extend_from_slice(&[0; 20]);
        let d = detect_bytes(&h, "sample.cram");
        assert_eq!(d.format, FileFormat::Cram);
        assert_eq!(d.version.as_deref(), Some("3.1"));
        assert!(!d.extension_mismatch);
    }

    #[test]
    fn detects_gzipped_contents() {
        assert_eq!(detect_bytes(&gz(b"BAM\x01rest"), "a.bam").format, FileFormat::Bam);
        let v = detect_bytes(&gz(b"##fileformat=VCFv4.2\n#CHROM\n"), "a.vcf.gz");
        assert_eq!(v.format, FileFormat::VcfGz);
        assert_eq!(v.version.as_deref(), Some("4.2"));
        assert!(!v.bgzf, "plain gzip is not bgzf");
        assert_eq!(
            detect_bytes(&gz(b">chr1\nACGT\n"), "r.fa.gz").format,
            FileFormat::FastaGz
        );
        assert_eq!(
            detect_bytes(&gz(b"@r1\nACGT\n+\nIIII\n"), "x.fq.gz").format,
            FileFormat::FastqGz
        );
    }

    #[test]
    fn detects_plain_text_formats() {
        assert_eq!(detect_bytes(b">chr1\nACGT\n", "r.fa").format, FileFormat::Fasta);
        let s = detect_bytes(b"@HD\tVN:1.6\tSO:coordinate\n", "x.sam");
        assert_eq!(s.format, FileFormat::Sam);
        assert_eq!(s.version.as_deref(), Some("1.6"));
        assert_eq!(
            detect_bytes(b"@r1\nACGTN\n+\nIIIII\n", "x.fastq").format,
            FileFormat::Fastq
        );
        let g = detect_bytes(b"##fileformat=VCFv4.2\n##ALT=<ID=NON_REF>\n", "x.g.vcf");
        assert!(g.gvcf);
    }

    #[test]
    fn recognizes_wrapped_fastq_without_trusting_extensions() {
        let fq = b"@r1 description\r\nACGT\r\nny\r\nR\r\n+r1\r\n@!+\r\n+IIJ";
        assert_eq!(detect_bytes(fq, "data").format, FileFormat::Fastq);
        assert_eq!(detect_bytes(&gz(fq), "data.gz").format, FileFormat::FastqGz);
        assert_eq!(
            detect_bytes(b"@SQ\tSN:1\tLN:100\nACGT\nACGT\n+\nIIIIIIII\n", "x.fq").format,
            FileFormat::Sam
        );
        for bad in [
            &b"@title\nfirst\nsecond\n+\nhello\n"[..],
            b"@r\nACGT\nNN\n+other\nIIIIII\n",
            b"@r\nACGT\nNN\n+\nIIII\n",
            b"@r\nACGT\nNN\n+\nII II!\n",
        ] {
            assert_eq!(detect_bytes(bad, "x.fq").format, FileFormat::Unknown);
        }
        let beyond = format!(
            "@r\nAC\n{}\n+\n{}\n",
            "A".repeat(PEEK_BYTES),
            "I".repeat(PEEK_BYTES + 2)
        );
        assert!(!looks_like_fastq(beyond.as_bytes()));
    }

    #[test]
    fn flags_extension_mismatch() {
        let d = detect_bytes(b">chr1\nACGT\n", "sample.bam");
        assert_eq!(d.format, FileFormat::Fasta);
        assert!(d.extension_mismatch);
        // Generic .gz is compatible with gzip content
        assert!(!detect_bytes(&gz(b">x\nA\n"), "ref.gz").extension_mismatch);
    }

    #[test]
    fn detects_bgzf_marker() {
        assert!(is_bgzf(&BGZF_EOF_BLOCK));
        let d = tempfile::tempdir().unwrap();
        let ok = d.path().join("ok.vcf.gz");
        let mut data = BGZF_EOF_BLOCK.to_vec();
        data.extend_from_slice(&BGZF_EOF_BLOCK);
        std::fs::write(&ok, &data).unwrap();
        assert!(has_bgzf_eof(&ok).unwrap());

        let trunc = d.path().join("trunc.vcf.gz");
        std::fs::write(&trunc, &data[..data.len() - 5]).unwrap();
        assert!(!has_bgzf_eof(&trunc).unwrap());

        let plain = d.path().join("plain.gz");
        std::fs::write(&plain, gz(b"hello")).unwrap();
        assert!(!has_bgzf_eof(&plain).unwrap());
    }

    #[test]
    fn format_roundtrip() {
        for f in [
            FileFormat::Cram,
            FileFormat::VcfGz,
            FileFormat::TarGz,
            FileFormat::Unknown,
        ] {
            assert_eq!(FileFormat::parse(f.as_str()), Some(f));
        }
    }
}
