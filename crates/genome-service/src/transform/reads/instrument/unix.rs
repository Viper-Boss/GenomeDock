// SPDX-License-Identifier: AGPL-3.0-only
use super::*;
use rustix::fs::{openat, statat, AtFlags, Dir, FileType, Mode, OFlags, CWD};
use std::os::unix::{ffi::OsStringExt, fs::MetadataExt};

fn open(parent: impl std::os::fd::AsFd, path: &Path, is_dir: bool) -> AppResult<File> {
    let mut flags = OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::NOCTTY;
    if is_dir {
        flags |= OFlags::DIRECTORY;
    }
    openat(parent, path, flags, Mode::empty())
        .map(File::from)
        .map_err(|_| changed())
}

pub(super) fn root(path: &Path) -> AppResult<File> {
    // Resolve the authorised absolute root one component at a time.
    let mut dir = open(CWD, Path::new("/"), true)?;
    for component in path.components() {
        match component {
            std::path::Component::RootDir => {}
            std::path::Component::Normal(name) => dir = open(&dir, Path::new(name), true)?,
            _ => return Err(denied()),
        }
    }
    Ok(dir)
}

pub(super) fn child(parent: &File, _: &Path, name: &str, is_dir: bool) -> AppResult<File> {
    open(parent, Path::new(name), is_dir)
}

pub(super) fn list(parent: &File, _: &Path, mut push: impl FnMut(OsString) -> AppResult<()>) -> AppResult<()> {
    let dir = Dir::read_from(parent).map_err(|_| changed())?;
    for item in dir {
        let entry = item.map_err(|_| changed())?;
        let bytes = entry.file_name().to_bytes();
        if !matches!(bytes, b"." | b"..") {
            push(OsString::from_vec(bytes.to_vec()))?;
        }
    }
    Ok(())
}

pub(super) fn kind(parent: &File, _: &Path, name: &str) -> AppResult<EntryKind> {
    let info = statat(parent, name, AtFlags::SYMLINK_NOFOLLOW).map_err(|_| changed())?;
    match FileType::from_raw_mode(info.st_mode) {
        FileType::Directory => Ok(EntryKind::Directory),
        FileType::RegularFile if info.st_nlink == 1 => Ok(EntryKind::File),
        _ => Ok(EntryKind::LinkOrSpecial),
    }
}

pub(super) fn stamp(file: &File, is_dir: bool) -> AppResult<Option<Stamp>> {
    let meta = file.metadata().map_err(|_| changed())?;
    if meta.is_dir() != is_dir || !is_dir && !meta.is_file() {
        return Err(denied());
    }
    if !is_dir && meta.nlink() != 1 {
        return Ok(None);
    }
    Ok(Some(Stamp {
        volume: meta.dev(),
        id: meta.ino(),
        modified: ((meta.mtime() as u64 as u128) << 64) | meta.mtime_nsec() as u128,
        bytes: meta.len(),
    }))
}
