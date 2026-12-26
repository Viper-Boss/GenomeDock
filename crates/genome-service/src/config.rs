// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Viper-Boss and GenomeDock contributors

//! Runtime configuration supplied by the front door (desktop or server).

use serde::Serialize;
use std::path::PathBuf;

/// Name of the marker file that records "statistics declined at install time".
pub const USAGE_OPTOUT_FILE: &str = "usage-stats.off";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    /// Windows/Linux desktop (Tauri). Single local user; files are picked
    /// with the OS dialog; the API only listens on 127.0.0.1 with a token.
    Desktop,
    /// NAS / server (fnOS, Docker). Browser access with admin login; file
    /// access limited to the authorised roots.
    Server,
}

#[derive(Debug, Clone)]
pub struct AppConfig {
    pub mode: Mode,
    /// Application data (database, logs, identity, engine state).
    pub data_dir: PathBuf,
    /// Public resources (downloads, reference genomes). Kept separate from
    /// personal data; the only place BitTorrent may read or write.
    pub public_dir: PathBuf,
    /// Directories searched for bundled engines.
    pub engine_dirs: Vec<PathBuf>,
    /// Server mode: directories users may register/write files in.
    pub allowed_roots: Vec<PathBuf>,
    /// Allow downloads from private/LAN addresses (off by default: SSRF).
    pub allow_private_downloads: bool,
    /// Human friendly platform label, e.g. "fnOS x86_64".
    pub platform_label: String,
    /// Files written by an installer (Windows NSIS, fnOS wizard, Docker env)
    /// when the user declined the anonymous statistics during installation.
    /// `<data_dir>/usage-stats.off` is always checked as well.
    pub usage_optout_markers: Vec<PathBuf>,
}

impl AppConfig {
    pub fn db_path(&self) -> PathBuf {
        self.data_dir.join("genomedock.db")
    }

    pub fn ref_cache_dir(&self) -> PathBuf {
        self.data_dir.join("ref_cache")
    }

    pub fn downloads_dir(&self) -> PathBuf {
        self.public_dir.join("downloads")
    }

    pub fn references_dir(&self) -> PathBuf {
        self.public_dir.join("references")
    }

    pub fn private_dir(&self) -> PathBuf {
        self.data_dir.join("local-analysis")
    }

    pub fn managed_engines_dir(&self) -> PathBuf {
        self.data_dir.join("managed-engines")
    }

    pub fn aria2_state_dir(&self) -> PathBuf {
        self.data_dir.join("aria2")
    }

    pub fn nkn_identity_path(&self) -> PathBuf {
        self.data_dir.join("nkn_identity.json")
    }

    /// Reachable NKN nodes found on the network (cache).
    pub fn nkn_nodes_path(&self) -> PathBuf {
        self.data_dir.join("nkn_nodes.json")
    }

    /// All installer opt-out marker files to check at start-up.
    pub fn usage_optout_files(&self) -> Vec<PathBuf> {
        let mut v = self.usage_optout_markers.clone();
        v.push(self.data_dir.join(USAGE_OPTOUT_FILE));
        v
    }

    pub fn ensure_dirs(&self) -> std::io::Result<()> {
        for d in [
            self.data_dir.clone(),
            self.public_dir.clone(),
            self.ref_cache_dir(),
            self.downloads_dir(),
            self.references_dir(),
            self.managed_engines_dir(),
            self.private_dir(),
            self.aria2_state_dir(),
        ] {
            std::fs::create_dir_all(d)?;
        }
        Ok(())
    }
}
