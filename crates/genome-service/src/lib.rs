// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Viper-Boss and GenomeDock contributors

//! GenomeDock service layer. Both the desktop (Tauri) and the NAS/server
//! (Axum) front doors call into [`App`]; business rules live here once.

pub mod config;
pub mod dashboard;
pub mod downloads;
pub mod events;
pub mod files;
pub mod jobs;
pub mod monitor;
pub mod references;
pub mod settings;
pub mod usage;
pub mod vcf;

use crate::config::{AppConfig, Mode};
use crate::events::Event;
use genome_core::paths::PathPolicy;
use genome_core::{AppError, AppResult, ErrorCode};
use genome_storage::Db;
use genome_tools::engine::{self, EngineInfo};
use genome_tools::samtools::Tools;
use serde::de::DeserializeOwned;
use serde::Serialize;
use std::sync::Arc;
use tokio::sync::{broadcast, RwLock};
use tokio_util::sync::CancellationToken;

pub use genome_core;
pub use genome_storage;

#[derive(Debug, Clone, Serialize)]
pub struct EngineSet {
    pub samtools: EngineInfo,
    pub bcftools: EngineInfo,
    pub bgzip: EngineInfo,
    pub tabix: EngineInfo,
    pub aria2c: EngineInfo,
}

pub struct App {
    pub cfg: AppConfig,
    pub db: Db,
    pub policy: PathPolicy,
    events: broadcast::Sender<Event>,
    pub engines: RwLock<EngineSet>,
    pub monitor: monitor::Monitor,
    pub jobs: jobs::JobRuntime,
    pub downloads: downloads::DownloadRuntime,
    pub usage: usage::UsageRuntime,
    pub shutdown: CancellationToken,
}

#[derive(Debug, Clone, Serialize)]
pub struct About {
    pub name: &'static str,
    pub version: &'static str,
    pub license: &'static str,
    pub copyright: &'static str,
    pub source_url: &'static str,
    pub mode: Mode,
    pub platform: String,
    pub engines: EngineSet,
    pub schema_version: i64,
}

impl App {
    /// Initialise storage, probe engines, recover jobs and start background
    /// loops (job queue, monitor, downloads, usage statistics).
    pub async fn start(mut cfg: AppConfig) -> AppResult<Arc<App>> {
        std::fs::create_dir_all(&cfg.data_dir)?;
        let db = Db::open(&cfg.db_path())?;
        if cfg.mode == Mode::Desktop && std::env::var_os("GENOMEDOCK_PUBLIC_DIR").is_none() {
            let storage: settings::StorageSettings =
                db.with(|c| genome_storage::settings::get_or_default(c, settings::KEY_STORAGE))?;
            let custom = storage.public_dir.trim();
            if !custom.is_empty() {
                let p = std::path::PathBuf::from(custom);
                if p.is_absolute() {
                    if let Err(e) = std::fs::create_dir_all(&p) {
                        tracing::warn!(error = %e, "configured public_dir unavailable; falling back to default");
                    } else {
                        cfg.public_dir = p;
                    }
                } else {
                    tracing::warn!("configured public_dir is not absolute; falling back to default");
                }
            }
        }
        cfg.ensure_dirs()?;
        let policy = match cfg.mode {
            Mode::Desktop => PathPolicy::new(vec![], true),
            Mode::Server => {
                let mut roots = cfg.allowed_roots.clone();
                roots.push(cfg.public_dir.clone());
                PathPolicy::new(roots, false)
            }
        };
        let engines = probe_engines(&cfg).await;
        tracing::info!(
            samtools = ?engines.samtools.version,
            aria2 = ?engines.aria2c.version,
            "engines probed"
        );
        let perf: settings::PerformanceSettings =
            db.with(|c| genome_storage::settings::get_or_default(c, settings::KEY_PERFORMANCE))?;
        let (tx, _) = broadcast::channel(512);
        let usage = usage::UsageRuntime::new(&cfg)?;
        let app = Arc::new(App {
            policy,
            events: tx,
            engines: RwLock::new(engines),
            monitor: monitor::Monitor::new(),
            jobs: jobs::JobRuntime::new(perf.cpu_jobs, perf.io_jobs),
            downloads: downloads::DownloadRuntime::default(),
            usage,
            shutdown: CancellationToken::new(),
            db,
            cfg,
        });
        jobs::recover(&app).await?;
        jobs::spawn_monitor_loop(&app);
        downloads::start(&app).await;
        if let Err(e) = usage::apply_installer_optout(&app).await {
            tracing::warn!(error = %e.message_en, "could not apply the installer statistics choice");
        }
        usage::spawn_loop(&app);
        Ok(app)
    }

    pub fn subscribe(&self) -> broadcast::Receiver<Event> {
        self.events.subscribe()
    }

    pub fn emit(&self, e: Event) {
        let _ = self.events.send(e);
    }

    pub async fn stop(&self) {
        self.shutdown.cancel();
        self.jobs.cancel_all();
        downloads::stop(self).await;
    }

    pub async fn tools(&self) -> AppResult<Tools> {
        let e = self.engines.read().await;
        if !e.samtools.ok {
            return Err(AppError::new(ErrorCode::EngineNotFound).with_detail("samtools"));
        }
        Ok(Tools {
            samtools: e.samtools.path.clone(),
            bgzip: e.bgzip.ok.then(|| e.bgzip.path.clone()),
            tabix: e.tabix.ok.then(|| e.tabix.path.clone()),
            ref_cache: self.cfg.ref_cache_dir(),
        })
    }

    pub async fn reprobe_engines(&self) -> EngineSet {
        let e = probe_engines(&self.cfg).await;
        *self.engines.write().await = e.clone();
        e
    }

    pub async fn get_setting<T: DeserializeOwned + Default + Send + 'static>(&self, key: &'static str) -> AppResult<T> {
        self.db
            .call(move |c| genome_storage::settings::get_or_default(c, key))
            .await
    }

    pub async fn put_setting<T: Serialize + Send + Sync + 'static>(
        &self,
        key: &'static str,
        value: T,
    ) -> AppResult<()> {
        self.db
            .call(move |c| genome_storage::settings::set(c, key, &value))
            .await
    }

    pub async fn about(&self) -> AppResult<About> {
        let schema_version = self.db.call(|c| genome_storage::schema_version(c)).await?;
        Ok(About {
            name: "GenomeDock",
            version: genome_core::VERSION,
            license: "AGPL-3.0-only",
            copyright: "Copyright (C) 2026 Viper-Boss and GenomeDock contributors",
            source_url: genome_core::SOURCE_URL,
            mode: self.cfg.mode,
            platform: self.cfg.platform_label.clone(),
            engines: self.engines.read().await.clone(),
            schema_version,
        })
    }
}

async fn probe_engines(cfg: &AppConfig) -> EngineSet {
    let d = &cfg.engine_dirs;
    let (samtools, bcftools, bgzip, tabix, aria2c) = tokio::join!(
        engine::probe(engine::SAMTOOLS, d),
        engine::probe(engine::BCFTOOLS, d),
        engine::probe(engine::BGZIP, d),
        engine::probe(engine::TABIX, d),
        engine::probe(engine::ARIA2C, d),
    );
    EngineSet {
        samtools,
        bcftools,
        bgzip,
        tabix,
        aria2c,
    }
}

/// Current time as RFC 3339 (UTC, milliseconds).
pub fn now() -> String {
    genome_storage::now()
}

/// Free space of the volume containing `path` (best effort).
pub fn volume_space(path: &std::path::Path) -> Option<(u64, u64)> {
    let canon = genome_core::paths::canonical(path).ok()?;
    let disks = sysinfo::Disks::new_with_refreshed_list();
    disks
        .list()
        .iter()
        .filter(|d| canon.starts_with(d.mount_point()))
        .max_by_key(|d| d.mount_point().as_os_str().len())
        .map(|d| (d.total_space(), d.available_space()))
}
