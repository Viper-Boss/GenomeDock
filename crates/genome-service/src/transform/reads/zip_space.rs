// SPDX-License-Identifier: AGPL-3.0-only
//! Space guard for both ZIP writers. All probes run on the archive worker.
//! Count actual writes below buffering and compression so metadata, ZIP64
//! central directories, seek-back patches and final flushes are also covered.
use genome_core::{AppError, AppResult, ErrorCode};
use std::{
    fs::{self, File},
    io::{self, Seek, SeekFrom, Write},
    path::Path,
};

#[cfg(unix)]
pub(super) fn available(directory: &Path) -> Option<u64> {
    available_from(rustix::fs::statvfs(directory).ok()?)
}

#[cfg(unix)]
pub(super) fn available_from(v: rustix::fs::StatVfs) -> Option<u64> {
    let unit = if v.f_frsize == 0 { v.f_bsize } else { v.f_frsize };
    (unit != 0).then(|| v.f_bavail.saturating_mul(unit))
}

#[cfg(windows)]
pub(super) fn available(directory: &Path) -> Option<u64> {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetDiskFreeSpaceExW(path: *const u16, available: *mut u64, total: *mut u64, free: *mut u64) -> i32;
    }
    let mut path: Vec<_> = directory.as_os_str().encode_wide().collect();
    if path.contains(&0) {
        return None;
    }
    path.push(0);
    let mut bytes = 0;
    // SAFETY: the NUL-terminated UTF-16 directory and aligned u64 output
    // live through this synchronous call. The other outputs are optional.
    let ok = unsafe { GetDiskFreeSpaceExW(path.as_ptr(), &mut bytes, std::ptr::null_mut(), std::ptr::null_mut()) };
    (ok != 0).then_some(bytes)
}

const INTERVAL: u64 = 64 << 20;
type Probe = Box<dyn FnMut(&Path) -> Option<u64>>;

pub(super) struct Budget {
    reserve: u64,
    estimate: u64,
    interval: u64,
    probe: Probe,
}

impl Budget {
    pub(super) fn new(reserve: u64, estimate: u64) -> Self {
        Self {
            reserve,
            estimate,
            interval: INTERVAL,
            probe: Box::new(available),
        }
    }

    #[cfg(test)]
    pub(super) fn simulated(
        reserve: u64,
        estimate: u64,
        interval: u64,
        probe: impl FnMut(&Path) -> Option<u64> + 'static,
    ) -> Self {
        Self {
            reserve,
            estimate,
            interval,
            probe: Box::new(probe),
        }
    }

    // As in jobs::check_space, unknown capacity is not evidence of low
    // space. Retry periodically and still handle real filesystem errors.
    fn check(&mut self, dir: &Path, need: u64) -> io::Result<u64> {
        let Some(free) = (self.probe)(dir) else {
            return Ok(self.interval);
        };
        let remaining = free
            .checked_sub(self.reserve)
            .filter(|n| *n >= need)
            .ok_or(io::ErrorKind::StorageFull)?;
        Ok(remaining.min(self.interval))
    }

    /// Only remove a part we created. Never touch a pre-existing file.
    pub(super) fn stage(mut self, dest: &Path, write: impl FnOnce(Output<'_>) -> AppResult<()>) -> AppResult<()> {
        let dir = dest.parent().ok_or_else(|| AppError::new(ErrorCode::PathForbidden))?;
        self.check(dir, self.estimate)
            .map_err(|_| AppError::new(ErrorCode::DiskSpaceLow))?;
        let mut open = File::options();
        open.read(true).write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            open.mode(0o600);
        }
        let file = open.open(dest).map_err(|e| {
            AppError::new(match e.kind() {
                io::ErrorKind::AlreadyExists => ErrorCode::OutputExists,
                io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded => ErrorCode::DiskSpaceLow,
                _ => ErrorCode::Internal,
            })
        })?;
        // Zip libraries can wrap IO errors or retry a finalizer on drop.
        // Preserve a low-space decision through both without writing again.
        let mut full = false;
        let result = write(Output {
            file,
            dir,
            budget: &mut self,
            left: 0,
            full: &mut full,
        });
        if result.is_err() || full {
            let _ = fs::remove_file(dest);
        }
        if full {
            Err(AppError::new(ErrorCode::DiskSpaceLow))
        } else {
            result
        }
    }
}

pub(super) struct Output<'a> {
    file: File,
    dir: &'a Path,
    budget: &'a mut Budget,
    left: u64,
    full: &'a mut bool,
}

impl Output<'_> {
    pub(super) fn finish(mut self) -> AppResult<File> {
        self.flush().map_err(|_| AppError::new(ErrorCode::Internal))?;
        let result = self.file.sync_all().and_then(|()| self.budget.check(self.dir, 0));
        self.record(result).map_err(|_| AppError::new(ErrorCode::Internal))?;
        Ok(self.file)
    }

    fn record<T>(&mut self, result: io::Result<T>) -> io::Result<T> {
        if let Err(error) = &result {
            *self.full |= matches!(error.kind(), io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded);
        }
        result
    }
}

impl Write for Output<'_> {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        if *self.full {
            return Err(io::ErrorKind::StorageFull.into());
        }
        let n = data.len().min(self.budget.interval as usize);
        if n as u64 > self.left {
            let checked = self.budget.check(self.dir, n as u64);
            self.left = self.record(checked)?;
        }
        let written = self.file.write(&data[..n]);
        let written = self.record(written)?;
        self.left -= written as u64;
        Ok(written)
    }

    fn flush(&mut self) -> io::Result<()> {
        let result = self.file.flush();
        self.record(result)
    }
}

impl Seek for Output<'_> {
    fn seek(&mut self, position: SeekFrom) -> io::Result<u64> {
        self.file.seek(position)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zip::{write::SimpleFileOptions, CompressionMethod, ZipWriter};

    #[test]
    fn refuses_before_create_and_never_overwrites_existing_files() {
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("result.zip");
        let budget = Budget::simulated(100, 50, 64, |_| Some(149));
        let err = budget.stage(&dest, |_| panic!("must not create a writer")).unwrap_err();
        assert_eq!(err.code, ErrorCode::DiskSpaceLow);
        assert!(!dest.exists());
        fs::write(&dest, b"existing").unwrap();
        let budget = Budget::simulated(100, 50, 64, |_| Some(150));
        let err = budget
            .stage(&dest, |_| panic!("must not open existing output"))
            .unwrap_err();
        assert_eq!(err.code, ErrorCode::OutputExists);
        assert_eq!(fs::read(dest).unwrap(), b"existing");
    }

    #[test]
    fn checks_the_selected_directory_and_stops_before_a_large_write_spends_the_reserve() {
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("result.zip");
        let volume = dir.path().to_owned();
        let mut levels = [Some(1000), Some(164), Some(163)].into_iter();
        let budget = Budget::simulated(100, 200, 64, move |path| {
            assert_eq!(path, volume);
            levels.next().expect("unexpected repeat")
        });
        let err = budget
            .stage(&dest, |mut output| {
                // One write larger than the interval must still be checked twice.
                let error = output.write_all(&[0; 128]).unwrap_err();
                assert_eq!(error.kind(), io::ErrorKind::StorageFull);
                assert_eq!(output.file.metadata()?.len(), 64);
                assert!(output.write_all(b"retry").is_err());
                Ok(())
            })
            .unwrap_err();
        assert_eq!(err.code, ErrorCode::DiskSpaceLow);
        assert!(!dest.exists());
    }

    #[test]
    fn unknown_space_is_retried_and_sync_checks_even_tiny_outputs() {
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("result.zip");
        let mut levels = [None, None, Some(99)].into_iter();
        let budget = Budget::simulated(100, 200, 64, move |_| levels.next().unwrap());
        let err = budget
            .stage(&dest, |mut output| {
                output.write_all(b"tiny")?;
                output.finish()?;
                Ok(())
            })
            .unwrap_err();
        assert_eq!(err.code, ErrorCode::DiskSpaceLow);
        assert!(!dest.exists());
        Budget::simulated(100, 200, 64, |_| None)
            .stage(&dest, |mut output| {
                output.write_all(b"tiny")?;
                output.finish()?;
                Ok(())
            })
            .unwrap();
        assert_eq!(fs::read(dest).unwrap(), b"tiny");
    }

    #[test]
    fn zip64_finish_cannot_write_a_directory_beyond_the_remaining_budget() {
        use std::{cell::Cell, rc::Rc};
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("result.zip");
        let closing = Rc::new(Cell::new(false));
        let stage = closing.clone();
        let budget = Budget::simulated(100, 512, 512, move |_| Some(if stage.get() { 100 } else { 4096 }));
        let err = budget
            .stage(&dest, |output| {
                let mut zip = ZipWriter::new(io::BufWriter::with_capacity(512, output));
                let options = SimpleFileOptions::default()
                    .large_file(true)
                    .compression_method(CompressionMethod::Stored);
                for i in 0..40 {
                    zip.start_file(format!("item-{i:04}"), options).unwrap();
                    zip.write_all(b"item")?;
                }
                closing.set(true);
                // finish writes a multi-block central directory after all payloads.
                assert!(zip.finish().is_err());
                Err(AppError::new(ErrorCode::Internal))
            })
            .unwrap_err();
        assert!(closing.get());
        assert_eq!(err.code, ErrorCode::DiskSpaceLow);
        assert!(!dest.exists());
    }
}
