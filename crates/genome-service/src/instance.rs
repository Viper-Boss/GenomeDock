// SPDX-License-Identifier: AGPL-3.0-only
//! One service owns restart recovery and the network policy for a data directory.
//! Never remove the lock file: another process may already have opened it.
use super::*;
use std::fs::{self, File, TryLockError};
use std::path::{Path, PathBuf};

pub(super) fn directory(cfg: &AppConfig) -> PathBuf {
    cfg.data_dir.join(".service")
}

pub(super) struct Instance(File);

impl Drop for Instance {
    fn drop(&mut self) {
        // A concurrent fork may briefly share the open file description.
        let _ = self.0.unlock();
    }
}

fn forbidden() -> AppError {
    AppError::new(ErrorCode::PathForbidden).with_messages(
        "无法安全打开应用数据目录锁，请检查目录权限和链接",
        "Cannot safely open the data directory lock. Check directory permissions and links.",
    )
}

fn linked(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        meta.file_attributes() & 0x400 != 0 // FILE_ATTRIBUTE_REPARSE_POINT
    }
    #[cfg(not(windows))]
    meta.is_symlink()
}

fn open_lock(dir: &Path) -> AppResult<File> {
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.recursive(true).create(dir)?;
    let parent = fs::symlink_metadata(dir)?;
    if linked(&parent) || !parent.is_dir() {
        return Err(forbidden());
    }
    let path = dir.join(".instance.lock");
    match fs::symlink_metadata(&path) {
        Ok(meta) if !meta.is_file() || linked(&meta) => return Err(forbidden()),
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(forbidden()),
        _ => {}
    }
    let mut options = File::options();
    options.read(true).write(true).create(true).truncate(false);
    #[cfg(unix)]
    {
        use rustix::fs::OFlags;
        use std::os::unix::fs::OpenOptionsExt;
        options
            .mode(0o600)
            .custom_flags((OFlags::NOFOLLOW | OFlags::NONBLOCK).bits() as i32);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // Permit competing opens for try_lock, but not replacement by rename.
        options.share_mode(3).custom_flags(0x0020_0000); // FILE_FLAG_OPEN_REPARSE_POINT
    }
    let file = options.open(&path).map_err(|_| forbidden())?;
    let meta = file.metadata()?;
    #[cfg(unix)]
    let links = std::os::unix::fs::MetadataExt::nlink(&meta);
    #[cfg(windows)]
    let links = winapi_util::file::information(&file)?.number_of_links();
    if !meta.is_file() || linked(&meta) || links != 1 || meta.len() != 0 {
        return Err(forbidden());
    }
    Ok(file)
}

impl Instance {
    pub(super) async fn acquire(cfg: &AppConfig) -> AppResult<Self> {
        // This directory is excluded by PathPolicy in both modes.
        let file = open_lock(&directory(cfg))?;
        // stop() signals background loops, whose last Arc<App> may not have
        // dropped yet when the same runtime immediately starts a new service.
        let lock = match file.try_lock() {
            Err(TryLockError::WouldBlock) => {
                tokio::time::sleep(std::time::Duration::from_millis(100)).await;
                file.try_lock()
            }
            result => result,
        };
        lock.map_err(|err| match err {
            TryLockError::WouldBlock => AppError::new(ErrorCode::InUse).with_messages(
                "GenomeDock 已在使用此数据目录。请切回已打开的窗口，或关闭原实例后重试。",
                "GenomeDock is using this data directory. Switch to the open window or close the other instance and retry.",
            ),
            TryLockError::Error(_) => forbidden(),
        })?;
        Ok(Self(file))
    }
}
