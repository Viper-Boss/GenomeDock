// SPDX-License-Identifier: AGPL-3.0-only
//! Compare the supported regular files under a caller-selected directory
//! with a completed task, without trusting or opening an extracted manifest.
use super::*;
use serde_json::json;

fn mismatch() -> AppError {
    AppError::new(ErrorCode::ChecksumFailed).with_messages(
        "文件内容或相对路径与归档记录不一致，请保留原件并核对解包目录",
        "File contents or relative paths differ from the archive record. Keep the originals and check the extracted folder.",
    )
}

fn unavailable() -> AppError {
    AppError::invalid(
        "原任务缺少有效的目录摘要，请改用 ZIP 成品复查",
        "The original task has no valid inventory digest. Verify the ZIP itself instead.",
    )
}

fn unstable() -> AppError {
    AppError::new(ErrorCode::Conflict).with_messages(
        "解包目录发生变化或无法读取，请确认文件可用后重试",
        "The extracted folder changed or is unreadable. Check file access and try again.",
    )
}

/// v1: domain, count, then tuples of (path length, path, size, SHA-256).
/// Integers are u64 big-endian, paths are UTF-8 with '/' separators and the
/// digest is 32 raw bytes. Sort full paths by byte order, *not* walk order.
pub(super) fn inventory_sha256<'a>(
    inventory: &Inventory,
    digests: impl ExactSizeIterator<Item = &'a str>,
    cancel: &CancellationToken,
) -> AppResult<String> {
    check(cancel)?;
    if inventory.items.len() != digests.len() || inventory.items.is_empty() {
        return Err(mismatch());
    }
    let mut sorted: Vec<_> = inventory.items.iter().zip(digests).collect();
    sorted.sort_unstable_by_key(|(item, _)| item.relative.as_bytes());
    let mut sha = Sha256::new();
    sha.update(b"GenomeDock\0instrument-inventory\0v1\0");
    sha.update((sorted.len() as u64).to_be_bytes());
    for (item, hash) in sorted {
        check(cancel)?;
        let mut bytes = [0u8; 32];
        hex::decode_to_slice(hash, &mut bytes).map_err(|_| mismatch())?;
        sha.update((item.relative.len() as u64).to_be_bytes());
        sha.update(item.relative.as_bytes());
        sha.update(item.stamp.bytes.to_be_bytes());
        sha.update(bytes);
    }
    Ok(hex::encode(sha.finalize()))
}

pub(in crate::transform::reads) fn verify_recovered(
    policy: &PathPolicy,
    root: &Path,
    expected: &Value,
    meter: &Meter,
) -> AppResult<Value> {
    // The shared walker otherwise suggests previewing an archive input.
    compare(policy, root, expected, meter).map_err(|err| match err.code {
        ErrorCode::Conflict => unstable(),
        _ => err,
    })
}

fn compare(policy: &PathPolicy, root: &Path, expected: &Value, meter: &Meter) -> AppResult<Value> {
    let cancel = &meter.cancel;
    check(cancel)?;
    let digest = expected["inventory_sha256"]
        .as_str()
        .filter(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
        .ok_or_else(unavailable)?;
    let count = expected["file_count"]
        .as_u64()
        .filter(|n| (1..=MAX_FILES as u64).contains(n))
        .ok_or_else(unavailable)?;
    let bytes = expected["input_bytes"]
        .as_u64()
        .filter(|n| *n <= MAX_BYTES)
        .ok_or_else(unavailable)?;
    let before = walk::scan(policy, root, cancel, |_, _| Ok(()))?;
    let summary = &before.summary;
    if summary.files != count || summary.bytes != bytes || expected["formats"] != json!(summary.formats) {
        return Err(mismatch());
    }
    meter.recovered(bytes);
    let mut hashes = Vec::with_capacity(before.items.len());
    let mut buffer = vec![0; zip_io::BLOCK];
    let during = walk::scan(policy, root, cancel, |item, file| {
        let old = before.items.get(hashes.len()).ok_or_else(unstable)?;
        if old.relative != item.relative || old.stamp != item.stamp {
            return Err(unstable());
        }
        hashes.push(zip_io::copy_hash(
            file,
            std::io::sink(),
            item.stamp.bytes,
            &mut buffer,
            meter,
            true,
            unstable,
        )?);
        Ok(())
    })?;
    if during.summary.fingerprint != summary.fingerprint {
        return Err(unstable());
    }
    drop(during);
    let actual = inventory_sha256(&before, hashes.iter().map(String::as_str), cancel)?;
    if preview(policy, root, cancel)?.fingerprint != summary.fingerprint {
        return Err(unstable());
    }
    check(cancel)?;
    if !actual.eq_ignore_ascii_case(digest) {
        return Err(mismatch());
    }
    // Skipped directories count once, not once per descendant. A match says
    // nothing about those entries, empty directories or the original run.
    Ok(json!({"files":count, "bytes":bytes, "skipped":summary.skipped}))
}
