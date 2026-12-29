// SPDX-License-Identifier: AGPL-3.0-only
//! An interrupted publish may already have put the final file in place.
//! Inspect only the stored output names. A regular file at the same path
//! does not prove ownership or integrity. Never enumerate scratch folders.
use super::*;
use genome_core::paths::{validate_file_name, PathPolicy};

fn denied() -> AppError {
    AppError::new(ErrorCode::PathForbidden).with_messages(
        "无法安全访问原输出目录，请检查目录位置和权限",
        "Cannot safely access the original output directory. Check its location and permissions.",
    )
}

pub(crate) async fn inspect(app: &App, id: &str) -> AppResult<Value> {
    let job = jobs::get(app, id).await?;
    if !job.kind.is_archive_job()
        || !matches!(
            job.state,
            JobState::Failed | JobState::Cancelled | JobState::Interrupted
        )
    {
        return Err(AppError::new(ErrorCode::Conflict).with_messages(
            "仅能检查失败、取消或中断的归档任务",
            "Only failed, cancelled or interrupted archive tasks can be inspected.",
        ));
    }
    let out = job.output_path.ok_or_else(denied)?;
    let policy = app.policy.clone();
    tokio::task::spawn_blocking(move || inspect_output(&policy, Path::new(&out), job.kind == JobKind::ReadsCram))
        .await
        .map_err(|_| denied())?
        .map_err(|_| denied())
}

fn inspect_output(policy: &PathPolicy, path: &Path, cram: bool) -> AppResult<Value> {
    let parent = path.parent().ok_or_else(denied)?;
    let name = path.file_name().and_then(|n| n.to_str()).ok_or_else(denied)?;
    validate_file_name(name)?;
    if !parent.is_absolute()
        || parent.join(name).as_os_str() != path.as_os_str()
        || path.extension() != Some(if cram { "cram" } else { "zip" }.as_ref())
    {
        return Err(denied());
    }
    policy.check_resolved(parent)?;
    policy.check_resolved(path)?;
    let index = cram.then(|| format!("{name}.crai"));
    if let Some(index) = &index {
        validate_file_name(index)?;
        policy.check_resolved(&parent.join(index))?;
    }
    let directory = platform::pin(parent)?;
    if instrument::checked_directory(policy, parent)? != parent {
        return Err(denied());
    }
    let status = |name: &str| platform::status(&directory, name);
    let output_status = status(name);
    let index_status = index.as_deref().map(status);
    platform::recheck(&directory, parent)?;
    Ok(json!({
        "directory": parent, "output_name": name,
        "output_status": output_status, "index_status": index_status
    }))
}

#[cfg(unix)]
mod platform {
    use super::*;
    use rustix::fs::{statat, AtFlags, FileType};
    use std::os::unix::fs::MetadataExt;

    pub(super) fn pin(parent: &Path) -> AppResult<File> {
        instrument::pin_directory(parent)
    }

    pub(super) fn status(directory: &File, name: &str) -> &'static str {
        match statat(directory, name, AtFlags::SYMLINK_NOFOLLOW) {
            Ok(st) if FileType::from_raw_mode(st.st_mode) == FileType::RegularFile && st.st_nlink == 1 => "present",
            Err(rustix::io::Errno::NOENT) => "absent",
            _ => "unknown",
        }
    }

    pub(super) fn recheck(directory: &File, parent: &Path) -> AppResult<()> {
        let before = directory.metadata()?;
        let after = pin(parent)?.metadata()?;
        if before.dev() != after.dev() || before.ino() != after.ino() {
            return Err(denied());
        }
        Ok(())
    }
}

#[cfg(windows)]
mod platform {
    use super::*;
    use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
    use std::path::{Component, Prefix};

    const READ_ATTRIBUTES: u32 = 0x80;
    const LIST_DIRECTORY: u32 = 1;
    const OPEN_REPARSE_POINT: u32 = 0x0020_0000;
    const BACKUP_SEMANTICS: u32 = 0x0200_0000;
    const REPARSE_POINT: u32 = 0x400;

    pub(super) struct Directory {
        path: PathBuf,
        // No FILE_SHARE_DELETE: ancestors cannot be renamed while inspecting.
        _pins: Vec<File>,
    }

    pub(super) fn pin(parent: &Path) -> AppResult<Directory> {
        let mut parts = parent.components();
        if !matches!(parts.next(), Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::Disk(_)))
            || parts.next() != Some(Component::RootDir)
        {
            return Err(denied());
        }
        let mut pins = Vec::new();
        for dir in parent.ancestors().collect::<Vec<_>>().into_iter().rev() {
            if dir.parent().is_some() {
                let name = dir.file_name().and_then(|n| n.to_str()).ok_or_else(denied)?;
                if name.contains(':') || name.ends_with(['.', ' ']) {
                    return Err(denied());
                }
            }
            let access = READ_ATTRIBUTES | if dir == parent { LIST_DIRECTORY } else { 0 };
            let pin = File::options()
                .access_mode(access)
                .share_mode(3)
                .custom_flags(OPEN_REPARSE_POINT | BACKUP_SEMANTICS)
                .open(dir)?;
            let meta = pin.metadata()?;
            if !meta.is_dir() || meta.file_attributes() & REPARSE_POINT != 0 {
                return Err(denied());
            }
            pins.push(pin);
        }
        Ok(Directory {
            path: parent.into(),
            _pins: pins,
        })
    }

    pub(super) fn status(directory: &Directory, name: &str) -> &'static str {
        let file = match File::options()
            .access_mode(READ_ATTRIBUTES)
            .custom_flags(OPEN_REPARSE_POINT)
            .open(directory.path.join(name))
        {
            Ok(f) => f,
            // ERROR_FILE_NOT_FOUND only. A missing drive or directory is unknown.
            Err(e) if e.raw_os_error() == Some(2) => return "absent",
            Err(_) => return "unknown",
        };
        match winapi_util::file::information(&file) {
            Ok(info) if info.number_of_links() == 1 && info.file_attributes() as u32 & (REPARSE_POINT | 0x10) == 0 => {
                "present"
            }
            _ => "unknown",
        }
    }

    pub(super) fn recheck(_: &Directory, _: &Path) -> AppResult<()> {
        // Ancestors remain pinned until both lookups have finished.
        Ok(())
    }
}
