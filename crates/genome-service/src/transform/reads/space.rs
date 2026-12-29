// SPDX-License-Identifier: AGPL-3.0-only
//! Read-only snapshots of the selected archive destinations. No job planning,
//! directory walks, tool probes, input decoding or reservation of disk space.
use super::{archive_output_directory, estimate_payload, zip_space};
use crate::settings::{StorageSettings, KEY_STORAGE};
use crate::{jobs::output_directory, App};
use genome_core::{model::JobKind, AppError, AppResult, ErrorCode};
use rusqlite::{Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::Semaphore;
use tokio_util::sync::CancellationToken;

const MAX_SAFE: u64 = (1 << 53) - 1;
const MAX_ROWS: usize = 12;
static PROBES: Semaphore = Semaphore::const_new(4);

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    items: Vec<Item>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Item {
    kind: JobKind,
    file_id: Option<String>,
    second_file_id: Option<String>,
    reference_id: Option<String>,
    output_dir: Option<String>,
    estimated_output_bytes: Option<u64>,
}

#[derive(Serialize)]
pub struct Snapshot {
    low_water_bytes: u64,
    groups: Vec<Group>,
}

#[derive(Serialize)]
struct Group {
    rows: Vec<usize>,
    available_bytes: Option<u64>,
    needed_bytes: u64,
    shortfall_bytes: Option<u64>,
    grouped: bool,
}

fn invalid() -> AppError {
    AppError::new(ErrorCode::InvalidInput)
}
fn denied() -> AppError {
    AppError::new(ErrorCode::PathForbidden)
}
fn limited() -> AppError {
    AppError::new(ErrorCode::RateLimited)
}
fn checked(n: u64) -> AppResult<u64> {
    (n <= MAX_SAFE).then_some(n).ok_or_else(invalid)
}

impl Request {
    fn validate(&self) -> AppResult<()> {
        if !(1..=MAX_ROWS).contains(&self.items.len()) {
            return Err(invalid());
        }
        for item in &self.items {
            for id in [&item.file_id, &item.second_file_id, &item.reference_id]
                .into_iter()
                .flatten()
            {
                if !(1..=128).contains(&id.len())
                    || !id
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
                {
                    return Err(invalid());
                }
            }
            if item
                .output_dir
                .as_ref()
                .is_some_and(|s| s.len() > 4096 || s.contains('\0'))
                || (self.items.len() > 1 && item.kind != JobKind::ReadsZip)
            {
                return Err(invalid());
            }
            match item.kind {
                JobKind::ReadsZip | JobKind::ReadsCram => {
                    if item.file_id.is_none() || item.estimated_output_bytes.is_some() {
                        return Err(invalid());
                    }
                    if item.file_id == item.second_file_id {
                        return Err(AppError::new(ErrorCode::SameFile));
                    }
                    if item.kind == JobKind::ReadsCram && item.reference_id.is_none() {
                        return Err(AppError::new(ErrorCode::ReferenceMissing));
                    }
                }
                JobKind::InstrumentZip
                    if item.output_dir.as_ref().is_some_and(|d| !d.trim().is_empty())
                        && matches!(item.estimated_output_bytes, Some(1..=MAX_SAFE))
                        && item.file_id.is_none()
                        && item.second_file_id.is_none()
                        && item.reference_id.is_none() => {}
                _ => return Err(invalid()),
            }
        }
        Ok(())
    }
}

// Only the required registry columns. In particular, no headers, paths
// supplied as file IDs, analysis results or input file access.
struct Source {
    path: PathBuf,
    bytes: u64,
    gzip: bool,
}
fn source(db: &Connection, id: &str) -> AppResult<Source> {
    let (path, format, bytes): (String, String, u64) = db
        .query_row(
            "SELECT canonical_path, format, byte_size FROM files WHERE id=?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()
        .map_err(|_| invalid())?
        .ok_or_else(AppError::not_found)?;
    if bytes == 0 || !matches!(format.as_str(), "fastq" | "fastq_gz") {
        return Err(AppError::new(ErrorCode::FormatUnsupported));
    }
    Ok(Source {
        path: path.into(),
        bytes: checked(bytes)?,
        gzip: format == "fastq_gz",
    })
}
struct Target {
    directory: PathBuf,
    sizes: Vec<(u64, bool)>,
    reference: Option<PathBuf>,
    cram: bool,
    instrument: Option<u64>,
}

// Do not use an unauthorised path (including an absent one) as a filesystem
// probe. A Windows spelling variant still has to pass the canonical policy
// check in archive_output_directory before the capacity query.
fn permitted(app: &App, path: &Path) -> AppResult<()> {
    if !path.is_absolute() || path.components().any(|part| part == std::path::Component::ParentDir) {
        return Err(denied());
    }
    #[cfg(windows)]
    {
        let under = |root: &PathBuf| {
            let mut parts = path.components();
            root.components().all(|p| {
                parts
                    .next()
                    .is_some_and(|part| part.as_os_str().eq_ignore_ascii_case(p.as_os_str()))
            })
        };
        if app.policy.excluded.iter().any(under) || (!app.policy.allow_any && !app.policy.roots.iter().any(under)) {
            return Err(denied());
        }
        Ok(())
    }
    #[cfg(unix)]
    app.policy.check_resolved(path)
}

fn registry(db: &Connection, item: Item, storage: &StorageSettings, app: &App) -> AppResult<Target> {
    let mut reads = Vec::new();
    for id in [item.file_id, item.second_file_id].into_iter().flatten() {
        let read = source(db, &id)?;
        permitted(app, &read.path)?;
        app.policy.check_resolved(&read.path)?;
        reads.push(read);
    }
    let directory = if let Some(first) = reads.first() {
        output_directory(item.output_dir.as_deref(), storage, &first.path)
    } else {
        item.output_dir.ok_or_else(invalid)?.into()
    };
    permitted(app, &directory)?;
    let cram = item.kind == JobKind::ReadsCram;
    let reference = if let Some(id) = item.reference_id {
        let (path, status, len): (String, String, u64) = db
            .query_row(
                "SELECT fasta_path,validation_status,total_length FROM reference_genomes WHERE id=?1",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()
            .map_err(|_| invalid())?
            .ok_or_else(AppError::not_found)?;
        if status != "verified" || (cram && !(1..=4_000_000_000).contains(&len)) {
            return Err(AppError::new(ErrorCode::ReferenceMismatch));
        }
        let path = PathBuf::from(path);
        permitted(app, &path)?;
        app.policy.check_resolved(&path)?;
        Some(path)
    } else {
        None
    };
    Ok(Target {
        directory,
        sizes: reads.into_iter().map(|r| (r.bytes, r.gzip)).collect(),
        cram,
        reference,
        instrument: item.estimated_output_bytes,
    })
}

#[cfg(unix)]
mod platform {
    use super::*;
    use std::os::unix::fs::MetadataExt;
    pub(super) type Volume = u64;
    pub(super) fn local(path: &Path) -> AppResult<()> {
        if !path.is_absolute() || path.as_os_str().as_encoded_bytes().starts_with(b"//") {
            return Err(denied());
        }
        Ok(())
    }
    pub(super) fn probe(dir: &Path) -> AppResult<(Option<Volume>, Option<u64>)> {
        let pinned = super::super::instrument::pin_directory(dir)?;
        let device = pinned.metadata()?.dev();
        let available = rustix::fs::fstatvfs(&pinned).ok().and_then(zip_space::available_from);
        Ok(((device != 0).then_some(device), available))
    }
}

#[cfg(windows)]
mod platform {
    use super::*;
    use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
    use std::path::{Component, Prefix};
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetDriveTypeW(root: *const u16) -> u32;
        fn GetVolumeNameForVolumeMountPointW(root: *const u16, name: *mut u16, length: u32) -> i32;
    }
    // Local only. Reject device/UNC paths before making any filesystem calls.
    fn root(path: &Path) -> AppResult<[u16; 4]> {
        let mut parts = path.components();
        let Some(Component::Prefix(prefix)) = parts.next() else {
            return Err(denied());
        };
        let Prefix::Disk(letter) = prefix.kind() else {
            return Err(denied());
        };
        if parts.next() != Some(Component::RootDir) {
            return Err(denied());
        }
        Ok([letter as u16, 58, 92, 0])
    }
    pub(super) fn local(path: &Path) -> AppResult<()> {
        let root = root(path)?;
        // SAFETY: root is a complete NUL-terminated drive root for the duration of the call.
        if !matches!(unsafe { GetDriveTypeW(root.as_ptr()) }, 2 | 3 | 5 | 6) {
            return Err(denied());
        }
        Ok(())
    }
    // Only used to partition one response. Drive letters and serial numbers can alias.
    pub(super) type Volume = [u16; 50];
    pub(super) fn probe(dir: &Path) -> AppResult<(Option<Volume>, Option<u64>)> {
        let mut pins = Vec::new();
        for ancestor in dir.ancestors().collect::<Vec<_>>().into_iter().rev() {
            // FILE_READ_ATTRIBUTES, no FILE_SHARE_DELETE, open the reparse point itself.
            let handle = std::fs::File::options()
                .access_mode(0x80)
                .share_mode(3)
                .custom_flags(0x0020_0000 | 0x0200_0000)
                .open(ancestor)
                .map_err(|_| denied())?;
            let meta = handle.metadata()?;
            if !meta.is_dir() || meta.file_attributes() & 0x400 != 0 {
                return Err(denied());
            }
            pins.push(handle);
        }
        let root = root(dir)?;
        let mut name = [0; 50];
        // SAFETY: root is NUL-terminated and name is writable for the supplied UTF-16 length.
        let ok = unsafe { GetVolumeNameForVolumeMountPointW(root.as_ptr(), name.as_mut_ptr(), name.len() as u32) };
        Ok(((ok != 0 && name[0] != 0).then_some(name), zip_space::available(dir)))
    }
}

/// Admission and execution use the same destination-specific query as the
/// optional preview. A refreshed disk list can miss bind mounts and quotas.
pub(crate) async fn check_budget(app: &App, dir: &Path, needed: u64) -> AppResult<()> {
    let reserve = app.get_setting::<StorageSettings>(KEY_STORAGE).await?.low_water_bytes;
    let directory = dir.to_path_buf();
    let free = tokio::task::spawn_blocking(move || {
        platform::local(&directory)?;
        platform::probe(&directory).map(|(_, free)| free)
    })
    .await
    .map_err(|_| AppError::new(ErrorCode::Internal))?
    .map_err(|e| AppError::new(e.code))?;
    // Missing capacity is not positive evidence of a shortfall. ZIP and FASTQ
    // writers still retry probes and propagate real disk errors.
    if free.is_some_and(|n| n < needed.saturating_add(reserve)) {
        return Err(AppError::new(ErrorCode::DiskSpaceLow));
    }
    Ok(())
}

struct Reading {
    volume: Option<platform::Volume>,
    available: Option<u64>,
    needed: u64,
}
impl Target {
    fn measure(self, app: &App) -> AppResult<Reading> {
        platform::local(&self.directory)?;
        let folder = archive_output_directory(app, &self.directory)?;
        // Check the staging path without accepting a user filename. Creation
        // will also validate the actual output and any companion index.
        super::check_output_length(&folder.join(if self.cram { "x.cram" } else { "x.zip" }), self.cram)?;
        let mut reference_bytes = 0;
        if let Some(path) = self.reference.filter(|_| self.cram) {
            // A reference imported from .fa.gz can have a registry byte count
            // for the original download. Estimate from the decoded FASTA on disk.
            platform::local(&path)?;
            super::archive_directory(app, path.parent().ok_or_else(denied)?)?;
            let meta = path.symlink_metadata()?;
            if !meta.is_file() || meta.len() == 0 {
                return Err(AppError::new(ErrorCode::ReferenceMismatch));
            }
            reference_bytes = meta.len();
        }
        let needed = self
            .instrument
            .unwrap_or_else(|| estimate_payload(self.sizes.into_iter(), self.cram, reference_bytes));
        let (volume, available) = platform::probe(&folder)?;
        Ok(Reading {
            volume,
            available,
            needed,
        })
    }
}

fn combine(measures: Vec<Reading>, low_water_bytes: u64) -> AppResult<Snapshot> {
    let mut groups = Vec::<Group>::new();
    let mut volumes = Vec::new();
    for (i, reading) in measures.into_iter().enumerate() {
        let available = reading.available.filter(|n| *n <= MAX_SAFE);
        let existing = reading
            .volume
            .and_then(|id| volumes.iter().position(|v| *v == Some(id)));
        if let Some(index) = existing {
            let group = &mut groups[index];
            group.rows.push(i);
            group.available_bytes = group.available_bytes.zip(available).map(|(x, y)| x.min(y));
            group.needed_bytes = checked(group.needed_bytes.saturating_add(reading.needed))?;
        } else {
            volumes.push(reading.volume);
            groups.push(Group {
                rows: vec![i],
                available_bytes: available,
                needed_bytes: checked(reading.needed)?,
                shortfall_bytes: None,
                grouped: reading.volume.is_some(),
            });
        }
    }
    for group in &mut groups {
        let required = checked(group.needed_bytes.saturating_add(low_water_bytes))?;
        group.shortfall_bytes = group.available_bytes.map(|free| required.saturating_sub(free));
    }
    Ok(Snapshot {
        low_water_bytes,
        groups,
    })
}

pub async fn archive_space(app: &Arc<App>, request: Request) -> AppResult<Snapshot> {
    request.validate()?;
    // Release the SQLite worker before consulting potentially slow mounts.
    // Keep a permit until blocking I/O actually returns, even after cancellation.
    let permit = PROBES.try_acquire().map_err(|_| limited())?;
    let owner = Arc::clone(app);
    let (reserve, targets) = app
        .db
        .call(move |db| {
            let storage: StorageSettings = genome_storage::settings::get_or_default(db, KEY_STORAGE)?;
            let reserve = checked(storage.low_water_bytes)?;
            let targets = request
                .items
                .into_iter()
                .map(|i| registry(db, i, &storage, &owner))
                .collect::<AppResult<Vec<_>>>()?;
            Ok((reserve, targets))
        })
        .await
        .map_err(|e| AppError::new(e.code))?;
    let owner = Arc::clone(app);
    let cancel = CancellationToken::new();
    let _on_disconnect = cancel.clone().drop_guard();
    let task = tokio::task::spawn_blocking(move || {
        let _permit = permit;
        let mut readings = Vec::new();
        for target in targets {
            if cancel.is_cancelled() {
                return Err(limited());
            }
            readings.push(target.measure(&owner)?);
        }
        combine(readings, reserve)
    });
    tokio::time::timeout(Duration::from_secs(8), task)
        .await
        .map_err(|_| limited())?
        .map_err(|_| AppError::new(ErrorCode::Internal))?
        .map_err(|e| AppError::new(e.code))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn reading(id: Option<u16>, available: Option<u64>, needed: u64) -> Reading {
        #[cfg(windows)]
        let volume = id.map(|v| [v; 50]);
        #[cfg(unix)]
        let volume = id.map(u64::from);
        Reading {
            volume,
            available,
            needed,
        }
    }

    #[test]
    fn same_volume_uses_least_free_and_one_reserve() {
        let result = combine(
            vec![
                reading(Some(1), Some(100), 60),
                reading(Some(2), Some(60), 50),
                reading(Some(1), Some(85), 30),
            ],
            10,
        )
        .unwrap();
        assert_eq!(result.groups.len(), 2);
        assert_eq!(result.groups[0].rows, [0, 2]);
        assert!(result.groups[0].grouped);
        assert_eq!(result.groups[0].available_bytes, Some(85));
        assert_eq!(result.groups[0].needed_bytes, 90);
        assert_eq!(result.groups[0].shortfall_bytes, Some(15));
        assert_eq!(result.groups[1].shortfall_bytes, Some(0));
    }
    #[test]
    fn unknown_volume_or_capacity_is_not_assumed_independent_or_sufficient() {
        let result = combine(
            vec![
                reading(None, None, 100),
                reading(None, Some(20), 45),
                reading(Some(1), Some(30), 10),
                reading(Some(1), None, 15),
                reading(Some(2), Some(MAX_SAFE + 1), 100),
            ],
            5,
        )
        .unwrap();
        assert_eq!(result.groups.len(), 4);
        assert!(!result.groups[0].grouped);
        assert!(!result.groups[1].grouped);
        assert_eq!(result.groups[1].shortfall_bytes, Some(30));
        for i in [0, 2, 3] {
            assert!(result.groups[i].available_bytes.is_none());
            assert!(result.groups[i].shortfall_bytes.is_none());
        }
        assert_eq!(result.groups[2].needed_bytes, 25);
        assert!(combine(vec![reading(None, None, MAX_SAFE)], 1).is_err());
        assert!(combine(vec![reading(Some(2), None, MAX_SAFE), reading(Some(2), None, 1)], 0).is_err());
    }
    #[test]
    fn invalid_combinations_fail_before_disk_io() {
        let zip = json!({"kind":"reads_zip","file_id":"r1"});
        let instrument = json!({"kind":"instrument_zip","output_dir":"D:/out","estimated_output_bytes":100});
        let valid = |items| {
            serde_json::from_value::<Request>(json!({"items":items}))
                .unwrap()
                .validate()
                .is_ok()
        };
        assert!(valid(json!(vec![zip.clone(); MAX_ROWS])));
        assert!(!valid(json!(vec![zip.clone(); MAX_ROWS + 1])));
        assert!(!valid(json!([])));
        assert!(!valid(json!([zip, instrument])));
        for row in [
            json!({"kind":"reads_zip","file_id":"../file"}),
            json!({"kind":"reads_zip","file_id":"r","second_file_id":"r"}),
            json!({"kind":"reads_zip","file_id":"r","estimated_output_bytes":1}),
            json!({"kind":"reads_cram","file_id":"r"}),
            json!({"kind":"reads_cram","file_id":"r","reference_id":"s","output_dir":"x".repeat(4097)}),
            json!({"kind":"instrument_zip","estimated_output_bytes":1}),
            json!({"kind":"instrument_zip","output_dir":"x","estimated_output_bytes":0}),
            json!({"kind":"instrument_zip","output_dir":"x","estimated_output_bytes":MAX_SAFE+1}),
            json!({"kind":"instrument_zip","output_dir":"x","estimated_output_bytes":1,"file_id":"r"}),
            json!({"kind":"pack_verify"}),
        ] {
            assert!(!valid(json!([row])));
        }
    }
    #[test]
    fn default_destination_matches_jobs() {
        let mut storage = StorageSettings::default();
        let source = Path::new("r1-dir").join("input.fastq");
        assert_eq!(output_directory(None, &storage, &source), Path::new("r1-dir"));
        storage.output_dir = "default".into();
        assert_eq!(output_directory(Some("  "), &storage, &source), Path::new("default"));
        assert_eq!(output_directory(Some("picked"), &storage, &source), Path::new("picked"));
    }
}
