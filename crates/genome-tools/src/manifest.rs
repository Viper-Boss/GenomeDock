// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Viper-Boss and GenomeDock contributors

//! Declarative catalogue of on-demand bioinformatics runtimes and tools.

use crate::backend::ToolTier;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct ToolManifest {
    pub schema: u32,
    pub note: String,
    pub packages: Vec<ToolPackage>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct ToolPackage {
    pub id: String,
    pub name: String,
    /// "runtime" | "tool"
    pub kind: String,
    pub tier: ToolTier,
    pub version: String,
    pub license: String,
    pub homepage: String,
    pub description_zh: String,
    pub description_en: String,
    pub requires_runtime: Option<String>,
    pub docker_image: Option<String>,
    pub binary_name: String,
    pub jar_name: Option<String>,
    pub artifacts: BTreeMap<String, PackageArtifact>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct PackageArtifact {
    pub url: String,
    /// "zip" | "tar_gz" | "raw"
    pub archive: String,
    pub checksum_algo: Option<String>,
    pub checksum: Option<String>,
    pub size_mb: u32,
}

impl ToolPackage {
    pub fn artifact_for_platform(&self, platform: &str) -> Option<&PackageArtifact> {
        let a = self.artifacts.get(platform).or_else(|| self.artifacts.get("any"))?;
        (a.url.starts_with("https://")
            && !a.url.to_ascii_lowercase().contains("latest")
            && a.url.replace("%2B", "+").contains(&self.version)
            && a.checksum_algo.as_deref() == Some("sha256")
            && a.checksum
                .as_ref()
                .is_some_and(|v| v.len() == 64 && v.bytes().all(|b| b.is_ascii_hexdigit())))
        .then_some(a)
    }

    pub fn artifact_for_current_platform(&self) -> Option<&PackageArtifact> {
        self.artifact_for_platform(current_platform())
    }
}

pub fn current_platform() -> &'static str {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("windows", "x86_64") => "windows-x64",
        ("windows", "aarch64") => "windows-arm64",
        ("linux", "x86_64") => "linux-x64",
        ("linux", "aarch64") => "linux-arm64",
        ("macos", "aarch64") => "macos-arm64",
        ("macos", "x86_64") => "macos-x64",
        _ => "unknown",
    }
}

pub fn load() -> ToolManifest {
    serde_json::from_str(include_str!("../resources/tools-manifest.json")).expect("valid built-in tools-manifest.json")
}

pub fn find_package(id: &str) -> Option<ToolPackage> {
    load().packages.into_iter().find(|p| p.id == id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manifest_is_valid_and_https_only() {
        let m = load();
        assert_eq!(m.schema, 1);
        for id in ["jre21", "uv", "seqkit", "plink2", "fastp", "mosdepth", "snpeff"] {
            assert!(m.packages.iter().any(|p| p.id == id), "missing {id}");
        }
        for pkg in &m.packages {
            assert!(pkg.homepage.starts_with("https://"), "{}", pkg.id);
            for (plat, a) in &pkg.artifacts {
                assert!(pkg.artifact_for_platform(plat).is_some(), "{}/{plat}", pkg.id);
                assert!(a.url.starts_with("https://"), "{}/{plat}", pkg.id);
                assert!(matches!(a.archive.as_str(), "zip" | "tar_gz" | "raw"));
            }
        }
    }
}
