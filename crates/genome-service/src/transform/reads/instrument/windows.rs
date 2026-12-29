// SPDX-License-Identifier: AGPL-3.0-only
use super::*;
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use winapi_util::file::{information, typ};

const REPARSE_POINT: u32 = 0x400;
const HIDDEN_OR_SYSTEM: u32 = 0x2 | 0x4;
const BACKUP_SEMANTICS: u32 = 0x0200_0000;
const OPEN_REPARSE_POINT: u32 = 0x0020_0000;

/// Reject explicit network, device and verbatim prefixes *before* any
/// filesystem call. Check every ancestor in order so a local-looking
/// junction cannot silently redirect the walk before canonicalisation.
pub(super) fn local_path(path: &Path) -> AppResult<()> {
    use std::path::{Component, Prefix};
    let mut components = path.components();
    if !matches!(components.next(), Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::Disk(_)))
        || !matches!(components.next(), Some(Component::RootDir))
    {
        return Err(denied());
    }
    for part in components {
        let Component::Normal(segment) = part else {
            return Err(denied());
        };
        let name = segment.to_str().ok_or_else(denied)?;
        if name.contains(':') || name.ends_with(['.', ' ']) {
            return Err(denied());
        }
    }
    let mut current = PathBuf::new();
    for part in path.components() {
        current.push(part);
        if let Component::Normal(_) = part {
            let meta = fs::symlink_metadata(&current).map_err(|e| {
                if e.kind() == std::io::ErrorKind::NotFound {
                    AppError::new(ErrorCode::NotFound)
                } else {
                    denied()
                }
            })?;
            if meta.file_attributes() & REPARSE_POINT != 0 || !meta.is_dir() {
                return Err(denied());
            }
        }
    }
    Ok(())
}

// The allowlist remains a strict canonical comparison. An exclusion can
// only narrow access: also honour a different case spelling of its prefix.
pub(super) fn excluded(policy: &PathPolicy, path: &Path) -> bool {
    policy.excluded.iter().any(|prefix| {
        let mut parts = path.components();
        prefix.components().all(|p| {
            parts
                .next()
                .is_some_and(|a| a.as_os_str().eq_ignore_ascii_case(p.as_os_str()))
        })
    })
}

fn open(path: &Path, is_dir: bool) -> AppResult<File> {
    // Do not share delete/write while traversing a directory or streaming
    // a file. Re-check the opened handle even after the directory entry test.
    let flags = OPEN_REPARSE_POINT | if is_dir { BACKUP_SEMANTICS } else { 0 };
    File::options()
        .read(true)
        .share_mode(1)
        .custom_flags(flags)
        .open(path)
        .map_err(|_| changed())
}

pub(super) fn root(path: &Path) -> AppResult<File> {
    open(path, true)
}

pub(super) fn child(_: &File, path: &Path, _: &str, is_dir: bool) -> AppResult<File> {
    open(path, is_dir)
}

pub(super) fn list(_: &File, path: &Path, mut push: impl FnMut(OsString) -> AppResult<()>) -> AppResult<()> {
    for item in fs::read_dir(path).map_err(|_| changed())? {
        push(item.map_err(|_| changed())?.file_name())?;
    }
    Ok(())
}

pub(super) fn kind(_: &File, path: &Path, _: &str) -> AppResult<EntryKind> {
    let meta = fs::symlink_metadata(path).map_err(|_| changed())?;
    if meta.file_attributes() & HIDDEN_OR_SYSTEM != 0 {
        Ok(EntryKind::Hidden)
    } else if meta.file_attributes() & REPARSE_POINT != 0 || !(meta.is_dir() || meta.is_file()) {
        Ok(EntryKind::LinkOrSpecial)
    } else if meta.is_dir() {
        Ok(EntryKind::Directory)
    } else {
        Ok(EntryKind::File)
    }
}

pub(super) fn stamp(file: &File, is_dir: bool) -> AppResult<Option<Stamp>> {
    let info = information(file).map_err(|_| changed())?;
    let attrs = info.file_attributes() as u32;
    if attrs & (REPARSE_POINT | HIDDEN_OR_SYSTEM) != 0
        || (attrs & 0x10 != 0) != is_dir
        || !typ(file).map_err(|_| changed())?.is_disk()
    {
        return Err(denied());
    }
    if !is_dir && info.number_of_links() != 1 {
        return Ok(None);
    }
    Ok(Some(Stamp {
        volume: info.volume_serial_number(),
        id: info.file_index(),
        modified: info.last_write_time().ok_or_else(changed)?.into(),
        bytes: info.file_size(),
    }))
}
