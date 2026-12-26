// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Viper-Boss and GenomeDock contributors

//! Path safety: canonicalisation, authorised-root checks, output naming and
//! redaction of paths for display/logging.

use crate::error::{AppError, AppResult, ErrorCode};
use std::path::{Component, Path, PathBuf};

/// Canonicalise without the Windows `\\?\` verbatim prefix (external tools
/// such as MinGW-built samtools do not accept verbatim paths).
pub fn canonical(path: &Path) -> std::io::Result<PathBuf> {
    dunce::canonicalize(path)
}

/// Directories the application may read from / write to.
///
/// * Desktop mode: `roots` is empty for reads — the user picks files through
///   the OS file dialog, which is itself the authorisation. Writes are still
///   checked against the output roots by the service layer.
/// * Server/NAS mode: every path must resolve (after following symlinks)
///   inside one of the configured roots.
#[derive(Debug, Clone, Default)]
pub struct PathPolicy {
    pub roots: Vec<PathBuf>,
    pub allow_any: bool,
    pub excluded: Vec<PathBuf>,
}

impl PathPolicy {
    pub fn new(roots: Vec<PathBuf>, allow_any: bool) -> Self {
        let roots = roots.into_iter().map(|r| canonical(&r).unwrap_or(r)).collect();
        Self {
            roots,
            allow_any,
            excluded: vec![],
        }
    }

    /// Resolve an existing path and verify it is inside an authorised root.
    pub fn check_existing(&self, path: &Path) -> AppResult<PathBuf> {
        if !path.is_absolute() {
            return Err(AppError::new(ErrorCode::PathForbidden)
                .with_messages("必须使用绝对路径", "An absolute path is required"));
        }
        let c = canonical(path)?;
        self.check_resolved(&c)?;
        Ok(c)
    }

    /// Resolve a path that may not exist yet (an output file): its parent
    /// directory must exist and be authorised, and the file name must be safe.
    pub fn check_new_file(&self, path: &Path) -> AppResult<PathBuf> {
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or_else(|| AppError::invalid("输出文件名无效", "Invalid output file name"))?;
        validate_file_name(name)?;
        let parent = path
            .parent()
            .ok_or_else(|| AppError::invalid("输出目录无效", "Invalid output directory"))?;
        let parent = self.check_existing(parent)?;
        if !parent.is_dir() {
            return Err(AppError::invalid(
                "输出位置不是目录",
                "Output location is not a directory",
            ));
        }
        Ok(parent.join(name))
    }

    pub fn check_resolved(&self, canonical_path: &Path) -> AppResult<()> {
        if self.excluded.iter().any(|r| canonical_path.starts_with(r)) {
            return Err(AppError::new(ErrorCode::PathForbidden));
        }
        if self.allow_any || self.roots.iter().any(|r| canonical_path.starts_with(r)) {
            Ok(())
        } else {
            Err(AppError::new(ErrorCode::PathForbidden).with_detail(redact_path(canonical_path)))
        }
    }
}

const WINDOWS_RESERVED: &[&str] = &[
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8", "COM9", "LPT1", "LPT2",
    "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

/// Validate a single file name chosen by the user (no directories).
pub fn validate_file_name(name: &str) -> AppResult<()> {
    let bad = || {
        AppError::invalid(
            "文件名包含不允许的字符或格式",
            "File name contains forbidden characters",
        )
    };
    if name.is_empty() || name.len() > 200 || name == "." || name == ".." {
        return Err(bad());
    }
    if name
        .chars()
        .any(|c| matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') || c.is_control())
    {
        return Err(bad());
    }
    if name.ends_with(' ') || name.ends_with('.') || name.starts_with('-') {
        return Err(bad());
    }
    let stem = name.split('.').next().unwrap_or("").to_ascii_uppercase();
    if WINDOWS_RESERVED.contains(&stem.as_str()) {
        return Err(bad());
    }
    Ok(())
}

/// Reject any relative path that could escape its base (used for archive
/// entries and torrent file lists: zip-slip / tar traversal protection).
pub fn safe_relative(rel: &Path) -> Option<PathBuf> {
    let mut out = PathBuf::new();
    for c in rel.components() {
        match c {
            Component::Normal(p) => out.push(p),
            Component::CurDir => {}
            _ => return None,
        }
    }
    if out.as_os_str().is_empty() {
        None
    } else {
        Some(out)
    }
}

/// Temporary output path on the same volume: `.<name>.<job>.part`.
pub fn part_path(output: &Path, job_id: &str) -> PathBuf {
    let name = output
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "output".into());
    let short = job_id.get(..8).unwrap_or(job_id);
    output.with_file_name(format!(".{name}.{short}.part"))
}

/// Display form of a private path: only the file name plus a short hint of
/// its location. Used for logs, diagnostics and error details.
pub fn redact_path(path: &Path) -> String {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    let parent = path
        .parent()
        .and_then(|p| p.file_name())
        .map(|n| n.to_string_lossy().to_string());
    match parent {
        Some(p) if !p.is_empty() => format!("…/{p}/{name}"),
        _ => format!("…/{name}"),
    }
}

/// Keep only the scheme and last path segment of a URI.
pub fn redact_uri(uri: &str) -> String {
    let (scheme, rest) = uri.split_once("://").unwrap_or(("", uri));
    let last = rest.rsplit(['/', '\\']).next().unwrap_or(rest);
    if scheme.is_empty() {
        format!("…/{last}")
    } else {
        format!("{scheme}://…/{last}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_name_validation() {
        assert!(validate_file_name("sample.bam").is_ok());
        assert!(validate_file_name("样本 1.bam").is_ok());
        for bad in ["", "..", "a/b", "a\\b", "CON.txt", "x:y", "-rf", "name.", "a\nb"] {
            assert!(validate_file_name(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn relative_traversal_rejected() {
        assert!(safe_relative(Path::new("../etc/passwd")).is_none());
        assert!(safe_relative(Path::new("/abs")).is_none());
        assert_eq!(
            safe_relative(Path::new("./a/b.fa")).unwrap(),
            PathBuf::from("a").join("b.fa")
        );
    }

    #[test]
    fn part_path_is_hidden_sibling() {
        let p = part_path(Path::new("/x/out.bam"), "0123456789abcdef");
        assert_eq!(p, PathBuf::from("/x/.out.bam.01234567.part"));
    }

    #[test]
    fn redaction() {
        assert_eq!(redact_path(Path::new("/home/me/genome/s.cram")), "…/genome/s.cram");
        assert_eq!(redact_uri("file:///data/ref/GRCh38.fa"), "file://…/GRCh38.fa");
    }

    #[test]
    fn policy_blocks_outside_roots_and_symlink_escape() {
        let root = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let inside_file = root.path().join("a.txt");
        std::fs::write(&inside_file, b"x").unwrap();
        let outside_file = outside.path().join("b.txt");
        std::fs::write(&outside_file, b"x").unwrap();
        let policy = PathPolicy::new(vec![root.path().to_path_buf()], false);
        assert!(policy.check_existing(&inside_file).is_ok());
        let e = policy.check_existing(&outside_file).unwrap_err();
        assert_eq!(e.code, ErrorCode::PathForbidden);
        #[cfg(unix)]
        {
            let link = root.path().join("escape.txt");
            std::os::unix::fs::symlink(&outside_file, &link).unwrap();
            assert!(policy.check_existing(&link).is_err());
        }
        assert!(policy.check_new_file(&root.path().join("new.bam")).is_ok());
        assert!(policy.check_new_file(&outside.path().join("new.bam")).is_err());
        assert!(policy.check_existing(Path::new("relative.txt")).is_err());
    }
}
