// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Viper-Boss and GenomeDock contributors

//! Anonymous user counting on the NKN blockchain (see `genome-nkn`).
//!
//! * The NKN identity is generated locally on first start (no network).
//! * Statistics are ON by default. The first-run wizard explains them and
//!   offers a switch; nothing is sent before the wizard is completed or
//!   after the user turns them off (Settings → Privacy). A check-in is
//!   signed at most once per 24 h.
//! * The installers (Windows setup, fnOS wizard, Docker env) also ask; a
//!   "no" there leaves a marker file that switches statistics off before
//!   anything is sent (see [`apply_installer_optout`]).
//! * Counts are read from the chain and cached.

use crate::events::Event;
use crate::settings::{UsageStatsSettings, KEY_USAGE_STATS};
use crate::App;
use genome_core::{AppError, AppResult};
use genome_nkn::{Counts, Identity, Rpc, TOPICS};
use serde::Serialize;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub struct UsageRuntime {
    identity: Identity,
    rpc: Rpc,
    pub created_now: bool,
    counts: Mutex<Option<(Counts, Instant, String)>>,
    last_count_error: Mutex<Option<String>>,
}

#[derive(Debug, Clone, Serialize)]
pub struct TopicInfo {
    pub key: &'static str,
    pub topic: &'static str,
    pub expiry_days: u32,
    pub duration_blocks: u32,
}

#[derive(Debug, Clone, Serialize)]
pub struct UsageStatus {
    pub address: String,
    pub public_key: String,
    /// Effective setting (on unless the user switched it off)
    pub enabled: Option<bool>,
    pub last_signed_at: Option<String>,
    pub next_sign_at: Option<String>,
    pub last_error: Option<String>,
    pub counts: Option<Counts>,
    pub counts_updated_at: Option<String>,
    pub counts_error: Option<String>,
    pub topics: Vec<TopicInfo>,
    pub interval_hours: u64,
}

impl UsageRuntime {
    pub fn new(cfg: &crate::config::AppConfig) -> AppResult<Self> {
        let (identity, created_now) = Identity::load_or_create(&cfg.nkn_identity_path(), &crate::now())
            .map_err(|e| AppError::internal(format!("NKN identity: {e}")))?;
        if created_now {
            tracing::info!(address = %identity.address(), "generated new NKN address");
        }
        let endpoints = std::env::var("GENOMEDOCK_NKN_RPC")
            .ok()
            .map(|v| {
                v.split(',')
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
                    .collect::<Vec<_>>()
            })
            .filter(|v| !v.is_empty());
        let rpc = match endpoints {
            Some(e) => Rpc::new(e),
            None => Rpc::default_endpoints(),
        };
        Ok(Self {
            identity,
            rpc,
            created_now,
            counts: Mutex::new(None),
            last_count_error: Mutex::new(None),
        })
    }

    pub fn address(&self) -> String {
        self.identity.address()
    }
}

fn parse_time(s: &str) -> Option<chrono::DateTime<chrono::Utc>> {
    chrono::DateTime::parse_from_rfc3339(s)
        .ok()
        .map(|d| d.with_timezone(&chrono::Utc))
}

pub async fn status(app: &App) -> AppResult<UsageStatus> {
    let s: UsageStatsSettings = app.get_setting(KEY_USAGE_STATS).await?;
    let u = &app.usage;
    let cached = u.counts.lock().unwrap_or_else(|p| p.into_inner()).clone();
    let next = s
        .last_signed_at
        .as_deref()
        .and_then(parse_time)
        .map(|t| (t + chrono::Duration::hours(24)).to_rfc3339_opts(chrono::SecondsFormat::Secs, true));
    Ok(UsageStatus {
        address: u.identity.address(),
        public_key: u.identity.public_key_hex(),
        enabled: Some(s.is_enabled()),
        next_sign_at: if s.is_enabled() { next } else { None },
        last_signed_at: s.last_signed_at,
        last_error: s.last_error,
        counts: cached.as_ref().map(|c| c.0.clone()),
        counts_updated_at: cached.map(|c| c.2),
        counts_error: u.last_count_error.lock().unwrap_or_else(|p| p.into_inner()).clone(),
        topics: TOPICS
            .iter()
            .map(|t| TopicInfo {
                key: t.key,
                topic: t.topic,
                expiry_days: t.expiry_days,
                duration_blocks: t.duration_blocks(),
            })
            .collect(),
        interval_hours: genome_nkn::HEARTBEAT_INTERVAL.as_secs() / 3600,
    })
}

fn marker_fingerprint(path: &std::path::Path) -> Option<String> {
    let meta = std::fs::metadata(path).ok()?;
    if !meta.is_file() {
        return None;
    }
    let mtime = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    Some(format!("{}@{mtime}", path.display()))
}

/// If an installer recorded "statistics declined" and that choice has not
/// been applied yet, switch statistics off. Runs before the check-in loop
/// starts, so nothing is sent for a declined installation.
pub async fn apply_installer_optout(app: &App) -> AppResult<()> {
    let Some(fp) = app.cfg.usage_optout_files().iter().find_map(|p| marker_fingerprint(p)) else {
        return Ok(());
    };
    let mut s: UsageStatsSettings = app.get_setting(KEY_USAGE_STATS).await?;
    if s.installer_optout_seen.as_deref() == Some(fp.as_str()) {
        return Ok(());
    }
    tracing::info!("anonymous statistics declined during installation: turned off");
    s.enabled = Some(false);
    s.installer_optout_seen = Some(fp);
    app.put_setting(KEY_USAGE_STATS, s).await
}

/// Record the user's decision and act on it immediately.
pub async fn set_enabled(app: &Arc<App>, enabled: bool) -> AppResult<UsageStatus> {
    let mut s: UsageStatsSettings = app.get_setting(KEY_USAGE_STATS).await?;
    s.enabled = Some(enabled);
    app.put_setting(KEY_USAGE_STATS, s).await?;
    if enabled {
        let app2 = app.clone();
        tokio::spawn(async move {
            tick(&app2, true).await;
        });
    } else {
        *app.usage.counts.lock().unwrap_or_else(|p| p.into_inner()) = None;
    }
    status(app).await
}

async fn emit_status(app: &App) {
    if let Ok(s) = status(app).await {
        if let Ok(v) = serde_json::to_value(s) {
            app.emit(Event::UsageStats(v));
        }
    }
}

/// Refresh counts (at most every 10 minutes unless forced).
pub async fn refresh_counts(app: &App, force: bool) {
    let fresh = app
        .usage
        .counts
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .as_ref()
        .is_some_and(|c| c.1.elapsed() < Duration::from_secs(600));
    if fresh && !force {
        return;
    }
    match genome_nkn::fetch_counts(&app.usage.rpc).await {
        Ok(c) => {
            *app.usage.counts.lock().unwrap_or_else(|p| p.into_inner()) = Some((c, Instant::now(), crate::now()));
            *app.usage.last_count_error.lock().unwrap_or_else(|p| p.into_inner()) = None;
        }
        Err(e) => {
            *app.usage.last_count_error.lock().unwrap_or_else(|p| p.into_inner()) = Some(e.0);
        }
    }
}

/// Sign a check-in if due (every 24 h), then refresh counts.
async fn tick(app: &Arc<App>, force_counts: bool) {
    let Ok(mut s) = app.get_setting::<UsageStatsSettings>(KEY_USAGE_STATS).await else {
        return;
    };
    if !s.is_enabled() {
        return;
    }
    // The first check-in happens only after the first-run wizard, where the
    // statistics (on by default) are explained and can be switched off.
    let onboarded = app
        .get_setting::<crate::settings::OnboardingState>(crate::settings::KEY_ONBOARDING)
        .await
        .map(|o| o.completed)
        .unwrap_or(false);
    if !onboarded {
        return;
    }
    let due = s
        .last_signed_at
        .as_deref()
        .and_then(parse_time)
        .is_none_or(|t| chrono::Utc::now() - t >= chrono::Duration::hours(24));
    let mut signed = false;
    if due {
        let meta: &[u8] = &[];
        match genome_nkn::heartbeat(&app.usage.identity, &app.usage.rpc, meta).await {
            Ok(hashes) => {
                tracing::info!(txs = hashes.len(), "NKN usage check-in signed");
                s.last_signed_at = Some(crate::now());
                s.last_error = None;
                signed = true;
            }
            Err(e) => {
                tracing::warn!(error = %e, "NKN usage check-in failed");
                s.last_error = Some(e.0);
            }
        }
        let _ = app.put_setting(KEY_USAGE_STATS, s).await;
    }
    refresh_counts(app, force_counts || signed).await;
    emit_status(app).await;
}

pub fn spawn_loop(app: &Arc<App>) {
    let app = app.clone();
    tokio::spawn(async move {
        // small delay so start-up is not slowed down
        tokio::select! {
            _ = app.shutdown.cancelled() => return,
            _ = tokio::time::sleep(Duration::from_secs(20)) => {}
        }
        loop {
            tick(&app, false).await;
            tokio::select! {
                _ = app.shutdown.cancelled() => break,
                // re-check hourly; signing itself happens once per 24 h
                _ = tokio::time::sleep(Duration::from_secs(3600)) => {}
            }
        }
    });
}
