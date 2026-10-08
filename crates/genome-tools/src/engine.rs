// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Viper-Boss and GenomeDock contributors

//! Locating and probing external engines (samtools, bgzip, tabix, aria2c).
//!
//! Search order:
//! 1. explicit override `GENOMEDOCK_<NAME>` (e.g. `GENOMEDOCK_SAMTOOLS`)
//! 2. bundled engines: `<engine_dir>/<name>[.exe]` and `<engine_dir>/<name>/<name>[.exe]`
//! 3. the system `PATH` (development only; reported as `system`)

use crate::runner::{hide_console, ToolCommand};
use serde::Serialize;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum EngineSource {
    Override,
    Bundled,
    System,
}

#[derive(Debug, Clone, Serialize)]
pub struct EngineInfo {
    pub name: String,
    #[serde(skip_serializing)]
    pub path: PathBuf,
    pub source: EngineSource,
    pub version: Option<String>,
    /// e.g. "htslib 1.24" for samtools
    pub detail: Option<String>,
    pub ok: bool,
    pub error: Option<String>,
}

pub const SAMTOOLS: &str = "samtools";
pub const BCFTOOLS: &str = "bcftools";
pub const BGZIP: &str = "bgzip";
pub const TABIX: &str = "tabix";
pub const ARIA2C: &str = "aria2c";

fn exe_name(name: &str) -> String {
    if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_string()
    }
}

pub fn locate(name: &str, engine_dirs: &[PathBuf]) -> Option<(PathBuf, EngineSource)> {
    let env_key = format!("GENOMEDOCK_{}", name.to_ascii_uppercase());
    if let Some(p) = std::env::var_os(&env_key).map(PathBuf::from) {
        if p.is_file() {
            return Some((p, EngineSource::Override));
        }
    }
    let exe = exe_name(name);
    for dir in engine_dirs {
        for cand in [
            dir.join(&exe),
            dir.join(name).join(&exe),
            dir.join(name).join("bin").join(&exe),
        ] {
            if cand.is_file() {
                return Some((cand, EngineSource::Bundled));
            }
        }
    }
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|d| d.join(&exe))
        .find(|p| p.is_file())
        .map(|p| (p, EngineSource::System))
}

/// Run `<engine> --version` (or `-v`) and parse the first line.
pub async fn probe(name: &str, engine_dirs: &[PathBuf]) -> EngineInfo {
    let Some((path, source)) = locate(name, engine_dirs) else {
        return EngineInfo {
            name: name.into(),
            path: PathBuf::new(),
            source: EngineSource::System,
            version: None,
            detail: None,
            ok: false,
            error: Some("not found".into()),
        };
    };
    let out = run_version(&path, "--version").await;
    match out {
        Ok(text) => {
            let (version, detail) = parse_version(name, &text);
            EngineInfo {
                name: name.into(),
                path,
                source,
                ok: version.is_some(),
                error: None,
                version,
                detail,
            }
        }
        Err(e) => EngineInfo {
            name: name.into(),
            path,
            source,
            version: None,
            detail: None,
            ok: false,
            error: Some(e),
        },
    }
}

async fn run_version(path: &Path, arg: &str) -> Result<String, String> {
    let mut cmd = tokio::process::Command::new(path);
    cmd.arg(arg)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true);
    hide_console(&mut cmd);
    let fut = cmd.output();
    let out = tokio::time::timeout(std::time::Duration::from_secs(15), fut)
        .await
        .map_err(|_| "timeout".to_string())?
        .map_err(|e| e.to_string())?;
    let mut s = String::from_utf8_lossy(&out.stdout).to_string();
    if s.trim().is_empty() {
        s = String::from_utf8_lossy(&out.stderr).to_string();
    }
    Ok(s)
}

/// Parse `--version` output of the supported engines.
pub fn parse_version(name: &str, text: &str) -> (Option<String>, Option<String>) {
    let mut lines = text.lines();
    let first = lines.next().unwrap_or("").trim();
    // "samtools 1.24", "bgzip (htslib) 1.24", "tabix (htslib) 1.24", "aria2 version 1.37.0"
    let version = first
        .split_whitespace()
        .last()
        .map(str::to_string)
        .filter(|v| v.chars().next().is_some_and(|c| c.is_ascii_digit()));
    let detail = if name == SAMTOOLS || name == BCFTOOLS {
        text.lines()
            .find(|l| l.starts_with("Using htslib"))
            .map(|l| l.trim_start_matches("Using ").to_string())
    } else {
        None
    };
    (version, detail)
}

impl EngineInfo {
    pub fn command(&self) -> ToolCommand {
        ToolCommand::new(&self.path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_versions() {
        assert_eq!(
            parse_version(SAMTOOLS, "samtools 1.24\nUsing htslib 1.24\nCopyright"),
            (Some("1.24".into()), Some("htslib 1.24".into()))
        );
        assert_eq!(parse_version(BGZIP, "bgzip (htslib) 1.24\n").0.as_deref(), Some("1.24"));
        assert_eq!(
            parse_version(ARIA2C, "aria2 version 1.37.0\n").0.as_deref(),
            Some("1.37.0")
        );
        assert_eq!(parse_version(ARIA2C, "garbage").0, None);
    }

    #[test]
    fn locate_prefers_bundled_dir() {
        let d = tempfile::tempdir().unwrap();
        let sub = d.path().join("zzfaketool");
        std::fs::create_dir_all(&sub).unwrap();
        let exe = sub.join(exe_name("zzfaketool"));
        std::fs::write(&exe, b"").unwrap();
        let (p, src) = locate("zzfaketool", &[d.path().to_path_buf()]).unwrap();
        assert_eq!(p, exe);
        assert_eq!(src, EngineSource::Bundled);
        assert!(locate("zz-definitely-missing", &[]).is_none());
    }
}
