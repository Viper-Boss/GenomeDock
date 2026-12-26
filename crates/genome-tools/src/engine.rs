// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Viper-Boss and GenomeDock contributors

//! Locating and probing external engines (samtools, bgzip, tabix, aria2c,
//! plus on-demand managed tools and runtimes such as seqkit, plink2, fastp,
//! mosdepth, snpEff, java/JRE 21, uv, docker).
//!
//! Search order:
//! 1. explicit override `GENOMEDOCK_<NAME>` (e.g. `GENOMEDOCK_SAMTOOLS`)
//! 2. managed store: `<managed_dir>/<name>/current` (pointer file or dir)
//! 3. bundled engines: `<engine_dir>/<name>[.exe]` and `<engine_dir>/<name>/<name>[.exe]`
//! 4. the system `PATH`

use crate::runner::{hide_console, ToolCommand};
use serde::Serialize;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum EngineSource {
    Override,
    Managed,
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
pub const SEQKIT: &str = "seqkit";
pub const PLINK2: &str = "plink2";
pub const FASTP: &str = "fastp";
pub const MOSDEPTH: &str = "mosdepth";
pub const SNPEFF: &str = "snpeff";
pub const JAVA: &str = "java";
pub const JRE21: &str = "jre21";
pub const UV: &str = "uv";
pub const DOCKER: &str = "docker";

pub fn exe_name(name: &str) -> String {
    if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_string()
    }
}

pub fn locate(name: &str, engine_dirs: &[PathBuf]) -> Option<(PathBuf, EngineSource)> {
    locate_in(name, None, engine_dirs)
}

/// Resolve the active directory for a managed package (`<managed_dir>/<pkg>`).
pub fn managed_active_dir(managed_dir: &Path, pkg_id: &str) -> Option<PathBuf> {
    let base = managed_dir.join(pkg_id);
    let ptr = base.join("current");
    if managed_dir.is_symlink() || base.is_symlink() || ptr.is_symlink() || !ptr.is_file() {
        return None;
    }
    let ver = std::fs::read_to_string(ptr).ok()?;
    let ver = ver.trim();
    if ver.is_empty() || ver.starts_with('.') || !ver.bytes().all(|b| b.is_ascii_alphanumeric() || b".-_+".contains(&b))
    {
        return None;
    }
    if let Some(pkg) = crate::manifest::find_package(pkg_id) {
        pkg.artifact_for_current_platform()?;
        if ver != pkg.version {
            return None;
        }
    }
    let dir = base.join(ver);
    (dir.is_dir() && !dir.is_symlink()).then_some(dir)
}

/// Search inside a directory (plus one level of nested folder, e.g. Temurin JRE
/// archives unpack to `jdk-21.x.y-jre/bin/java.exe`).
pub fn find_artifact_in_dir(root: &Path, file_name: &str) -> Option<PathBuf> {
    for cand in [root.join(file_name), root.join("bin").join(file_name)] {
        if cand.is_file() {
            return Some(cand);
        }
    }
    let rd = std::fs::read_dir(root).ok()?;
    for entry in rd.flatten() {
        let sub = entry.path();
        if sub.is_dir() && !sub.is_symlink() {
            for cand in [sub.join(file_name), sub.join("bin").join(file_name)] {
                if cand.is_file() {
                    return Some(cand);
                }
            }
            // macOS Temurin JRE layout: Contents/Home/bin/java
            let mac = sub.join("Contents").join("Home").join("bin").join(file_name);
            if mac.is_file() {
                return Some(mac);
            }
        }
    }
    None
}

pub fn locate_in(name: &str, managed_dir: Option<&Path>, engine_dirs: &[PathBuf]) -> Option<(PathBuf, EngineSource)> {
    let env_key = format!("GENOMEDOCK_{}", name.to_ascii_uppercase());
    if let Some(p) = std::env::var_os(&env_key).map(PathBuf::from) {
        if p.is_file() {
            return Some((p, EngineSource::Override));
        }
    }
    let exe = exe_name(name);
    if let Some(managed) = managed_dir {
        let pkg_dir_name = if name == JAVA { JRE21 } else { name };
        if let Some(active) = managed_active_dir(managed, pkg_dir_name) {
            if let Some(found) = find_artifact_in_dir(&active, &exe) {
                return Some((found, EngineSource::Managed));
            }
        }
    }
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

/// Locate a managed JVM `.jar` tool (e.g. `snpEff.jar`).
pub fn locate_jar(pkg_id: &str, jar_name: &str, managed_dir: Option<&Path>) -> Option<(PathBuf, EngineSource)> {
    let env_key = format!("GENOMEDOCK_{}_JAR", pkg_id.to_ascii_uppercase());
    if let Some(p) = std::env::var_os(&env_key).map(PathBuf::from) {
        if p.is_file() {
            return Some((p, EngineSource::Override));
        }
    }
    if let Some(managed) = managed_dir {
        if let Some(active) = managed_active_dir(managed, pkg_id) {
            if let Some(found) = find_artifact_in_dir(&active, jar_name) {
                return Some((found, EngineSource::Managed));
            }
        }
    }
    None
}

/// Run `<engine> --version` and parse the first line.
pub async fn probe(name: &str, engine_dirs: &[PathBuf]) -> EngineInfo {
    probe_in(name, "--version", None, engine_dirs).await
}

pub async fn probe_in(
    name: &str,
    version_arg: &str,
    managed_dir: Option<&Path>,
    engine_dirs: &[PathBuf],
) -> EngineInfo {
    let Some((path, source)) = locate_in(name, managed_dir, engine_dirs) else {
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
    let arg = if name == JAVA { "-version" } else { version_arg };
    let out = run_version(&path, arg).await;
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

pub async fn probe_jar(
    pkg_id: &str,
    jar_name: &str,
    managed_dir: Option<&Path>,
    java_path: Option<&Path>,
) -> EngineInfo {
    let Some((path, source)) = locate_jar(pkg_id, jar_name, managed_dir) else {
        return EngineInfo {
            name: pkg_id.into(),
            path: PathBuf::new(),
            source: EngineSource::Managed,
            version: None,
            detail: None,
            ok: false,
            error: Some("not found".into()),
        };
    };
    let Some(java) = java_path else {
        return EngineInfo {
            name: pkg_id.into(),
            path,
            source,
            version: None,
            detail: Some("requires JRE 21".into()),
            ok: false,
            error: Some("JRE 21 not installed".into()),
        };
    };
    let mut cmd = tokio::process::Command::new(java);
    cmd.args(["-Djava.awt.headless=true", "-jar"])
        .arg(&path)
        .arg("-version")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true);
    hide_console(&mut cmd);
    match tokio::time::timeout(std::time::Duration::from_secs(15), cmd.output()).await {
        Ok(Ok(out)) => {
            let mut text = String::from_utf8_lossy(&out.stdout).to_string();
            if text.trim().is_empty() {
                text = String::from_utf8_lossy(&out.stderr).to_string();
            }
            let (version, detail) = parse_version(pkg_id, &text);
            EngineInfo {
                name: pkg_id.into(),
                path,
                source,
                ok: out.status.success() || version.is_some(),
                error: None,
                version: version.or_else(|| Some("jar".into())),
                detail: detail.or_else(|| Some("JVM".into())),
            }
        }
        Ok(Err(e)) => EngineInfo {
            name: pkg_id.into(),
            path,
            source,
            version: None,
            detail: None,
            ok: false,
            error: Some(e.to_string()),
        },
        Err(_) => EngineInfo {
            name: pkg_id.into(),
            path,
            source,
            version: None,
            detail: None,
            ok: false,
            error: Some("timeout".into()),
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

fn extract_ver_token(s: &str) -> Option<String> {
    for tok in s.split_whitespace() {
        let t = tok
            .trim_matches(|c: char| matches!(c, '"' | '\'' | ',' | ';' | '(' | ')' | '[' | ']'))
            .trim_start_matches('v');
        if t.chars().next().is_some_and(|c| c.is_ascii_digit()) {
            return Some(t.to_string());
        }
    }
    None
}

/// Parse `--version` / `-version` output of supported engines.
pub fn parse_version(name: &str, text: &str) -> (Option<String>, Option<String>) {
    let first = text.lines().find(|l| !l.trim().is_empty()).unwrap_or("").trim();
    if name == JAVA {
        let version = text.lines().find_map(|l| {
            let start = l.find('"')?;
            let rest = &l[start + 1..];
            let end = rest.find('"')?;
            Some(rest[..end].to_string())
        });
        return (version, Some("JRE".into()));
    }
    if name == PLINK2 {
        // "PLINK v2.0.0-a.6.9 64-bit ..."
        let version = first
            .split_whitespace()
            .find(|t| t.starts_with('v') && t.len() > 1 && t.as_bytes()[1].is_ascii_digit())
            .map(|t| t.trim_start_matches('v').to_string())
            .or_else(|| extract_ver_token(first));
        return (version, None);
    }
    if name == DOCKER {
        // "Docker version 27.3.1, build ce12230"
        return (extract_ver_token(first), None);
    }
    if name == SNPEFF {
        // "SnpEff 5.2 (build 2023-09-29)"
        return (extract_ver_token(first), Some("JVM".into()));
    }
    if name == SEQKIT || name == FASTP || name == MOSDEPTH || name == UV {
        return (extract_ver_token(first), None);
    }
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
        assert_eq!(parse_version(SEQKIT, "seqkit v2.14.0\n").0.as_deref(), Some("2.14.0"));
        assert_eq!(
            parse_version(PLINK2, "PLINK v2.0.0-a.6.9 64-bit\n").0.as_deref(),
            Some("2.0.0-a.6.9")
        );
        assert_eq!(parse_version(FASTP, "fastp 1.4.0\n").0.as_deref(), Some("1.4.0"));
        assert_eq!(
            parse_version(MOSDEPTH, "mosdepth 0.3.15\n").0.as_deref(),
            Some("0.3.15")
        );
        assert_eq!(
            parse_version(JAVA, "openjdk version \"21.0.13.1\" 2026-10-20\n")
                .0
                .as_deref(),
            Some("21.0.13.1")
        );
        assert_eq!(parse_version(UV, "uv 0.14.0 (abcd)\n").0.as_deref(), Some("0.14.0"));
        assert_eq!(
            parse_version(SNPEFF, "SnpEff 5.2 (build 2023-09-29)\n").0.as_deref(),
            Some("5.2")
        );
    }

    #[test]
    fn locate_prefers_managed_and_bundled_dirs() {
        let d = tempfile::tempdir().unwrap();
        let sub = d.path().join("zzfaketool");
        std::fs::create_dir_all(&sub).unwrap();
        let exe = sub.join(exe_name("zzfaketool"));
        std::fs::write(&exe, b"").unwrap();
        let (p, src) = locate("zzfaketool", &[d.path().to_path_buf()]).unwrap();
        assert_eq!(p, exe);
        assert_eq!(src, EngineSource::Bundled);

        let managed = tempfile::tempdir().unwrap();
        let pkg = managed.path().join("zzfaketool").join("1.0");
        std::fs::create_dir_all(pkg.join("nested").join("bin")).unwrap();
        let mexe = pkg.join("nested").join("bin").join(exe_name("zzfaketool"));
        std::fs::write(&mexe, b"").unwrap();
        std::fs::write(managed.path().join("zzfaketool").join("current"), "1.0").unwrap();
        let (mp, msrc) = locate_in("zzfaketool", Some(managed.path()), &[d.path().to_path_buf()]).unwrap();
        assert_eq!(mp, mexe);
        assert_eq!(msrc, EngineSource::Managed);

        assert!(locate("zz-definitely-missing", &[]).is_none());
    }
}
