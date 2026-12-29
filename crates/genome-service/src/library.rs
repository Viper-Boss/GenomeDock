// SPDX-License-Identifier: AGPL-3.0-only
//! One-shot, read-only inventory. The registry is the only source of paths.
//! Results describe recorded evidence, not a fresh hash or independent backups.

use crate::{files, App};
use genome_core::format::FileFormat;
use genome_core::paths::PathPolicy;
use genome_core::{AppError, AppResult, ErrorCode};
use genome_storage::files::ReviewInput;
use serde::Serialize;
use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::Ordering;

const MAX_ENTRIES: u32 = 10_000;

#[derive(Debug, Serialize, PartialEq, Eq, Clone, Copy)]
#[serde(rename_all = "snake_case")]
pub enum Access {
    Available,
    Changed,
    Missing,
    Unavailable,
}

#[derive(Debug, Serialize)]
pub struct Item {
    pub id: String,
    pub name: String,
    pub format: FileFormat,
    pub bytes: u64,
    pub access: Access,
    pub has_digest: bool,
    pub same_group: Option<usize>,
    pub size_group: Option<usize>,
    pub extension_mismatch: bool,
    pub quickcheck_failed: bool,
    pub checksum_conflict: bool,
}

#[derive(Debug, Serialize)]
pub struct Overview {
    pub checked_at: String,
    pub items: Vec<Item>,
}

fn availability(policy: &PathPolicy, file: &ReviewInput) -> Access {
    match files::registered_meta(policy, Path::new(&file.path)) {
        Err(e) if e.code == ErrorCode::NotFound => Access::Missing,
        Err(_) => Access::Unavailable,
        Ok(meta) if meta.len() != file.bytes || files::mtime(&meta) != file.mtime => Access::Changed,
        Ok(_) if file.mtime.is_none() => Access::Unavailable,
        Ok(_) => Access::Available,
    }
}

fn digest(input: Option<String>) -> Option<String> {
    input
        .filter(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
        .map(|s| s.to_ascii_lowercase())
}

// Group numbers are local to this snapshot. Never send the digest, a
// fingerprint derived from it, full path, timestamps or sample information.
fn summarize(
    inputs: Vec<ReviewInput>,
    mut inspect: impl FnMut(&ReviewInput) -> AppResult<Access>,
) -> AppResult<Overview> {
    let mut sizes = HashMap::<u64, Vec<usize>>::new();
    let mut hashes = HashMap::<(u64, String), Vec<usize>>::new();
    let mut items = Vec::with_capacity(inputs.len());
    for f in inputs {
        let access = inspect(&f)?;
        let index = items.len();
        let sha = digest(f.sha256).filter(|_| !f.checksum_conflict);
        let eligible = access == Access::Available;
        let has_digest = eligible && sha.is_some();
        if eligible {
            sizes.entry(f.bytes).or_default().push(index);
            if let Some(sha) = sha {
                hashes.entry((f.bytes, sha)).or_default().push(index);
            }
        }
        items.push(Item {
            id: f.id,
            name: f.name,
            format: f.format,
            bytes: f.bytes,
            access,
            has_digest,
            same_group: None,
            size_group: None,
            extension_mismatch: f.extension_mismatch,
            quickcheck_failed: eligible && f.quickcheck_failed,
            checksum_conflict: f.checksum_conflict,
        });
    }
    // Number groups by first member, not random HashMap iteration order.
    let mut equal: Vec<_> = hashes.into_values().filter(|g| g.len() > 1).collect();
    equal.sort_unstable_by_key(|g| g[0]);
    for (i, group) in equal.into_iter().enumerate() {
        for j in group {
            items[j].same_group = Some(i + 1);
        }
    }
    // Two known but different hashes never form a candidate by themselves.
    // Include known members when a third member still needs a measurement.
    let mut possible: Vec<_> = sizes
        .into_values()
        .filter(|g| g.len() > 1 && g.iter().any(|&j| !items[j].has_digest))
        .collect();
    possible.sort_unstable_by_key(|g| g[0]);
    for (i, group) in possible.into_iter().enumerate() {
        for j in group {
            items[j].size_group = Some(i + 1);
        }
    }
    Ok(Overview {
        checked_at: genome_storage::now(),
        items,
    })
}

pub async fn check(app: &App) -> AppResult<Overview> {
    // A slow NAS must not block the async runtime, the DB connection or
    // accumulate concurrent scans after the user closes the panel.
    let slot = app
        .library_slot
        .clone()
        .try_lock_owned()
        .map_err(|_| AppError::new(ErrorCode::RateLimited))?;
    let revision = app.library_revision.load(Ordering::Acquire);
    let inputs = app
        .db
        .call(|c| genome_storage::files::review_inputs(c, MAX_ENTRIES + 1))
        .await
        .map_err(|_| AppError::new(ErrorCode::Internal))?;
    if inputs.len() > MAX_ENTRIES as usize {
        return Err(AppError::invalid(
            "文件库体检最多支持一万份登记",
            "Review supports up to 10,000 registrations",
        ));
    }
    let policy = app.policy.clone();
    let cancel = app.shutdown.child_token();
    let _guard = cancel.clone().drop_guard();
    let result = tokio::task::spawn_blocking(move || {
        let _slot = slot;
        summarize(inputs, |file| {
            if cancel.is_cancelled() {
                return Err(AppError::new(ErrorCode::JobInterrupted));
            }
            Ok(availability(&policy, file))
        })
    })
    .await
    .map_err(|_| AppError::new(ErrorCode::Internal))??;
    if app.library_revision.load(Ordering::Acquire) != revision {
        return Err(AppError::new(ErrorCode::Conflict));
    }
    Ok(result)
}
