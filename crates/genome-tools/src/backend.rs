// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Viper-Boss and GenomeDock contributors

//! 4-tier execution backends so GenomeDock can run bioinformatics tools on
//! Windows without requiring users to configure Linux manually:
//! 1. `native` — standalone Win64 / static binaries
//! 2. `jvm` — managed Temurin JRE 21 with automatic `-Xmx` sizing
//! 3. `python_uv` — managed `uv` runtime for isolated Python tool envs
//! 4. `container_or_wsl` — optional Docker (`--network=none`) / WSL2 fallback

use crate::engine::{self, EngineInfo};
use crate::runner::{hide_console, ToolCommand};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolTier {
    Native,
    Jvm,
    PythonUv,
    ContainerOrWsl,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct WslStatus {
    pub available: bool,
    pub detail: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct BackendStatus {
    pub native: bool,
    pub jvm: Option<EngineInfo>,
    pub recommended_jvm_heap_mb: u64,
    pub python_uv: Option<EngineInfo>,
    pub wsl: WslStatus,
    pub docker: Option<EngineInfo>,
}

/// Allocate ~50% of system RAM to managed JVM tools, clamped to 1–16 GiB.
pub fn compute_jvm_heap_mb(total_memory_bytes: u64) -> u64 {
    let total_mb = total_memory_bytes / (1024 * 1024);
    (total_mb / 2).clamp(1024, 16384)
}

/// Build a safe headless JVM invocation for a managed `.jar` tool.
pub fn jvm_command(java: &Path, jar: &Path, max_heap_mb: u64) -> ToolCommand {
    ToolCommand::new(java)
        .arg(format!("-Xmx{}m", max_heap_mb.clamp(256, 65536)))
        .arg("-Djava.awt.headless=true")
        .arg("-jar")
        .arg(jar)
}

/// Convert a Windows drive path (`C:\Users\me\a.bam` or `D:/data/x.vcf`) into
/// its WSL2 mount path (`/mnt/c/Users/me/a.bam`).
pub fn windows_to_wsl_path(path: &Path) -> Option<String> {
    let raw = path.to_string_lossy();
    let bytes = raw.as_bytes();
    if bytes.len() >= 3 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' && (bytes[2] == b'\\' || bytes[2] == b'/')
    {
        let drive = (bytes[0] as char).to_ascii_lowercase();
        let rest = raw[3..].replace('\\', "/");
        return Some(format!("/mnt/{drive}/{rest}"));
    }
    None
}

/// Build a network-isolated Docker invocation using argv only (never a shell).
pub fn docker_command(
    docker: &Path,
    image: &str,
    mounts: &[(PathBuf, String, bool)],
    inner_args: &[String],
) -> ToolCommand {
    let mut cmd = ToolCommand::new(docker).args(["run", "--rm", "--network=none"]);
    for (host, container, read_only) in mounts {
        let mode = if *read_only { ":ro" } else { "" };
        cmd = cmd.arg("-v").arg(format!("{}:{}{mode}", host.display(), container));
    }
    cmd.arg(image).args(inner_args)
}

async fn probe_wsl() -> WslStatus {
    #[cfg(windows)]
    {
        let mut cmd = tokio::process::Command::new("wsl.exe");
        cmd.arg("--status")
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .kill_on_drop(true);
        hide_console(&mut cmd);
        match tokio::time::timeout(std::time::Duration::from_secs(5), cmd.output()).await {
            Ok(Ok(out)) if out.status.success() => {
                let txt = String::from_utf8_lossy(&out.stdout)
                    .lines()
                    .find(|l| !l.trim().is_empty())
                    .map(|l| l.trim().to_string());
                WslStatus {
                    available: true,
                    detail: txt,
                }
            }
            _ => WslStatus {
                available: false,
                detail: None,
            },
        }
    }
    #[cfg(not(windows))]
    {
        let _ = hide_console;
        WslStatus {
            available: false,
            detail: None,
        }
    }
}

pub async fn probe_backends(managed_dir: &Path, engine_dirs: &[PathBuf], total_memory_bytes: u64) -> BackendStatus {
    let (jvm, python_uv, docker, wsl) = tokio::join!(
        engine::probe_in(engine::JAVA, "-version", Some(managed_dir), engine_dirs),
        engine::probe_in(engine::UV, "--version", Some(managed_dir), engine_dirs),
        engine::probe_in(engine::DOCKER, "--version", None, engine_dirs),
        probe_wsl(),
    );
    BackendStatus {
        native: true,
        jvm: Some(jvm),
        recommended_jvm_heap_mb: compute_jvm_heap_mb(total_memory_bytes),
        python_uv: Some(python_uv),
        wsl,
        docker: Some(docker),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jvm_heap_clamps_sensibly() {
        assert_eq!(compute_jvm_heap_mb(1 << 30), 1024); // 1 GiB RAM -> 1024 MB min
        assert_eq!(compute_jvm_heap_mb(8 << 30), 4096); // 8 GiB -> 4096 MB
        assert_eq!(compute_jvm_heap_mb(64 << 30), 16384); // 64 GiB -> 16384 MB max
    }

    #[test]
    fn converts_windows_paths_for_wsl() {
        assert_eq!(
            windows_to_wsl_path(Path::new(r"C:\Users\alice\data\sample.bam")).as_deref(),
            Some("/mnt/c/Users/alice/data/sample.bam")
        );
        assert_eq!(
            windows_to_wsl_path(Path::new("D:/WGS/test.vcf.gz")).as_deref(),
            Some("/mnt/d/WGS/test.vcf.gz")
        );
        assert_eq!(windows_to_wsl_path(Path::new("/home/alice/a.bam")), None);
    }

    #[test]
    fn builds_safe_jvm_and_docker_commands() {
        let j = jvm_command(Path::new("java"), Path::new("snpEff.jar"), 4096);
        let args: Vec<_> = j.args.iter().map(|a| a.to_string_lossy().to_string()).collect();
        assert_eq!(args, ["-Xmx4096m", "-Djava.awt.headless=true", "-jar", "snpEff.jar"]);

        let d = docker_command(
            Path::new("docker"),
            "quay.io/biocontainers/fastp:1.0.1",
            &[(PathBuf::from("/data"), "/work".into(), true)],
            &["fastp".into(), "--version".into()],
        );
        let dargs: Vec<_> = d.args.iter().map(|a| a.to_string_lossy().to_string()).collect();
        assert!(dargs.contains(&"--network=none".to_string()));
        assert!(dargs.contains(&"/data:/work:ro".to_string()));
    }
}
