// SPDX-License-Identifier: AGPL-3.0-only
//! Byte-preserving ZIP archives. Only constant entry names and the reduced
//! manifest may leave the private staging area; never store filesystem paths.
use super::super::check;
use super::progress::Meter;
use super::zip_space::{Budget, Output};
use genome_core::{AppError, AppResult, ErrorCode};
use serde::Deserialize;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::{self, BufReader, BufWriter, Read, Seek, Write},
    path::{Path, PathBuf},
};
use zip::{write::SimpleFileOptions, CompressionMethod, System, ZipArchive, ZipWriter};

const BLOCK: usize = 256 << 10;
const MANIFEST: &str = "manifest.json";

fn invalid() -> AppError {
    AppError::invalid("原始数据归档清单无效", "Invalid original reads archive manifest")
}

fn mismatch() -> AppError {
    AppError::new(ErrorCode::ChecksumFailed).with_messages(
        "输入已变化或 ZIP 复核失败，请检查原始数据和存储设备",
        "Inputs changed or ZIP verification failed. Check the original files and storage.",
    )
}

fn failed<T>(_: T) -> AppError {
    AppError::new(ErrorCode::Internal).with_messages(
        "无法读写归档，请检查文件权限与可用空间",
        "Cannot read or write the archive. Check permissions and free space.",
    )
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry<'a> {
    entry: &'a str,
    sha256: &'a str,
    bytes: u64,
    reads: u64,
    bases: u64,
}

impl Entry<'_> {
    fn compression(&self) -> CompressionMethod {
        if self.entry.ends_with(".gz") {
            CompressionMethod::Stored
        } else {
            CompressionMethod::Deflated
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Reference<'a> {
    sha256: &'a str,
    sequence_count: u64,
    bases: u64,
    assembly: Option<&'a str>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest<'a> {
    schema: u8,
    layout: &'a str,
    #[serde(borrow)]
    files: Vec<Entry<'a>>,
    #[serde(borrow)]
    reference: Option<Reference<'a>>,
}

fn validate(value: &Value, count: usize) -> AppResult<Vec<Entry<'_>>> {
    let digest = |s: &str| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase());
    let data = Manifest::deserialize(value).map_err(|_| invalid())?;
    if data.schema != 1
        || !matches!((data.layout, count), ("single", 1) | ("paired", 2))
        || data.files.len() != count
        || data.reference.is_some_and(|r| {
            !digest(r.sha256)
                || r.sequence_count == 0
                || r.bases == 0
                || !matches!(r.assembly, None | Some("GRCh37" | "GRCh38"))
        })
    {
        return Err(invalid());
    }
    for (i, file) in data.files.iter().enumerate() {
        if !matches!(
            (i, file.entry),
            (0, "R1.fastq" | "R1.fastq.gz") | (1, "R2.fastq" | "R2.fastq.gz")
        ) || !digest(file.sha256)
            || file.bytes == 0
            || file.reads == 0
            || file.bases < file.reads
            || file.reads != data.files[0].reads
        {
            return Err(invalid());
        }
    }
    Ok(data.files)
}

// Run the same bounded, cancellable transfer on both passes. Read until EOF
// even after the advertised size has been reached so the ZIP reader checks CRC.
fn transfer(
    mut src: impl Read,
    mut dst: impl Write,
    bytes: u64,
    sha256: &str,
    buf: &mut [u8],
    meter: &Meter,
    payload: bool,
) -> AppResult<()> {
    let mut hash = Sha256::new();
    let mut remaining = bytes;
    loop {
        check(&meter.cancel)?;
        let n = match src.read(buf) {
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            result => result.map_err(|_| mismatch())?,
        };
        if n == 0 {
            break;
        }
        remaining = remaining.checked_sub(n as u64).ok_or_else(mismatch)?;
        hash.update(&buf[..n]);
        dst.write_all(&buf[..n]).map_err(failed)?;
        if payload {
            meter.advance(n);
        }
    }
    if remaining != 0 || hex::encode(hash.finalize()) != sha256 {
        return Err(mismatch());
    }
    Ok(())
}

fn options(method: CompressionMethod, bytes: u64) -> SimpleFileOptions {
    SimpleFileOptions::default()
        .system(System::Unix)
        .unix_permissions(0o600)
        .compression_method(method)
        .compression_level((method == CompressionMethod::Deflated).then_some(1))
        // Leave room for incompressible deflate overhead around the ZIP32 limit.
        .large_file(bytes >= (3_u64 << 30))
}

fn verify(mut file: File, entries: &[Entry<'_>], json: &[u8], buf: &mut [u8], meter: &Meter) -> AppResult<()> {
    let cancel = &meter.cancel;
    check(cancel)?;
    meter.read_back();
    file.rewind().map_err(failed)?;
    let mut archive = ZipArchive::new(BufReader::with_capacity(BLOCK, file)).map_err(|_| mismatch())?;
    if archive.len() != entries.len() + 1 {
        return Err(mismatch());
    }
    archive.validate_header_consistency().map_err(|_| mismatch())?;
    let json_sha = hex::encode(Sha256::digest(json));
    for i in 0..archive.len() {
        check(cancel)?;
        let (name, bytes, sha, method) = match entries.get(i) {
            Some(entry) => (entry.entry, entry.bytes, entry.sha256, entry.compression()),
            None => (
                MANIFEST,
                json.len() as u64,
                json_sha.as_str(),
                CompressionMethod::Stored,
            ),
        };
        let reader = archive.by_index(i).map_err(|_| mismatch())?;
        if reader.name_raw() != name.as_bytes()
            || !reader.is_file()
            || reader.encrypted()
            || reader.compression() != method
            || reader.size() != bytes
            || reader.unix_mode().map(|m| m & 0o777) != Some(0o600)
        {
            return Err(mismatch());
        }
        transfer(reader, io::sink(), bytes, sha, buf, meter, name != MANIFEST)?;
    }
    check(cancel)
}

fn write_checked(
    file: Output<'_>,
    inputs: &[PathBuf],
    entries: &[Entry<'_>],
    json: &[u8],
    meter: &Meter,
) -> AppResult<()> {
    let cancel = &meter.cancel;
    meter.archive(entries.iter().map(|e| e.bytes).sum());
    let mut writer = ZipWriter::new(BufWriter::with_capacity(BLOCK, file));
    let mut buf = vec![0; BLOCK];
    for (path, entry) in inputs.iter().zip(entries) {
        check(cancel)?;
        if path.is_symlink() || !path.is_file() {
            return Err(AppError::new(ErrorCode::PathForbidden));
        }
        let mut source = File::open(path).map_err(failed)?;
        let meta = source.metadata().map_err(failed)?;
        if !meta.is_file() || meta.len() != entry.bytes {
            return Err(mismatch());
        }
        let mut magic = [0; 2];
        source.read_exact(&mut magic).map_err(|_| mismatch())?;
        if (magic == [0x1f, 0x8b]) != entry.entry.ends_with(".gz") {
            return Err(mismatch());
        }
        source.rewind().map_err(failed)?;
        writer
            .start_file(entry.entry, options(entry.compression(), entry.bytes))
            .map_err(failed)?;
        transfer(source, &mut writer, entry.bytes, entry.sha256, &mut buf, meter, true)?;
    }
    check(cancel)?;
    writer
        .start_file(MANIFEST, options(CompressionMethod::Stored, json.len() as u64))
        .map_err(failed)?;
    writer.write_all(json).map_err(failed)?;
    let mut dest = writer.finish().map_err(failed)?;
    dest.flush().map_err(failed)?;
    let file = dest.into_inner().map_err(failed)?.finish()?;
    verify(file, entries, json, &mut buf, meter)
}

/// The caller owns a private staging directory, including its ACL on Windows.
/// Only a successfully verified archive may be published.
pub(super) fn write_archive(
    dest: &Path,
    inputs: &[PathBuf],
    manifest: &Value,
    meter: &Meter,
    budget: Budget,
) -> AppResult<()> {
    check(&meter.cancel)?;
    let entries = validate(manifest, inputs.len())?;
    let json = serde_json::to_vec_pretty(manifest).map_err(|_| invalid())?;
    budget.stage(dest, |file| write_checked(file, inputs, &entries, &json, meter))
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::{write::GzEncoder, Compression};
    use serde_json::json;
    use std::fs::{self, OpenOptions};
    use std::io::SeekFrom;
    use tokio_util::sync::CancellationToken;

    fn sample(dir: &Path, paired: bool) -> (Vec<PathBuf>, Value) {
        let mut left = Vec::new();
        let mut right = GzEncoder::new(Vec::new(), Compression::fast());
        let count = if paired { 14000 } else { 2 };
        for idx in 0..count {
            write!(left, "@read{idx}/1 tag\r\nACGT\r\n+\r\n@II!\r\n").unwrap();
            writeln!(right, "@read{idx}/2\nNTTT\n+\n++++").unwrap();
        }
        let sources = [
            ("private-left.fq", "R1.fastq", left),
            ("private-right.fq.gz", "R2.fastq.gz", right.finish().unwrap()),
        ];
        let mut files = Vec::new();
        let mut paths = Vec::new();
        for (name, entry, bytes) in sources.into_iter().take(if paired { 2 } else { 1 }) {
            let path = dir.join(name);
            fs::write(&path, &bytes).unwrap();
            paths.push(path);
            files.push(json!({
                "entry":entry, "bytes":bytes.len(), "sha256":hex::encode(Sha256::digest(&bytes)),
                "reads":count, "bases":4*count,
            }));
        }
        let layout = if paired { "paired" } else { "single" };
        let manifest = json!({"schema":1,"layout":layout,"files":files,"reference":null});
        (paths, manifest)
    }

    #[test]
    fn falling_capacity_interrupts_fastq_archive_and_leaves_only_the_sources() {
        let root = tempfile::tempdir().unwrap();
        let (paths, manifest) = sample(root.path(), true);
        let before: Vec<_> = paths.iter().map(|p| fs::read(p).unwrap()).collect();
        let dest = root.path().join("result.zip");
        let mut levels = [Some(2 << 20), Some(2 << 20), Some(1024)].into_iter();
        let budget = Budget::simulated(1024, 1 << 20, 4096, move |_| levels.next().unwrap());
        let meter = Meter::default();
        let err = write_archive(&dest, &paths, &manifest, &meter, budget).unwrap_err();
        assert_eq!(err.code, ErrorCode::DiskSpaceLow);
        assert_eq!(meter.counts().1, 0);
        assert!(meter.counts().0 > 0);
        assert!(!dest.exists());
        assert_eq!(fs::read_dir(root.path()).unwrap().count(), paths.len());
        for (path, original) in paths.iter().zip(before) {
            assert_eq!(fs::read(path).unwrap(), original);
        }
    }

    #[test]
    fn paired_archive_preserves_original_bytes_order_permissions_and_manifest() {
        let root = tempfile::tempdir().unwrap();
        let (paths, mut manifest) = sample(root.path(), true);
        manifest["reference"] = json!({"sha256":"f".repeat(64),"bases":100,"sequence_count":2,"assembly":"GRCh38"});
        let dest = root.path().join("result.zip");
        let meter = Meter::default();
        write_archive(&dest, &paths, &manifest, &meter, Budget::new(0, 0)).unwrap();
        let original = paths.iter().map(|p| p.metadata().unwrap().len()).sum::<u64>();
        assert_eq!(meter.counts(), (original, original));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(dest.metadata().unwrap().permissions().mode() & 0o777, 0o600);
        }
        let mut zip = ZipArchive::new(File::open(&dest).unwrap()).unwrap();
        assert_eq!(zip.len(), 3);
        for (i, name) in ["R1.fastq", "R2.fastq.gz", MANIFEST].into_iter().enumerate() {
            let mut reader = zip.by_index(i).unwrap();
            assert_eq!(reader.name_raw(), name.as_bytes());
            assert_eq!(reader.unix_mode().unwrap() & 0o777, 0o600);
            assert_eq!(
                reader.compression(),
                if i == 0 {
                    CompressionMethod::Deflated
                } else {
                    CompressionMethod::Stored
                }
            );
            let mut raw = Vec::new();
            reader.read_to_end(&mut raw).unwrap();
            if i < 2 {
                assert_eq!(raw, fs::read(&paths[i]).unwrap());
            } else {
                assert_eq!(serde_json::from_slice::<Value>(&raw).unwrap(), manifest);
                assert!(!String::from_utf8(raw).unwrap().contains("private-"));
            }
        }
    }

    #[test]
    fn readback_rejects_corruption_and_changed_manifest() {
        let root = tempfile::tempdir().unwrap();
        let (paths, manifest) = sample(root.path(), false);
        let dest = root.path().join("result.zip");
        let cancel = CancellationToken::new();
        write_archive(&dest, &paths, &manifest, &Meter::new(cancel.clone()), Budget::new(0, 0)).unwrap();
        let entries = validate(&manifest, 1).unwrap();
        let check = |bytes| {
            verify(
                File::open(&dest).unwrap(),
                &entries,
                bytes,
                &mut [0; 32],
                &Meter::new(cancel.clone()),
            )
        };
        let json = serde_json::to_vec_pretty(&manifest).unwrap();
        let mut changed = json.clone();
        changed[2] ^= 1;
        assert_eq!(check(&changed).unwrap_err().code, ErrorCode::ChecksumFailed);
        let original = fs::read(&dest).unwrap();
        let start = original.windows(json.len()).position(|p| p == json).unwrap();
        let mut file = OpenOptions::new().write(true).open(&dest).unwrap();
        file.seek(SeekFrom::Start(start as u64)).unwrap();
        file.write_all(b"!").unwrap();
        drop(file);
        assert_eq!(check(&json).unwrap_err().code, ErrorCode::ChecksumFailed);
        fs::write(&dest, &original[..original.len() / 2]).unwrap();
        assert_eq!(check(&json).unwrap_err().code, ErrorCode::ChecksumFailed);
    }

    #[test]
    fn refuses_paths_extra_fields_and_wrong_layout() {
        let root = tempfile::tempdir().unwrap();
        let (paths, manifest) = sample(root.path(), false);
        let dest = root.path().join("result.zip");
        for (pointer, bad) in [
            ("/files/0/entry", json!("../private-left.fq")),
            ("/files/0/entry", json!("R2.fastq")),
            ("/files/0/entry", json!("manifest.json")),
            ("/layout", json!("paired")),
            ("/reference", json!({"metadata":"private-left.fq"})),
        ] {
            let mut value = manifest.clone();
            *value.pointer_mut(pointer).unwrap() = bad;
            let error = write_archive(&dest, &paths, &value, &Meter::default(), Budget::new(0, 0)).unwrap_err();
            assert_eq!(error.code, ErrorCode::InvalidInput);
            assert!(!format!("{error:?}").contains("private-left"));
            assert!(!dest.exists());
        }
        let mut extra = manifest.clone();
        extra["files"][0]["path"] = json!("private-left.fq");
        assert!(write_archive(&dest, &paths, &extra, &Meter::default(), Budget::new(0, 0)).is_err());
        assert!(!dest.exists());
    }

    #[test]
    fn aborts_when_input_has_changed_and_never_removes_existing_dest() {
        let root = tempfile::tempdir().unwrap();
        let (paths, manifest) = sample(root.path(), false);
        let dest = root.path().join("result.zip");
        let cancel = CancellationToken::new();
        let mut bytes = fs::read(&paths[0]).unwrap();
        bytes[1] ^= 1;
        fs::write(&paths[0], &bytes).unwrap();
        let error =
            write_archive(&dest, &paths, &manifest, &Meter::new(cancel.clone()), Budget::new(0, 0)).unwrap_err();
        assert_eq!(error.code, ErrorCode::ChecksumFailed);
        assert!(!dest.exists());
        assert_eq!(fs::read(&paths[0]).unwrap(), bytes);
        fs::write(&dest, b"keep").unwrap();
        assert_eq!(
            write_archive(&dest, &paths, &manifest, &Meter::new(cancel.clone()), Budget::new(0, 0))
                .unwrap_err()
                .code,
            ErrorCode::OutputExists
        );
        assert_eq!(fs::read(&dest).unwrap(), b"keep");
    }

    #[test]
    fn zip64_options_are_readable_with_small_synthetic_payload() {
        // Force the same path as >4 GiB reads without a multi-GiB test fixture.
        for method in [CompressionMethod::Deflated, CompressionMethod::Stored] {
            let mut zip = ZipWriter::new(io::Cursor::new(Vec::new()));
            zip.start_file("test", options(method, 1_u64 << 32)).unwrap();
            zip.write_all(b"payload").unwrap();
            let result = zip.finish().unwrap();
            // Local file header's compressed and original lengths must use
            // ZIP64 sentinels, even for this deliberately tiny test payload.
            assert_eq!(&result.get_ref()[18..26], &[0xff; 8]);
            let mut reader = ZipArchive::new(result).unwrap();
            reader.validate_header_consistency().unwrap();
            let mut bytes = Vec::new();
            reader.by_index(0).unwrap().read_to_end(&mut bytes).unwrap();
            assert_eq!(bytes, b"payload");
        }
    }

    #[test]
    fn cancellation_is_observed_between_blocks() {
        struct CancelOnWrite(CancellationToken);
        impl Write for CancelOnWrite {
            fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
                self.0.cancel();
                Ok(buf.len())
            }
            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }
        let cancel = CancellationToken::new();
        let mut source = &b"123456"[..];
        let meter = Meter::new(cancel.clone());
        let error = transfer(&mut source, CancelOnWrite(cancel), 6, "", &mut [0; 2], &meter, true).unwrap_err();
        assert_eq!(meter.counts(), (2, 0));
        assert_eq!(error.code, ErrorCode::JobInterrupted);
        assert_eq!(source, b"3456");
    }
}
