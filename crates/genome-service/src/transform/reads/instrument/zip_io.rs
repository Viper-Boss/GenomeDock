// SPDX-License-Identifier: AGPL-3.0-only
use super::*;
use serde::Deserialize;
use std::io::{self, BufReader, BufWriter, Read, Seek, Write};
use zip::{write::SimpleFileOptions, CompressionMethod, System, ZipArchive, ZipWriter};

const BLOCK: usize = 256 << 10;
const INTERVAL: u64 = 64 << 20;

#[derive(Serialize)]
struct Receipt {
    index: usize,
    bytes: u64,
    sha256: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Reference<'a> {
    sha256: &'a str,
    sequence_count: u64,
    bases: u64,
    assembly: Option<&'a str>,
}

fn verify_reference(value: &Value) -> AppResult<()> {
    if !value.is_null() {
        let r = Reference::deserialize(value).map_err(|_| invalid())?;
        if r.sequence_count == 0
            || r.bases == 0
            || !matches!(r.assembly, None | Some("GRCh37" | "GRCh38"))
            || r.sha256.len() != 64
            || !r
                .sha256
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        {
            return Err(invalid());
        }
    }
    Ok(())
}

fn failed<T>(_: T) -> AppError {
    AppError::new(ErrorCode::Internal).with_messages(
        "归档写入失败，请检查空间与目录权限",
        "Cannot write archive. Check storage space and permissions.",
    )
}

fn corrupt() -> AppError {
    AppError::new(ErrorCode::ChecksumFailed)
}

fn method(name: &str) -> CompressionMethod {
    match walk::format(name) {
        Some("bcl" | "slow5" | "fast5") => CompressionMethod::Deflated,
        _ => CompressionMethod::Stored,
    }
}

fn options(name: &str, bytes: u64) -> SimpleFileOptions {
    let compression = method(name);
    SimpleFileOptions::default()
        .system(System::Unix)
        .unix_permissions(0o600)
        .compression_method(compression)
        .compression_level((compression == CompressionMethod::Deflated).then_some(1))
        .large_file(bytes >= (3_u64 << 30))
}

struct Budget<'a> {
    dir: &'a Path,
    reserve: u64,
    until_check: u64,
}

impl Budget<'_> {
    fn consume(&mut self, bytes: u64) -> AppResult<()> {
        if bytes > self.until_check {
            // Include buffered writes, deflate overhead and the central directory.
            let needed = self.reserve.saturating_add(INTERVAL * 2);
            if crate::volume_space(self.dir).is_some_and(|(_, free)| free < needed) {
                return Err(AppError::new(ErrorCode::DiskSpaceLow));
            }
            self.until_check = INTERVAL;
        }
        self.until_check -= bytes;
        Ok(())
    }
}

fn copy_hash(
    mut input: impl Read,
    mut output: impl Write,
    mut remaining: u64,
    buffer: &mut [u8],
    meter: &Meter,
    payload: bool,
    mut budget: Option<&mut Budget<'_>>,
) -> AppResult<String> {
    let mut sha = Sha256::new();
    let error = if budget.is_some() { changed } else { corrupt };
    loop {
        check(&meter.cancel)?;
        let n = match input.read(buffer) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(_) => return Err(error()),
        };
        remaining = remaining.checked_sub(n as u64).ok_or_else(error)?;
        if let Some(b) = &mut budget {
            b.consume(n as u64)?;
        }
        sha.update(&buffer[..n]);
        output.write_all(&buffer[..n]).map_err(failed)?;
        if payload {
            meter.advance(n);
        }
    }
    if remaining != 0 {
        return Err(error());
    }
    Ok(hex::encode(sha.finalize()))
}

fn verify(
    file: File,
    inventory: &Inventory,
    receipts: &[Receipt],
    json: &[u8],
    buffer: &mut [u8],
    meter: &Meter,
) -> AppResult<()> {
    let cancel = &meter.cancel;
    check(cancel)?;
    meter.read_back();
    let mut archive = ZipArchive::new(BufReader::with_capacity(BLOCK, file)).map_err(|_| corrupt())?;
    if archive.len() != inventory.items.len() + 1 || receipts.len() != inventory.items.len() {
        return Err(corrupt());
    }
    archive.validate_header_consistency().map_err(|_| corrupt())?;
    for (i, receipt) in receipts.iter().map(Some).chain(std::iter::once(None)).enumerate() {
        check(cancel)?;
        let (name, size, sha) = if let Some(receipt) = receipt {
            let item = &inventory.items[i];
            (
                format!("data/{}", item.relative),
                item.stamp.bytes,
                receipt.sha256.clone(),
            )
        } else {
            (
                String::from("manifest.json"),
                json.len() as u64,
                hex::encode(Sha256::digest(json)),
            )
        };
        let reader = archive.by_index(i).map_err(|_| corrupt())?;
        if !reader.is_file()
            || reader.encrypted()
            || reader.size() != size
            || reader.name_raw() != name.as_bytes()
            || reader.unix_mode().map(|m| m & 0o777) != Some(0o600)
            || reader.compression() != method(&name)
            || copy_hash(reader, io::sink(), size, buffer, meter, receipt.is_some(), None)? != sha
        {
            return Err(corrupt());
        }
    }
    Ok(())
}

pub(super) fn store(
    policy: &PathPolicy,
    root: &Path,
    dest: &Path,
    current: &Inventory,
    reference: &Value,
    meter: &Meter,
    low_water_bytes: u64,
) -> AppResult<()> {
    verify_reference(reference)?;
    let cancel = &meter.cancel;
    let parent = dest.parent().ok_or_else(denied)?;
    let mut budget = Budget {
        dir: parent,
        reserve: low_water_bytes,
        until_check: 0,
    };
    if crate::volume_space(parent)
        .is_some_and(|(_, free)| free < current.summary.estimated_output_bytes.saturating_add(low_water_bytes))
    {
        return Err(AppError::new(ErrorCode::DiskSpaceLow));
    }
    let mut options_open = File::options();
    options_open.read(true).write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options_open.mode(0o600);
    }
    let file = options_open.open(dest).map_err(|e| {
        if e.kind() == io::ErrorKind::AlreadyExists {
            AppError::new(ErrorCode::OutputExists)
        } else {
            failed(e)
        }
    })?;
    let result = (|| {
        meter.archive(current.summary.bytes);
        let mut writer = ZipWriter::new(BufWriter::with_capacity(BLOCK, file));
        let mut buffer = vec![0; BLOCK];
        let mut receipts = Vec::with_capacity(current.items.len());
        let written = walk::scan(policy, root, cancel, |item, source| {
            let index = receipts.len();
            let expected = current.items.get(index).ok_or_else(changed)?;
            if expected.relative != item.relative || expected.stamp != item.stamp {
                return Err(changed());
            }
            budget.consume(1024)?;
            let name = format!("data/{}", item.relative);
            let bytes = item.stamp.bytes;
            writer.start_file(&name, options(&name, bytes)).map_err(failed)?;
            let sha256 = copy_hash(source, &mut writer, bytes, &mut buffer, meter, true, Some(&mut budget))?;
            receipts.push(Receipt { index, bytes, sha256 });
            Ok(())
        })?;
        if written.summary.fingerprint != current.summary.fingerprint {
            return Err(changed());
        }
        drop(written);
        check(cancel)?;
        #[derive(Serialize)]
        struct Manifest<'a> {
            schema: u8,
            layout: &'static str,
            files: &'a [Receipt],
            reference: &'a Value,
        }
        let json = serde_json::to_vec(&Manifest {
            schema: 1,
            layout: "instrument",
            files: &receipts,
            reference,
        })
        .map_err(|_| invalid())?;
        if json.len() > MAX_MANIFEST {
            return Err(invalid());
        }
        budget.consume(json.len() as u64)?;
        writer
            .start_file("manifest.json", options("manifest.json", json.len() as u64))
            .map_err(failed)?;
        writer.write_all(&json).map_err(failed)?;
        let mut buffer_out = writer.finish().map_err(failed)?;
        buffer_out.flush().map_err(failed)?;
        let mut file = buffer_out.into_inner().map_err(failed)?;
        file.sync_all().map_err(failed)?;
        file.rewind().map_err(failed)?;
        verify(file, current, &receipts, &json, &mut buffer, meter)?;
        if preview(policy, root, cancel)?.fingerprint != current.summary.fingerprint {
            return Err(changed());
        }
        check(cancel)
    })();
    if result.is_err() {
        let _ = fs::remove_file(dest);
    }
    result
}
