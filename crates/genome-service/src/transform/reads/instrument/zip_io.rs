// SPDX-License-Identifier: AGPL-3.0-only
use super::super::zip_space::Budget;
use super::*;
use serde::Deserialize;
use std::io::{self, BufReader, BufWriter, Read, Seek, Write};
use zip::{write::SimpleFileOptions, CompressionMethod, System, ZipArchive, ZipWriter};

pub(super) const BLOCK: usize = 256 << 10;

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

pub(super) fn copy_hash(
    mut input: impl Read,
    mut output: impl Write,
    mut remaining: u64,
    buffer: &mut [u8],
    meter: &Meter,
    payload: bool,
    error: fn() -> AppError,
) -> AppResult<String> {
    let mut sha = Sha256::new();
    loop {
        check(&meter.cancel)?;
        let n = match input.read(buffer) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(_) => return Err(error()),
        };
        remaining = remaining.checked_sub(n as u64).ok_or_else(error)?;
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
            || copy_hash(reader, io::sink(), size, buffer, meter, receipt.is_some(), corrupt)? != sha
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
) -> AppResult<String> {
    verify_reference(reference)?;
    let cancel = &meter.cancel;
    let budget = Budget::new(low_water_bytes, current.summary.estimated_output_bytes);
    let mut digest = None;
    budget.stage(dest, |file| {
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
            let name = format!("data/{}", item.relative);
            let bytes = item.stamp.bytes;
            writer.start_file(&name, options(&name, bytes)).map_err(failed)?;
            let sha256 = copy_hash(source, &mut writer, bytes, &mut buffer, meter, true, changed)?;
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
        writer
            .start_file("manifest.json", options("manifest.json", json.len() as u64))
            .map_err(failed)?;
        writer.write_all(&json).map_err(failed)?;
        let mut buffer_out = writer.finish().map_err(failed)?;
        buffer_out.flush().map_err(failed)?;
        let mut file = buffer_out.into_inner().map_err(failed)?.finish()?;
        file.rewind().map_err(failed)?;
        verify(file, current, &receipts, &json, &mut buffer, meter)?;
        if preview(policy, root, cancel)?.fingerprint != current.summary.fingerprint {
            return Err(changed());
        }
        // Commit the exact names and byte digests checked by verify(). Keep this
        // aggregate in the task record only; the ZIP and manifest are unchanged.
        digest = Some(recovered::inventory_sha256(
            current,
            receipts.iter().map(|r| r.sha256.as_str()),
            cancel,
        )?);
        check(cancel)
    })?;
    digest.ok_or_else(corrupt)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn output_volume_probe_refuses_an_unreachable_reserve_before_creating_a_file() {
        let temp = tempfile::tempdir().unwrap();
        let dir = genome_core::paths::canonical(temp.path()).unwrap();
        let root = dir.join("instrument");
        fs::create_dir(&root).unwrap();
        let path = root.join("raw.pod5");
        fs::write(&path, b"original").unwrap();
        let dest = dir.join("unwritten.zip");
        let policy = PathPolicy::new(vec![dir], false);
        let meter = Meter::default();
        let inventory = walk::scan(&policy, &root, &meter.cancel, |_, _| Ok(())).unwrap();
        // Exercise the real OS quota probe without allocating any large files.
        let error = store(&policy, &root, &dest, &inventory, &Value::Null, &meter, u64::MAX).unwrap_err();
        assert_eq!(error.code, ErrorCode::DiskSpaceLow);
        assert_eq!(meter.counts(), (0, 0));
        assert_eq!(fs::read(path).unwrap(), b"original");
        assert!(!dest.exists());
    }
}
