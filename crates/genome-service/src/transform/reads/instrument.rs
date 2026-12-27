// SPDX-License-Identifier: AGPL-3.0-only
//! Opaque instrument files. Only names and filesystem metadata are examined
//! during preview. No signal decoding or conversion. The ZIP contains the
//! original bytes and relative names, so it must be treated as private.
mod recovered;
mod walk;
mod zip_io;
pub(super) use recovered::verify_recovered;
pub(super) use walk::open_fixed;
#[cfg(unix)]
pub(super) use walk::pin_directory;

use super::progress::Meter;
use genome_core::{paths::PathPolicy, AppError, AppResult, ErrorCode};
use serde::Serialize;
use serde_json::Value;
use sha2::{Digest, Sha256};
#[cfg(any(windows, test))]
use std::fs;
use std::{
    collections::BTreeMap,
    fs::File,
    path::{Path, PathBuf},
};
use tokio_util::sync::CancellationToken;

const MAX_VISITED: usize = 100_000;
const MAX_FILES: usize = 40_000;
const MAX_PATH: usize = 240;
const MAX_DEPTH: usize = 12;
const MAX_FILE_BYTES: u64 = 1 << 40;
const MAX_BYTES: u64 = 8 << 40;
const MAX_MANIFEST: usize = 16 << 20;

#[derive(Clone, Debug, Serialize)]
pub(crate) struct Preview {
    pub files: u64,
    pub bytes: u64,
    pub skipped: u64,
    skip_reasons: SkipReasons,
    pub formats: BTreeMap<String, u64>,
    pub fingerprint: String,
    pub estimated_output_bytes: u64,
}

// First exclusion encountered during this scan. A skipped directory is
// counted once, without examining its contents or recording its name.
#[derive(Clone, Debug, Default, Serialize)]
struct SkipReasons {
    hidden: u64,
    links_or_special: u64,
    unsupported: u64,
    excluded: u64,
}

fn invalid() -> AppError {
    AppError::invalid(
        "目录中有不兼容、重复的名称，或超出仪器归档限制",
        "The folder has incompatible or duplicate names, or exceeds instrument archive limits.",
    )
}
fn denied() -> AppError {
    AppError::new(ErrorCode::PathForbidden)
}
fn changed() -> AppError {
    AppError::new(ErrorCode::Conflict).with_messages(
        "原始目录已变化或无法读取，请重新预览",
        "The input folder changed or is unreadable. Preview it again.",
    )
}
fn check(token: &CancellationToken) -> AppResult<()> {
    if token.is_cancelled() {
        Err(AppError::new(ErrorCode::JobInterrupted))
    } else {
        Ok(())
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Stamp {
    volume: u64,
    id: u64,
    modified: u128,
    bytes: u64,
}

impl Stamp {
    fn update(self, digest: &mut Sha256) {
        digest.update(self.volume.to_le_bytes());
        digest.update(self.id.to_le_bytes());
        digest.update(self.modified.to_le_bytes());
        digest.update(self.bytes.to_le_bytes());
    }
}

struct Item {
    relative: String,
    stamp: Stamp,
}

struct Inventory {
    summary: Preview,
    items: Vec<Item>,
}

/// Return the spelling authorised by PathPolicy. Use it both for recursive
/// exclusion checks and for comparing/persisting the selected input folder.
pub(super) fn checked_directory(policy: &PathPolicy, directory: &Path) -> AppResult<PathBuf> {
    walk::checked_directory(policy, directory)
}

pub(crate) fn checked_root(policy: &PathPolicy, root: &Path) -> AppResult<PathBuf> {
    walk::checked_root(policy, root)
}

pub(crate) fn preview(policy: &PathPolicy, root: &Path, cancel: &CancellationToken) -> AppResult<Preview> {
    Ok(walk::scan(policy, root, cancel, |_, _| Ok(()))?.summary)
}

pub(super) fn write_archive(
    policy: &PathPolicy,
    root: &Path,
    dest: &Path,
    fingerprint: &str,
    reference: &Value,
    meter: &Meter,
    low_water_bytes: u64,
) -> AppResult<(Preview, String)> {
    let cancel = &meter.cancel;
    check(cancel)?;
    let canonical = checked_root(policy, root)?;
    let root = canonical.as_path();
    // Publication and the choice of a private, authorised staging folder
    // belong to the caller. Refuse to write into the scanned tree itself.
    if !dest.is_absolute()
        || dest.starts_with(root)
        || fingerprint.len() != 64
        || policy.check_new_file(dest).map_err(|_| denied())? != dest
    {
        return Err(denied());
    }
    let current = walk::scan(policy, root, cancel, |_, _| Ok(()))?;
    if current.summary.fingerprint != fingerprint {
        return Err(changed());
    }
    if current.items.is_empty() {
        return Err(invalid());
    }
    let digest = zip_io::store(policy, root, dest, &current, reference, meter, low_water_bytes)?;
    Ok((current.summary, digest))
}

#[cfg(test)]
mod tests;
