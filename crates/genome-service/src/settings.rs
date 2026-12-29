// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Viper-Boss and GenomeDock contributors

//! Typed settings stored in the `settings` table.

use serde::{Deserialize, Serialize};

pub const KEY_GENERAL: &str = "general";
pub const KEY_PERFORMANCE: &str = "performance";
pub const KEY_DOWNLOADS: &str = "downloads";
pub const KEY_STORAGE: &str = "storage";
pub const KEY_USAGE_STATS: &str = "usage_stats";
pub const KEY_ONBOARDING: &str = "onboarding";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct GeneralSettings {
    /// "zh-CN" | "en"
    pub language: String,
    /// "light" | "dark" | "system"
    pub theme: String,
}

impl Default for GeneralSettings {
    fn default() -> Self {
        Self {
            language: "zh-CN".into(),
            theme: "system".into(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct PerformanceSettings {
    /// Parallel CPU-heavy jobs (conversions). Default 1.
    pub cpu_jobs: u32,
    /// Parallel light jobs (checks, hashing, index).
    pub io_jobs: u32,
    /// Threads per job; 0 = automatic.
    pub threads: u32,
}

impl Default for PerformanceSettings {
    fn default() -> Self {
        Self {
            cpu_jobs: 1,
            io_jobs: 2,
            threads: 0,
        }
    }
}

impl PerformanceSettings {
    pub fn effective_threads(&self, requested: Option<u32>) -> u32 {
        let max = std::thread::available_parallelism()
            .map(|n| n.get() as u32)
            .unwrap_or(2);
        let t = requested.filter(|t| *t > 0).unwrap_or(if self.threads > 0 {
            self.threads
        } else {
            max.saturating_sub(1).max(1)
        });
        t.clamp(1, max.max(1))
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct DownloadSettings {
    pub max_concurrent: u32,
    /// bytes/s, 0 = unlimited
    pub max_download_speed: u64,
    /// bytes/s, 0 = unlimited
    pub max_upload_speed: u64,
    /// Daily BT upload quota in bytes. `None` = unlimited (explicit choice).
    pub daily_upload_quota: Option<u64>,
    /// After the quota is reached, resume seeding automatically next day.
    pub auto_resume_next_day: bool,
    pub seed_ratio: f64,
    pub seed_time_minutes: u64,
    pub enable_dht: bool,
    pub bt_listen_ports: String,
    /// Prefer the BT swarm (with official web seed) when a resource has a
    /// published torrent.
    pub prefer_bt: bool,
}

impl Default for DownloadSettings {
    fn default() -> Self {
        Self {
            max_concurrent: 3,
            max_download_speed: 0,
            max_upload_speed: 0,
            daily_upload_quota: Some(10 * 1024 * 1024 * 1024),
            auto_resume_next_day: false,
            seed_ratio: 2.0,
            seed_time_minutes: 24 * 60,
            enable_dht: false,
            bt_listen_ports: "6881-6889".into(),
            prefer_bt: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct StorageSettings {
    /// Default output directory for conversions (empty = next to input).
    pub output_dir: String,
    /// Scratch directory for large intermediate files such as `samtools collate`
    /// (empty = output directory).
    pub temp_dir: String,
    /// Desktop override for downloads and reference genomes (empty = default
    /// `app_local_data_dir/public`). Ignored in Server mode or when
    /// `GENOMEDOCK_PUBLIC_DIR` is set.
    pub public_dir: String,
    /// Minimum free space to keep on the output volume (bytes).
    pub low_water_bytes: u64,
}

impl Default for StorageSettings {
    fn default() -> Self {
        Self {
            output_dir: String::new(),
            temp_dir: String::new(),
            public_dir: String::new(),
            low_water_bytes: 5 * 1024 * 1024 * 1024,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct UsageStatsSettings {
    /// None means no recorded decision. Only an explicit true enables NKN.
    pub enabled: Option<bool>,
    pub last_signed_at: Option<String>,
    pub last_error: Option<String>,
    /// Fingerprint (path + mtime) of the installer opt-out marker that was
    /// last applied, so a later "turn on" in the app is not overridden again
    /// on the next start, while a new "no" in a later installer is honoured.
    pub installer_optout_seen: Option<String>,
    /// NKN nodes added by the user (tried first).
    pub rpc_nodes: Vec<String>,
}

impl UsageStatsSettings {
    /// Missing settings in new and upgraded databases both require opt-in.
    pub fn is_enabled(&self) -> bool {
        self.enabled == Some(true)
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct OnboardingState {
    pub completed: bool,
    pub completed_at: Option<String>,
}

/// Called only by an offline-first desktop build. Make both initial choices
/// in one transaction. A stored false is a deliberate network preference.
pub(crate) fn initial_offline(db: &genome_storage::Db) -> genome_core::AppResult<bool> {
    use genome_core::AppError;
    use genome_storage::settings::{get, get_or_default, set};
    db.with(|conn| {
        let tx = conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .map_err(AppError::internal)?;
        if let Some(value) = get::<bool>(&tx, "offline")? {
            return Ok(value);
        }
        // Existing installs can predate the offline switch. Preserve their
        // completed onboarding even if they never wrote that particular key.
        if get_or_default::<OnboardingState>(&tx, KEY_ONBOARDING)?.completed {
            return Ok(false);
        }
        let mut usage: UsageStatsSettings = get_or_default(&tx, KEY_USAGE_STATS)?;
        usage.enabled = Some(false);
        set(&tx, KEY_USAGE_STATS, &usage)?;
        set(&tx, "offline", &true)?;
        tx.commit().map_err(AppError::internal)?;
        Ok(true)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn initial_offline_respects_saved_choices_and_rolls_back_both_settings() {
        use genome_storage::{
            settings::{get, set},
            Db,
        };
        let db = Db::open_in_memory().unwrap();
        db.with(|c| {
            c.execute_batch(
                "CREATE TRIGGER refuse_offline BEFORE INSERT ON settings WHEN NEW.key='offline'
                 BEGIN SELECT RAISE(ABORT, 'test'); END;",
            )
            .unwrap();
            Ok(())
        })
        .unwrap();
        assert!(initial_offline(&db).is_err());
        db.with(|c| {
            assert!(get::<UsageStatsSettings>(c, KEY_USAGE_STATS)?.is_none());
            assert!(get::<bool>(c, "offline")?.is_none());
            c.execute_batch("DROP TRIGGER refuse_offline").unwrap();
            Ok(())
        })
        .unwrap();
        assert!(initial_offline(&db).unwrap());
        db.with(|c| {
            set(c, "offline", &false)?;
            set(
                c,
                KEY_USAGE_STATS,
                &UsageStatsSettings {
                    enabled: Some(true),
                    ..Default::default()
                },
            )
        })
        .unwrap();
        assert!(!initial_offline(&db).unwrap());
        db.with(|c| {
            assert_eq!(
                get::<UsageStatsSettings>(c, KEY_USAGE_STATS)?.unwrap().enabled,
                Some(true)
            );
            Ok(())
        })
        .unwrap();
        let old = Db::open_in_memory().unwrap();
        old.with(|c| {
            set(
                c,
                KEY_ONBOARDING,
                &OnboardingState {
                    completed: true,
                    completed_at: None,
                },
            )
        })
        .unwrap();
        assert!(!initial_offline(&old).unwrap());
    }

    #[test]
    fn defaults_are_safe() {
        let d = DownloadSettings::default();
        assert_eq!(d.daily_upload_quota, Some(10 << 30));
        assert!(!d.enable_dht && !d.prefer_bt);
        assert!(!UsageStatsSettings::default().is_enabled());
        for (saved, enabled) in [
            ("{}", false),
            (r#"{"enabled":null}"#, false),
            (r#"{"enabled":false}"#, false),
            (r#"{"enabled":true}"#, true),
        ] {
            let usage: UsageStatsSettings = serde_json::from_str(saved).unwrap();
            assert_eq!(usage.is_enabled(), enabled);
        }
        let p = PerformanceSettings::default();
        assert_eq!(p.cpu_jobs, 1);
        assert!(p.effective_threads(Some(10_000)) >= 1);
        // partial JSON fills in defaults
        let s: DownloadSettings = serde_json::from_str(r#"{"max_concurrent": 5}"#).unwrap();
        assert_eq!(s.max_concurrent, 5);
        assert!(!s.enable_dht && !s.prefer_bt);
        let old: DownloadSettings = serde_json::from_str(r#"{"enable_dht":true}"#).unwrap();
        assert!(old.enable_dht, "a saved preference remains visible on upgrade");
        let st: StorageSettings = serde_json::from_str(r#"{"output_dir": "/tmp"}"#).unwrap();
        assert_eq!(st.output_dir, "/tmp");
        assert!(st.temp_dir.is_empty());
        assert!(st.public_dir.is_empty());
        assert_eq!(st.low_water_bytes, 5 << 30);
    }
}
