// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Viper-Boss and GenomeDock contributors

//! GenomeDock service layer. Both the desktop (Tauri) and the NAS/server
//! (Axum) front doors call into [`App`]; business rules live here once.

pub mod assistant;
pub mod chains;
pub mod clinvar;
pub mod config;
pub mod dashboard;
pub mod downloads;
pub mod events;
pub mod files;
pub mod genes;
pub mod genome;
mod instance;
pub mod jobs;
pub mod library;
pub mod monitor;
pub mod references;
pub mod reports;
pub mod settings;
pub mod tools;
mod transform;
pub mod usage;
pub mod vcf;
pub mod workflows;

use crate::config::{AppConfig, Mode};
use crate::events::Event;
use genome_core::paths::PathPolicy;
use genome_core::{AppError, AppResult, ErrorCode};
use genome_storage::Db;
use genome_tools::adapter::AdapterRegistry;
use genome_tools::backend::{self, BackendStatus};
use genome_tools::engine::{self, EngineInfo};
use genome_tools::samtools::Tools;
use serde::de::DeserializeOwned;
use serde::Serialize;
use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::{broadcast, RwLock};
use tokio_util::sync::CancellationToken;

pub use genome_core;
pub use genome_storage;

#[derive(Debug, Clone, Serialize)]
pub struct EngineSet {
    pub samtools: EngineInfo,
    pub bcftools: EngineInfo,
    pub minimap2: EngineInfo,
    pub bgzip: EngineInfo,
    pub tabix: EngineInfo,
    pub aria2c: EngineInfo,
}

pub struct App {
    pub cfg: AppConfig,
    pub db: Db,
    pub policy: PathPolicy,
    pub(crate) workflow_tasks: std::sync::Mutex<HashMap<String, tokio::task::JoinHandle<()>>>,
    pub(crate) network: Arc<RwLock<()>>,
    assistant_slot: Arc<tokio::sync::Mutex<()>>,
    library_slot: Arc<tokio::sync::Mutex<()>>,
    library_revision: std::sync::atomic::AtomicU64,
    offline: std::sync::atomic::AtomicBool,
    pub(crate) tool_lock: RwLock<()>,
    pub(crate) chip_runs: genome::kinship::chip::Registry,
    events: broadcast::Sender<Event>,
    pub engines: RwLock<EngineSet>,
    pub dynamic_engines: RwLock<HashMap<String, EngineInfo>>,
    pub backends: RwLock<BackendStatus>,
    pub adapters: Arc<AdapterRegistry>,
    pub monitor: monitor::Monitor,
    pub jobs: jobs::JobRuntime,
    pub downloads: downloads::DownloadRuntime,
    pub usage: usage::UsageRuntime,
    pub shutdown: CancellationToken,
    background: tokio::sync::Mutex<Vec<tokio::task::JoinHandle<()>>>,
    // Drop after the database and all runtime state, including task owners.
    _instance: instance::Instance,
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
    pub async fn start(cfg: AppConfig) -> AppResult<Arc<App>> {
        Self::start_inner(cfg, false).await
    }

    /// Opt-in for offline-first desktop distributions. Persist the initial
    /// preference before probing backends, recovering jobs or starting aria2.
    /// A user's later explicit choice wins at the next launch.
    pub async fn start_offline_by_default(cfg: AppConfig) -> AppResult<Arc<App>> {
        if cfg.mode != Mode::Desktop {
            return Err(AppError::new(ErrorCode::InvalidInput));
        }
        Self::start_inner(cfg, true).await
    }

    async fn start_inner(mut cfg: AppConfig, offline_default: bool) -> AppResult<Arc<App>> {
        let instance = instance::Instance::acquire(&cfg).await?;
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
        let mut policy = match cfg.mode {
            Mode::Desktop => PathPolicy::new(vec![], true),
            Mode::Server => {
                let mut roots = cfg.allowed_roots.clone();
                roots.push(cfg.public_dir.clone());
                PathPolicy::new(roots, false)
            }
        };
        policy
            .excluded
            .push(genome_core::paths::canonical(&cfg.managed_engines_dir())?);
        policy.excluded.push(genome_core::paths::canonical(&cfg.private_dir())?);
        policy
            .excluded
            .push(genome_core::paths::canonical(&instance::directory(&cfg))?);
        let offline = if offline_default {
            settings::initial_offline(&db)?
        } else {
            db.with(|c| genome_storage::settings::get_or_default(c, "offline"))?
        };
        let engines = probe_engines(&cfg).await;
        let (backends, dynamic_engines) = probe_dynamic_and_backends(&cfg, offline).await;
        tracing::info!(
            samtools = ?engines.samtools.version,
            aria2 = ?engines.aria2c.version,
            java = ?backends.jvm.as_ref().and_then(|j| j.version.clone()),
            "engines probed"
        );
        let perf: settings::PerformanceSettings =
            db.with(|c| genome_storage::settings::get_or_default(c, settings::KEY_PERFORMANCE))?;
        let (tx, _) = broadcast::channel(512);
        let usage = usage::UsageRuntime::new(&cfg)?;
        let app = Arc::new(App {
            policy,
            workflow_tasks: Default::default(),
            network: Arc::new(RwLock::new(())),
            assistant_slot: Arc::new(tokio::sync::Mutex::new(())),
            library_slot: Arc::new(tokio::sync::Mutex::new(())),
            library_revision: std::sync::atomic::AtomicU64::new(0),
            offline: std::sync::atomic::AtomicBool::new(offline),
            tool_lock: RwLock::new(()),
            chip_runs: Default::default(),
            events: tx,
            engines: RwLock::new(engines),
            dynamic_engines: RwLock::new(dynamic_engines),
            backends: RwLock::new(backends),
            adapters: Arc::new(AdapterRegistry::with_builtins()),
            monitor: monitor::Monitor::new(),
            jobs: jobs::JobRuntime::new(perf.cpu_jobs, perf.io_jobs),
            downloads: downloads::DownloadRuntime::default(),
            usage,
            shutdown: CancellationToken::new(),
            background: Default::default(),
            _instance: instance,
            db,
            cfg,
        });
        app.db.call(|c| {
            c.execute("UPDATE workflows SET state='failed', error_message='Interrupted by restart' WHERE state IN ('pending','running')",[]).map_err(genome_core::AppError::internal)?;
            c.execute("UPDATE workflow_steps SET state='failed' WHERE state='running'",[]).map_err(genome_core::AppError::internal)?;
            Ok(())
        }).await?;
        jobs::recover(&app).await?;
        if !offline {
            downloads::start(&app).await;
        }
        if let Err(e) = usage::apply_installer_optout(&app).await {
            tracing::warn!(error = %e.message_en, "could not apply the installer statistics choice");
        }
        app.background.lock().await.extend([
            jobs::spawn_monitor_loop(&app),
            downloads::spawn_sampler(&app),
            usage::spawn_loop(&app),
        ]);
        Ok(app)
    }

    pub fn subscribe(&self) -> broadcast::Receiver<Event> {
        self.events.subscribe()
    }

    pub fn emit(&self, e: Event) {
        if matches!(e, Event::FilesChanged) {
            self.library_revision.fetch_add(1, std::sync::atomic::Ordering::Release);
        }
        let _ = self.events.send(e);
    }

    pub async fn stop(&self) {
        self.shutdown.cancel();
        self.jobs.cancel_all();
        downloads::stop(self).await;
        // Cancellation only wakes the loops. An in-flight blocking monitor
        // sample, for example, still owns the App and its directory lock.
        // Keep each handle until joined, even if a stop caller is cancelled.
        let drain = async {
            let mut tasks = self.background.lock().await;
            while let Some(task) = tasks.last_mut() {
                if task.await.is_err() {
                    tracing::warn!("service background task ended unexpectedly");
                }
                tasks.pop();
            }
        };
        // A stalled network operation must not hang desktop exit. The actual
        // owner keeps the lock until it finishes, even on this timeout.
        if tokio::time::timeout(std::time::Duration::from_secs(5), drain)
            .await
            .is_err()
        {
            tracing::warn!("service background tasks still stopping");
        }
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

    /// User request: return immediately if a job, installer or probe holds
    /// the tools. Keep the permit on this future so cancellation releases it.
    pub async fn reprobe_engines(&self) -> AppResult<EngineSet> {
        let lock = self.tool_lock.try_write().map_err(|_| {
            AppError::new(ErrorCode::InUse).with_messages(
                "工具正在使用、安装、卸载或检测中，请稍后重试",
                "Tools are in use or being installed, removed or checked. Try again shortly.",
            )
        })?;
        Ok(self.reprobe_locked(&lock).await)
    }

    // Install/uninstall already own the write guard. Never acquire it twice.
    async fn reprobe_locked(&self, _lock: &tokio::sync::RwLockWriteGuard<'_, ()>) -> EngineSet {
        let _guard = self.network.read().await;
        let e = probe_engines(&self.cfg).await;
        let (b, dyn_e) = probe_dynamic_and_backends(&self.cfg, self.offline()).await;
        // Cancellation during a probe or lock wait must leave all three
        // caches intact. No yield between the first assignment and the event.
        {
            let mut engines = self.engines.write().await;
            let mut backends = self.backends.write().await;
            let mut dynamic = self.dynamic_engines.write().await;
            *engines = e.clone();
            *backends = b;
            *dynamic = dyn_e;
        }
        self.emit(Event::EnginesChanged);
        e
    }

    pub fn offline(&self) -> bool {
        self.offline.load(std::sync::atomic::Ordering::SeqCst)
    }
    pub async fn online(&self) -> AppResult<tokio::sync::RwLockReadGuard<'_, ()>> {
        let permit = self.network.read().await;
        if self.offline() {
            return Err(
                AppError::new(ErrorCode::Forbidden).with_messages("完全离线模式已阻止联网", "Blocked by offline mode")
            );
        }
        Ok(permit)
    }

    pub async fn set_offline(self: &Arc<Self>, offline: bool) -> AppResult<usage::UsageStatus> {
        // Never report isolation while a network operation is still in flight.
        let _exclusive = self.network.try_write().map_err(|_| {
            AppError::new(ErrorCode::Conflict).with_messages(
                "联网请求仍在进行，请取消安装或稍后重试",
                "Network request in progress. Cancel installation or retry shortly.",
            )
        })?;
        if self.offline() != offline {
            if offline {
                usage::set_enabled(self, false).await?;
                downloads::stop(self).await;
            }
            self.put_setting("offline", offline).await?;
            self.offline.store(offline, std::sync::atomic::Ordering::SeqCst);
            if !offline {
                downloads::start(self).await;
            }
        }
        let status = usage::status(self).await?;
        self.emit(Event::UsageStats(serde_json::json!(status)));
        Ok(status)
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
    let md = None;
    let (samtools, minimap2, bcftools, bgzip, tabix, aria2c) = tokio::join!(
        engine::probe_in(engine::SAMTOOLS, "--version", md, d),
        engine::probe_in("minimap2", "--version", md, d),
        engine::probe_in(engine::BCFTOOLS, "--version", md, d),
        engine::probe_in(engine::BGZIP, "--version", md, d),
        engine::probe_in(engine::TABIX, "--version", md, d),
        engine::probe_in(engine::ARIA2C, "--version", md, d),
    );
    EngineSet {
        samtools,
        minimap2,
        bcftools,
        bgzip,
        tabix,
        aria2c,
    }
}

pub fn total_memory_bytes() -> u64 {
    let mut sys = sysinfo::System::new();
    sys.refresh_memory();
    sys.total_memory()
}

async fn probe_dynamic_and_backends(cfg: &AppConfig, offline: bool) -> (BackendStatus, HashMap<String, EngineInfo>) {
    let managed = cfg.managed_engines_dir();
    let backends = backend::probe_backends(&managed, &cfg.engine_dirs, total_memory_bytes()).await;
    let java_path = backends.jvm.as_ref().filter(|j| j.ok).map(|j| j.path.as_path());
    let mut dyn_engines = HashMap::new();
    let manifest = genome_tools::manifest::load();
    for pkg in manifest.packages {
        if pkg.kind == "runtime" {
            let info = match pkg.id.as_str() {
                "jre21" => backends.jvm.clone(),
                "picard" => transform::picard_info(&managed, &pkg),
                "uv" => backends.python_uv.clone(),
                _ => None,
            };
            if let Some(i) = info {
                dyn_engines.insert(pkg.id, i);
            }
            continue;
        }
        let info = if let Some(jar_name) = &pkg.jar_name {
            if offline {
                continue;
            }
            engine::probe_jar(&pkg.id, jar_name, Some(&managed), java_path).await
        } else {
            let arg = if pkg.id == engine::SEQKIT {
                "version"
            } else {
                "--version"
            };
            engine::probe_in(&pkg.binary_name, arg, Some(&managed), &cfg.engine_dirs).await
        };
        dyn_engines.insert(pkg.id, info);
    }
    (backends, dyn_engines)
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

#[cfg(test)]
mod reprobe_tests {
    use super::*;
    use tokio::time::{timeout, Duration};

    #[tokio::test]
    async fn reprobe_respects_tool_users_and_allows_the_installers_own_refresh() {
        let tmp = tempfile::tempdir().unwrap();
        let cfg = AppConfig {
            mode: Mode::Server,
            data_dir: tmp.path().join("data"),
            public_dir: tmp.path().join("public"),
            engine_dirs: vec![],
            allowed_roots: vec![],
            allow_private_downloads: false,
            platform_label: "test".into(),
            usage_optout_markers: vec![],
        };
        cfg.ensure_dirs().unwrap();
        Db::open(&cfg.db_path())
            .unwrap()
            .with(|db| genome_storage::settings::set(db, "offline", &true))
            .unwrap();
        let app = App::start(cfg).await.unwrap();
        let mut events = app.subscribe();
        let busy = async || {
            let err = timeout(Duration::from_secs(1), app.reprobe_engines())
                .await
                .expect("manual probe queued behind a tool user")
                .unwrap_err();
            assert_eq!(err.code, ErrorCode::InUse);
            assert!(err.detail.is_none());
        };
        let reader = app.tool_lock.read().await;
        busy().await;
        drop(reader);
        let installer = app.tool_lock.write().await;
        busy().await;
        timeout(Duration::from_secs(60), app.reprobe_locked(&installer))
            .await
            .expect("nested tool lock");
        busy().await;
        drop(installer);
        let changes = std::iter::from_fn(|| events.try_recv().ok())
            .filter(|e| matches!(e, Event::EnginesChanged))
            .count();
        assert_eq!(changes, 1);
        app.stop().await;
    }
}
