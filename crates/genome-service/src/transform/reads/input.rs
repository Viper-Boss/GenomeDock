// SPDX-License-Identifier: AGPL-3.0-only
//! Bounded, lock-step FASTQ validation. Hash the on-disk bytes below gzip.
//! The caller authorizes inputs and owns the private staging directory.
use super::check::Content;
use super::progress::Meter;
use flate2::bufread::MultiGzDecoder;
use genome_core::{AppError, AppResult, ErrorCode};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{self, BufRead, BufReader, BufWriter, Read, Write},
    path::{Path, PathBuf},
};
use tokio_util::sync::CancellationToken;

const MAX_READ: usize = 8 << 20;
const MAX_HEADER: usize = 4096;
const MAX_LINES: usize = 16_384;
const MAX_EXPANDED: u64 = 1 << 40;
const BLOCK: usize = 128 << 10;
const SPACE_INTERVAL: u64 = 64 << 20;

#[derive(Clone, Debug, serde::Serialize)]
pub(super) struct Stats {
    pub sha256: String,
    pub reads: u64,
    pub bases: u64,
    pub bytes: u64,
    #[serde(skip)]
    pub content: Content,
}

fn invalid() -> AppError {
    AppError::invalid(
        "FASTQ 格式、长度或压缩数据异常，请核对原文件",
        "Invalid FASTQ structure, length or gzip data. Check the original files.",
    )
}
fn mismatch() -> AppError {
    AppError::invalid(
        "请检查 R1、R2 的记录数、顺序、读段名称和端标记",
        "Check R1/R2 record counts, order, names and mate indicators.",
    )
}
fn incompatible() -> AppError {
    AppError::invalid(
        "CRAM 需要 30–1000 bp 的大写 ACGTN、Phred+33 质量值和 SAM 兼容名称",
        "CRAM requires 30–1000 bp uppercase ACGTN reads, Phred+33 and SAM-compatible names.",
    )
}
fn check(cancel: &CancellationToken) -> AppResult<()> {
    if cancel.is_cancelled() {
        Err(AppError::new(ErrorCode::JobInterrupted))
    } else {
        Ok(())
    }
}
fn staging_error(_: io::Error) -> AppError {
    AppError::new(ErrorCode::Internal).with_messages(
        "无法写入临时文件，请检查空间与目录权限",
        "Cannot write temporary reads. Check free space and directory permissions.",
    )
}

struct Raw<'a> {
    file: File,
    meter: &'a Meter,
    hash: Sha256,
    bytes: u64,
    size: u64,
    modified: Option<std::time::SystemTime>,
}
impl<'a> Raw<'a> {
    fn open(path: &Path, meter: &'a Meter) -> AppResult<Self> {
        if !path.is_file() || path.is_symlink() {
            return Err(invalid());
        }
        let file = File::open(path).map_err(|_| invalid())?;
        let metadata = file.metadata().map_err(|_| invalid())?;
        if !metadata.is_file() || metadata.len() == 0 {
            return Err(invalid());
        }
        Ok(Self {
            file,
            meter,
            hash: Sha256::new(),
            bytes: 0,
            size: metadata.len(),
            modified: metadata.modified().ok(),
        })
    }
}
impl Read for Raw<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        // Also check between compressed blocks (including empty gzip members).
        if self.meter.cancel.is_cancelled() {
            return Err(io::Error::other("cancelled"));
        }
        let n = self.file.read(buf)?;
        self.bytes += n as u64;
        if self.bytes > self.size {
            return Err(io::Error::other("input changed"));
        }
        self.hash.update(&buf[..n]);
        self.meter.advance(n);
        Ok(n)
    }
}

// Bound allocation even on missing LF. Accept a complete final quality
// string without LF, but allow CR only as part of CRLF.
fn line(reader: &mut impl BufRead, buf: &mut Vec<u8>, limit: usize, expanded: &mut u64) -> AppResult<bool> {
    buf.clear();
    let n = reader
        .take(limit as u64 + 2)
        .read_until(b'\n', buf)
        .map_err(|_| invalid())?;
    if n == 0 {
        return Ok(false);
    }
    *expanded += n as u64;
    if buf.last() == Some(&b'\n') {
        buf.pop();
        if buf.last() == Some(&b'\r') {
            buf.pop();
        }
    }
    if buf.is_empty() || buf.len() > limit || *expanded > MAX_EXPANDED {
        return Err(invalid());
    }
    Ok(true)
}

#[derive(Default)]
struct Name {
    end: usize,
    slash: Option<u8>,
    casava: Option<u8>,
}
impl Name {
    fn parse(header: &[u8], cram: bool) -> AppResult<Self> {
        if header.first() != Some(&b'@')
            || header
                .iter()
                .any(|b| !b.is_ascii_graphic() && !matches!(b, b' ' | b'\t'))
        {
            return Err(invalid());
        }
        let mut parts = header[1..].split(u8::is_ascii_whitespace);
        let raw = parts.next().ok_or_else(invalid)?;
        let (name, slash) = match raw {
            [prefix @ .., b'/', digit] if digit.is_ascii_digit() => {
                if !matches!(digit, b'1' | b'2') {
                    return Err(mismatch());
                }
                (prefix, Some(*digit))
            }
            _ => (raw, None),
        };
        if name.is_empty() || matches!(name,[..,b'/',d] if d.is_ascii_digit()) {
            return Err(invalid());
        }
        if cram && (name.len() > 254 || name == b"*" || name.contains(&b'@')) {
            return Err(incompatible());
        }
        let mut casava = None;
        if let Some([mate, b':', rest @ ..]) = parts.find(|p| !p.is_empty()) {
            if mate.is_ascii_digit() {
                let mut fields = rest.split(|&c| c == b':');
                if !matches!(mate, b'1' | b'2')
                    || !matches!(fields.next(), Some(b"Y" | b"N"))
                    || !fields
                        .next()
                        .is_some_and(|x| !x.is_empty() && x.iter().all(u8::is_ascii_digit))
                    || fields.next().is_none()
                    || fields.next().is_some()
                    || slash.is_some_and(|s| s != *mate)
                {
                    return Err(mismatch());
                }
                casava = Some(*mate);
            }
        }
        Ok(Self {
            end: name.len() + 1,
            slash,
            casava,
        })
    }
}

struct Fastq<'a> {
    source: BufReader<Box<dyn Read + 'a>>,
    header: Vec<u8>,
    sequence: Vec<u8>,
    quality: Vec<u8>,
    buf: Vec<u8>,
    name: Name,
    expanded: u64,
    content: Content,
    reads: u64,
    bases: u64,
}
impl<'a> Fastq<'a> {
    fn new(raw: &'a mut Raw<'_>) -> AppResult<Self> {
        let mut reader = BufReader::with_capacity(BLOCK, raw);
        let gzip = reader.fill_buf().map_err(|_| invalid())?.starts_with(&[0x1f, 0x8b]);
        let inner: Box<dyn Read> = if gzip {
            Box::new(MultiGzDecoder::new(reader))
        } else {
            Box::new(reader)
        };
        Ok(Self {
            source: BufReader::with_capacity(BLOCK, inner),
            header: Vec::new(),
            sequence: Vec::new(),
            quality: Vec::new(),
            buf: Vec::new(),
            name: Name::default(),
            expanded: 0,
            content: Content::default(),
            reads: 0,
            bases: 0,
        })
    }
    fn next(&mut self, cram: bool) -> AppResult<bool> {
        if !line(&mut self.source, &mut self.header, MAX_HEADER, &mut self.expanded)? {
            return Ok(false);
        }
        self.name = Name::parse(&self.header, cram)?;
        self.sequence.clear();
        self.quality.clear();
        let limit = if cram { 1000 } else { MAX_READ };
        for i in 0..=MAX_LINES {
            if !line(
                &mut self.source,
                &mut self.buf,
                limit.max(MAX_HEADER),
                &mut self.expanded,
            )? {
                return Err(invalid());
            }
            if let Some(extra) = self.buf.strip_prefix(b"+") {
                // A repeated identifier may omit the original comment.
                let first = self.header[1..]
                    .split(u8::is_ascii_whitespace)
                    .next()
                    .unwrap_or_default();
                if !extra.is_empty() && extra != &self.header[1..] && extra != first {
                    return Err(invalid());
                }
                break;
            }
            if i == MAX_LINES || self.sequence.len() + self.buf.len() > limit {
                return Err(if cram { incompatible() } else { invalid() });
            }
            if cram {
                if !self.buf.iter().all(|b| b"ACGTN".contains(b)) {
                    return Err(incompatible());
                }
            } else if !self
                .buf
                .iter()
                .all(|b| b"ACGTURYSWKMBDHVN".contains(&b.to_ascii_uppercase()))
            {
                return Err(invalid());
            }
            self.sequence.extend_from_slice(&self.buf);
        }
        let len = self.sequence.len();
        if len == 0 {
            return Err(invalid());
        }
        if cram && len < 30 {
            return Err(incompatible());
        }
        // Quality lines may legitimately start with '@' or '+'.
        for _ in 0..MAX_LINES {
            if !line(
                &mut self.source,
                &mut self.buf,
                len - self.quality.len(),
                &mut self.expanded,
            )? || !self.buf.iter().all(u8::is_ascii_graphic)
            {
                return Err(invalid());
            }
            self.quality.extend_from_slice(&self.buf);
            if self.quality.len() == len {
                break;
            }
        }
        if self.quality.len() != len {
            return Err(invalid());
        }
        self.reads += 1;
        self.bases += len as u64;
        if cram {
            self.content
                .add(&self.header[..self.name.end], &self.sequence, &self.quality);
        }
        Ok(true)
    }
    fn id(&self) -> &[u8] {
        &self.header[..self.name.end]
    }
    fn paired(&self, other: &Self) -> bool {
        let consistent = |a, b| matches!((a, b), (None, None) | (Some(b'1'), Some(b'2')));
        self.id() == other.id()
            && consistent(self.name.slash, other.name.slash)
            && consistent(self.name.casava, other.name.casava)
    }
    fn write(&self, out: &mut impl Write) -> AppResult<()> {
        for part in [self.id(), b"\n", &self.sequence, b"\n+\n", &self.quality, b"\n"] {
            out.write_all(part).map_err(staging_error)?;
        }
        Ok(())
    }
}

struct Staging<'a> {
    dir: &'a Path,
    low_water_bytes: u64,
    writers: Vec<BufWriter<File>>,
    paths: Vec<PathBuf>,
    remaining: u64,
}
impl<'a> Staging<'a> {
    fn new(dir: &'a Path, paired: bool, low_water_bytes: u64) -> AppResult<Self> {
        if dir.is_symlink() || !dir.is_dir() {
            return Err(AppError::new(ErrorCode::PathForbidden));
        }
        let mut out = Self {
            dir,
            low_water_bytes,
            writers: Vec::new(),
            paths: Vec::new(),
            remaining: 0,
        };
        let names: &[&str] = if paired { &["r1.fq", "r2.fq"] } else { &["single.fq"] };
        for name in names {
            let path = dir.join(name);
            let file = File::create_new(&path).map_err(staging_error)?;
            out.paths.push(path);
            out.writers.push(BufWriter::with_capacity(BLOCK, file));
        }
        Ok(out)
    }
    fn append(&mut self, records: &[Fastq<'_>]) -> AppResult<()> {
        let bytes = records
            .iter()
            .map(|r| (r.id().len() + 2 * r.sequence.len() + 5) as u64)
            .sum::<u64>();
        if bytes > self.remaining {
            // Reserve for the full next interval, including any buffered writes.
            let needed = self
                .low_water_bytes
                .saturating_add(SPACE_INTERVAL)
                .saturating_add((BLOCK * self.writers.len()) as u64)
                .max(128 << 20);
            if super::zip_space::available(self.dir).is_some_and(|available| available < needed) {
                return Err(AppError::new(ErrorCode::DiskSpaceLow));
            }
            self.remaining = SPACE_INTERVAL;
        }
        self.remaining -= bytes;
        for (record, out) in records.iter().zip(&mut self.writers) {
            record.write(out)?;
        }
        Ok(())
    }
}
impl Drop for Staging<'_> {
    fn drop(&mut self) {
        self.writers.clear();
        for path in &self.paths {
            let _ = fs::remove_file(path);
        }
    }
}

pub(super) fn inspect(
    inputs: &[PathBuf],
    normalized: Option<&Path>,
    meter: &Meter,
    low_water_bytes: u64,
) -> AppResult<Vec<Stats>> {
    let cancel = &meter.cancel;
    check(cancel)?;
    if !(1..=2).contains(&inputs.len()) || inputs.len() == 2 && inputs[0] == inputs[1] {
        return Err(invalid());
    }
    let mut raw = inputs
        .iter()
        .map(|p| Raw::open(p, meter))
        .collect::<AppResult<Vec<_>>>()?;
    meter.inspect(raw.iter().map(|s| s.size).sum());
    let mut out = normalized
        .map(|dir| Staging::new(dir, inputs.len() == 2, low_water_bytes))
        .transpose()?;
    let mut streams = raw.iter_mut().map(Fastq::new).collect::<AppResult<Vec<_>>>()?;
    loop {
        check(cancel)?;
        let next = |stream: &mut Fastq<'_>| {
            let result = stream.next(out.is_some());
            check(cancel)?;
            result
        };
        let first = next(&mut streams[0])?;
        if streams.len() == 2 {
            let second = next(&mut streams[1])?;
            if first != second || first && !streams[0].paired(&streams[1]) {
                return Err(mismatch());
            }
        }
        if !first {
            break;
        }
        if let Some(out) = out.as_mut() {
            out.append(&streams)?;
        }
    }
    if streams[0].reads == 0 {
        return Err(invalid());
    }
    let counts = streams
        .iter()
        .map(|s| (s.reads, s.bases, s.content))
        .collect::<Vec<_>>();
    drop(streams);
    let mut stats = Vec::new();
    for (source, (reads, bases, content)) in raw.into_iter().zip(counts) {
        let after = source.file.metadata().map_err(|_| invalid())?;
        if source.bytes != source.size || after.len() != source.size || after.modified().ok() != source.modified {
            return Err(invalid());
        }
        stats.push(Stats {
            sha256: hex::encode(source.hash.finalize()),
            reads,
            bases,
            bytes: source.bytes,
            content,
        });
    }
    if let Some(mut out) = out {
        for writer in &mut out.writers {
            writer.flush().map_err(staging_error)?
        }
        check(cancel)?;
        out.paths.clear();
    }
    Ok(stats)
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::{write::GzEncoder, Compression};

    fn gzip(bytes: &[u8]) -> Vec<u8> {
        let mut gz = GzEncoder::new(Vec::new(), Compression::fast());
        gz.write_all(bytes).unwrap();
        gz.finish().unwrap()
    }
    fn record(name: &str, len: usize) -> String {
        format!("@{name}\n{}\n+\n{}\n", "A".repeat(len), "I".repeat(len))
    }
    fn input(dir: &Path, filename: &str, data: impl AsRef<[u8]>) -> PathBuf {
        let path = dir.join(filename);
        fs::write(&path, data).unwrap();
        path
    }

    #[test]
    fn archive_hashes_original_members_and_preserves_mixed_case_and_comments() {
        let dir = tempfile::tempdir().unwrap();
        let mut bytes = gzip(b"@a/2 note\r\nacgt\r\nR");
        bytes.extend(gzip(b"YN\r\n+a/2 note\r\n@!+\r\n+III\r\n@b\nUG\n+\n~~"));
        let path = input(dir.path(), "reads.fastq.gz", &bytes);
        let meter = Meter::default();
        let stats = inspect(std::slice::from_ref(&path), None, &meter, 0).unwrap();
        assert_eq!(meter.counts(), (bytes.len() as u64, 0));
        assert_eq!(stats.len(), 1);
        assert_eq!(
            (stats[0].reads, stats[0].bases, stats[0].bytes),
            (2, 9, bytes.len() as u64)
        );
        assert_eq!(stats[0].sha256, hex::encode(Sha256::digest(&bytes)));
        assert_eq!(fs::read(path).unwrap(), bytes);
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn cram_normalizes_only_the_record_framing_and_name() {
        let dir = tempfile::tempdir().unwrap();
        let text = format!(
            "@a/2 2:N:0:TAG\r\n{}\r\nN\r\n+a/2\r\n@+\r\n{}",
            "ACGT".repeat(8),
            "I".repeat(31)
        );
        let path = input(dir.path(), "reads.fastq", &text);
        let stats = inspect(&[path], Some(dir.path()), &Meter::default(), 0).unwrap();
        assert_eq!(stats[0].sha256, hex::encode(Sha256::digest(&text)));
        assert_eq!(
            fs::read_to_string(dir.path().join("single.fq")).unwrap(),
            format!("@a\n{}N\n+\n@+{}\n", "ACGT".repeat(8), "I".repeat(31))
        );
    }

    #[test]
    fn pairs_in_lock_step_even_across_different_encodings_and_lengths() {
        let dir = tempfile::tempdir().unwrap();
        let left = record("a/1 1:N:0:TAG", 30) + &record("b", 99);
        let right = gzip((record("a/2 2:Y:0:TAG", 1000) + &record("b", 101)).as_bytes());
        let paths = [
            input(dir.path(), "left.fq", &left),
            input(dir.path(), "right.fq.gz", &right),
        ];
        let stats = inspect(&paths, Some(dir.path()), &Meter::default(), 0).unwrap();
        assert_eq!((stats[0].reads, stats[0].bases), (2, 129));
        assert_eq!((stats[1].reads, stats[1].bases), (2, 1101));
        assert_eq!(stats[0].sha256, hex::encode(Sha256::digest(&left)));
        assert_eq!(stats[1].sha256, hex::encode(Sha256::digest(&right)));
        assert_eq!(
            fs::read_to_string(dir.path().join("r1.fq")).unwrap(),
            record("a", 30) + &record("b", 99)
        );
        assert_eq!(
            fs::read_to_string(dir.path().join("r2.fq")).unwrap(),
            record("a", 1000) + &record("b", 101)
        );
    }

    #[test]
    fn mismatched_names_ends_and_counts_are_rejected_and_staging_is_cleaned() {
        let dir = tempfile::tempdir().unwrap();
        let (r1, r2) = (dir.path().join("r1.fq"), dir.path().join("r2.fq"));
        for (a, b) in [
            ("x/1", "x/1"),
            ("x/2", "x/1"),
            ("x", "x/2"),
            ("x", "y"),
            ("x/1 2:N:0:tag", "x/2 2:N:0:tag"),
            ("x 1:Y:0:tag", "x"),
            ("x 1:N:0:tag", "x 1:N:0:tag"),
            ("x 1:N:0:tag", "x 2:N:bad:tag"),
            ("", "x"),
            ("x", ""),
        ] {
            let pair = |file, name: &str| {
                let mut text = record("first", 30);
                if !name.is_empty() {
                    text.push_str(&record(name, 30));
                }
                input(dir.path(), file, text)
            };
            let paths = [pair("a.fq", a), pair("b.fq", b)];
            for target in [None, Some(dir.path())] {
                assert!(inspect(&paths, target, &Meter::default(), 0).is_err());
                assert!(!r1.exists() && !r2.exists());
            }
        }
    }

    #[test]
    fn gzip_truncation_bad_checksum_and_trailing_junk_fail_even_after_valid_records() {
        let dir = tempfile::tempdir().unwrap();
        let mut bytes = gzip(record("x", 30).as_bytes());
        bytes.extend(gzip(record("y", 30).as_bytes()));
        let mut crc = bytes.clone();
        let pos = crc.len() - 8;
        crc[pos] ^= 1;
        for bad in [
            crc,
            bytes[..bytes.len() - 1].to_vec(),
            [bytes, b"junk".to_vec()].concat(),
            gzip(b""),
        ] {
            let path = input(dir.path(), "bad.fq.gz", bad);
            assert!(inspect(&[path], None, &Meter::default(), 0).is_err());
        }
    }

    #[test]
    fn malformed_records_and_unbounded_fields_fail_without_exposing_names() {
        let dir = tempfile::tempdir().unwrap();
        for data in [
            "",
            "@a\n+\n",
            "@\nA\n+\n!",
            "@a\nA\n+b\n!",
            "@a\nAC\n+\n!",
            "@a\nA\n+\n!!",
            "@a\nAC\n+\n! ",
            "@a\nA\n+\n!\r",
            "@a\nA?\n+\n!!",
            "@a\nAC\n",
            "@a\nA\n+\n!\n\n",
            "@sensitive/3\nA\n+\n!",
            &record(&"a".repeat(MAX_HEADER), 1),
            &format!("@a\n{}+\n{}", "A\n".repeat(MAX_LINES + 1), "I".repeat(MAX_LINES + 1)),
        ] {
            let path = input(dir.path(), "sensitive.fq", data);
            let err = inspect(&[path], None, &Meter::default(), 0).unwrap_err();
            assert!(!format!("{err:?}").contains("sensitive"));
        }
        let mut expanded = MAX_EXPANDED;
        assert!(line(&mut &b"a\n"[..], &mut Vec::new(), MAX_HEADER, &mut expanded).is_err());
    }

    #[test]
    fn cram_is_more_restrictive_than_byte_preserving_archive() {
        let dir = tempfile::tempdir().unwrap();
        for text in [
            record("x", 29),
            record("x", 1001),
            record("x", 30).replacen('A', "a", 1),
            record("x", 30).replacen('A', "R", 1),
            record("x@y", 30),
            record("*", 30),
            record(&"x".repeat(255), 30),
        ] {
            let paths = [input(dir.path(), "a.fq", text)];
            assert!(inspect(&paths, None, &Meter::default(), 0).is_ok());
            assert!(inspect(&paths, Some(dir.path()), &Meter::default(), 0).is_err());
            assert!(!dir.path().join("single.fq").exists());
        }
        assert!(Name::parse(b"@x/1/2", true).is_err());
    }

    #[test]
    fn cancellation_and_collision_never_overwrite_existing_files() {
        let dir = tempfile::tempdir().unwrap();
        let paths = [
            input(dir.path(), "a.fq", record("x", 30)),
            input(dir.path(), "b.fq", record("x", 30)),
        ];
        let token = CancellationToken::new();
        token.cancel();
        let err = inspect(&paths, Some(dir.path()), &Meter::new(token), 0).unwrap_err();
        assert_eq!(err.code, ErrorCode::JobInterrupted);
        let keep = input(dir.path(), "r2.fq", b"keep");
        assert!(inspect(&paths, Some(dir.path()), &Meter::default(), 0).is_err());
        assert_eq!(fs::read(keep).unwrap(), b"keep");
        assert!(!dir.path().join("r1.fq").exists());
    }
}
