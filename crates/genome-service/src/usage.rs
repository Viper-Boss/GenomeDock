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
//! * Counts are read from the chain and cached. After a check-in the app
//!   waits until the subscription is written to a block (~20 s per block)
//!   and only then re-reads the counts; a check-in that does not reach the
//!   chain within 5 minutes is retried at the next hourly check.
//! * NKN nodes: user nodes (Settings) → `GENOMEDOCK_NKN_RPC` → nodes
//!   discovered from the network (neighbours of a reachable node, probed and
//!   cached in `nkn_nodes.json`) → built-in seeds. The node that answered
//!   last is always tried first.

use crate::events::Event;
use crate::settings::{UsageStatsSettings, KEY_USAGE_STATS};
use crate::App;
use genome_core::{AppError, AppResult};
use genome_nkn::{Counts, Identity, Rpc, TOPICS};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Nodes discovered from the network are re-checked once a day.
const DISCOVERY_INTERVAL: Duration = Duration::from_secs(24 * 3600);
const MAX_DISCOVERED: usize = 12;
const MAX_USER_NODES: usize = 20;
/// How long to wait for a check-in to be written to a block.
const CONFIRM_POLL: Duration = Duration::from_secs(20);
const CONFIRM_ATTEMPTS: u32 = 15;
pub const NOT_CONFIRMED: &str =
    "check-in was sent but did not reach the chain within 5 minutes; it will be retried at the next hourly check";

#[derive(Default)]
struct ChainState {
    counts: Option<(Counts, Instant, String)>,
    count_error: Option<String>,
    height: Option<u64>,
    own_expires_at: Option<u64>,
    pending_since: Option<String>,
    last_refresh: Option<Instant>,
}

#[derive(Default, Serialize, Deserialize)]
struct NodeCache {
    nodes: Vec<String>,
    updated_at: Option<String>,
}

pub struct UsageRuntime {
    identity: Identity,
    rpc: Rpc,
    pub created_now: bool,
    /// `GENOMEDOCK_NKN_RPC`: when set, only these (and user) nodes are used.
    env_nodes: Vec<String>,
    nodes_path: PathBuf,
    discovered: Mutex<(NodeCache, Option<Instant>)>,
    chain: Mutex<ChainState>,
    confirming: AtomicBool,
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
    pub offline: bool,
    pub decided: bool,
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
    /// A check-in was sent and is waiting to be written to a block.
    pub pending_since: Option<String>,
    /// Latest block height seen.
    pub chain_height: Option<u64>,
    /// Block height at which this installation's 24 h subscription expires
    /// (0 = not on chain).
    pub own_expires_at: Option<u64>,
    /// Node that answered the most recent request.
    pub rpc_node: Option<String>,
    pub custom_nodes: Vec<String>,
    pub discovered_nodes: usize,
    pub nodes_updated_at: Option<String>,
    /// `GENOMEDOCK_NKN_RPC` is set (discovery and built-in seeds are off).
    pub nodes_from_env: bool,
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

impl UsageRuntime {
    pub fn new(cfg: &crate::config::AppConfig) -> AppResult<Self> {
        let (identity, created_now) = Identity::load_or_create(&cfg.nkn_identity_path(), &crate::now())
            .map_err(|e| AppError::internal(format!("NKN identity: {e}")))?;
        if created_now {
            tracing::info!("generated local usage identity");
        }
        let env_nodes: Vec<String> = std::env::var("GENOMEDOCK_NKN_RPC")
            .ok()
            .map(|v| v.split(',').filter_map(genome_nkn::normalize_node).collect())
            .unwrap_or_default();
        let nodes_path = cfg.nkn_nodes_path();
        let cache: NodeCache = std::fs::read(&nodes_path)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        let rt = Self {
            identity,
            rpc: Rpc::new(vec![]),
            created_now,
            env_nodes,
            nodes_path,
            discovered: Mutex::new((cache, None)),
            chain: Mutex::new(ChainState::default()),
            confirming: AtomicBool::new(false),
        };
        rt.apply_nodes(&[]);
        Ok(rt)
    }

    pub fn address(&self) -> String {
        self.identity.address()
    }

    /// Rebuild the node list: user nodes → env nodes, or user nodes →
    /// discovered nodes → built-in seeds.
    fn apply_nodes(&self, user: &[String]) {
        let mut v: Vec<String> = user.to_vec();
        if self.env_nodes.is_empty() {
            v.extend(lock(&self.discovered).0.nodes.iter().cloned());
            v.extend(genome_nkn::default_rpc());
        } else {
            v.extend(self.env_nodes.iter().cloned());
        }
        self.rpc.set_endpoints(v);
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
    let next = s
        .last_signed_at
        .as_deref()
        .and_then(parse_time)
        .map(|t| (t + chrono::Duration::hours(24)).to_rfc3339_opts(chrono::SecondsFormat::Secs, true));
    let (discovered_nodes, nodes_updated_at) = {
        let d = lock(&u.discovered);
        (d.0.nodes.len(), d.0.updated_at.clone())
    };
    let c = lock(&u.chain);
    Ok(UsageStatus {
        address: u.identity.address(),
        public_key: u.identity.public_key_hex(),
        offline: app.offline(),
        decided: s.enabled.is_some(),
        enabled: Some(!app.offline() && s.is_enabled()),
        next_sign_at: if s.is_enabled() { next } else { None },
        last_signed_at: s.last_signed_at,
        last_error: s.last_error,
        counts: c.counts.as_ref().map(|c| c.0.clone()),
        counts_updated_at: c.counts.as_ref().map(|c| c.2.clone()),
        counts_error: c.count_error.clone(),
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
        pending_since: c.pending_since.clone(),
        chain_height: c.height,
        own_expires_at: c.own_expires_at,
        rpc_node: u.rpc.last_good(),
        custom_nodes: s.rpc_nodes,
        discovered_nodes,
        nodes_updated_at,
        nodes_from_env: !u.env_nodes.is_empty(),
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
    let _permit = if enabled { Some(app.online().await?) } else { None };
    let mut s: UsageStatsSettings = app.get_setting(KEY_USAGE_STATS).await?;
    s.enabled = Some(enabled);
    app.put_setting(KEY_USAGE_STATS, s).await?;
    if enabled {
        let app2 = app.clone();
        tokio::spawn(async move {
            tick(&app2, true).await;
        });
    } else {
        let mut c = lock(&app.usage.chain);
        c.counts = None;
        c.pending_since = None;
    }
    status(app).await
}

/// Save the user's own NKN nodes (IP, `host:port` or URL). They are tried
/// before discovered nodes and the built-in seeds.
pub async fn set_nodes(app: &Arc<App>, nodes: &[String]) -> AppResult<UsageStatus> {
    let _permit = app.online().await?;
    let mut list = Vec::new();
    for n in nodes.iter().filter(|n| !n.trim().is_empty()) {
        let Some(url) = genome_nkn::normalize_node(n) else {
            return Err(AppError::invalid(
                format!("无效的节点地址：{}", n.trim()),
                format!("invalid node address: {}", n.trim()),
            ));
        };
        if !list.contains(&url) {
            list.push(url);
        }
    }
    if list.len() > MAX_USER_NODES {
        return Err(AppError::invalid(
            format!("最多 {MAX_USER_NODES} 个节点"),
            format!("at most {MAX_USER_NODES} nodes"),
        ));
    }
    let mut s: UsageStatsSettings = app.get_setting(KEY_USAGE_STATS).await?;
    s.rpc_nodes = list;
    app.usage.apply_nodes(&s.rpc_nodes);
    let enabled = s.enabled == Some(true);
    app.put_setting(KEY_USAGE_STATS, s).await?;
    if enabled {
        refresh_chain(app, true).await;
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

/// Re-read counts, block height and this installation's subscription.
/// Cached for 10 minutes unless `force`; forced reads are limited to one
/// every 5 seconds.
async fn refresh_chain(app: &App, force: bool) {
    {
        let c = lock(&app.usage.chain);
        let since = c.last_refresh.map(|t| t.elapsed());
        if since.is_some_and(|d| d < Duration::from_secs(if force { 5 } else { 600 })) {
            return;
        }
    }
    lock(&app.usage.chain).last_refresh = Some(Instant::now());
    let rpc = &app.usage.rpc;
    let counts = genome_nkn::fetch_counts(rpc).await;
    let height = rpc.latest_block_height().await.ok();
    let own = rpc
        .subscription_expiry(TOPICS[0].topic, &app.usage.identity.public_key_hex())
        .await
        .ok();
    let mut c = lock(&app.usage.chain);
    match counts {
        Ok(n) => {
            c.counts = Some((n, Instant::now(), crate::now()));
            c.count_error = None;
        }
        Err(e) => c.count_error = Some(e.0),
    }
    c.height = height.or(c.height);
    c.own_expires_at = own.or(c.own_expires_at);
}

/// Manual refresh from the UI: re-read everything now.
pub async fn refresh(app: &Arc<App>) -> AppResult<UsageStatus> {
    let _permit = app.online().await?;
    let s: UsageStatsSettings = app.get_setting(KEY_USAGE_STATS).await?;
    if s.enabled == Some(true) {
        app.usage.apply_nodes(&s.rpc_nodes);
        refresh_chain(app, true).await;
        emit_status(app).await;
    }
    status(app).await
}

/// Ask the network for more nodes (neighbours of a reachable node), keep
/// the reachable ones and remember them for the next start.
pub async fn discover(app: &App, force: bool) -> AppResult<UsageStatus> {
    let _permit = app.online().await?;
    discover_inner(app, force).await
}

async fn discover_inner(app: &App, force: bool) -> AppResult<UsageStatus> {
    let u = &app.usage;
    let s: UsageStatsSettings = app.get_setting(KEY_USAGE_STATS).await?;
    if s.enabled != Some(true) || !u.env_nodes.is_empty() {
        return status(app).await;
    }
    let due = {
        let d = lock(&u.discovered);
        d.0.nodes.is_empty() || d.1.is_none_or(|t| t.elapsed() >= DISCOVERY_INTERVAL)
    };
    if !due && !force {
        return status(app).await;
    }
    lock(&u.discovered).1 = Some(Instant::now());
    // keep cached nodes that still answer, add new neighbours
    let old = lock(&u.discovered).0.nodes.clone();
    let mut nodes: Vec<String> = u.rpc.probe_nodes(old).await.into_iter().map(|(n, _)| n).collect();
    match u.rpc.discover_nodes(MAX_DISCOVERED).await {
        Ok(found) => {
            for n in found {
                if !nodes.contains(&n) {
                    nodes.push(n);
                }
            }
        }
        Err(e) => tracing::info!(error = %e, "NKN node discovery failed"),
    }
    nodes.truncate(MAX_DISCOVERED);
    tracing::info!(nodes = nodes.len(), "NKN nodes discovered");
    let cache = NodeCache {
        nodes,
        updated_at: Some(crate::now()),
    };
    if let Ok(b) = serde_json::to_vec_pretty(&cache) {
        let tmp = u.nodes_path.with_extension("tmp");
        if std::fs::write(&tmp, b).is_ok() {
            let _ = std::fs::rename(&tmp, &u.nodes_path);
        }
    }
    lock(&u.discovered).0 = cache;
    u.apply_nodes(&s.rpc_nodes);
    status(app).await
}

/// After a check-in: wait until the 24 h subscription is in a block, then
/// re-read the counts. If it never arrives, allow a retry within the hour.
fn spawn_confirm(app: &Arc<App>, height_before: Option<u64>) {
    if app.usage.confirming.swap(true, Ordering::SeqCst) {
        return;
    }
    let app = app.clone();
    tokio::spawn(async move {
        let me = app.usage.identity.public_key_hex();
        let need = height_before
            .map(|h| h + TOPICS[0].duration_blocks() as u64)
            .unwrap_or(1);
        let mut confirmed = false;
        for _ in 0..CONFIRM_ATTEMPTS {
            tokio::select! {
                _ = app.shutdown.cancelled() => break,
                _ = tokio::time::sleep(CONFIRM_POLL) => {}
            }
            let Ok(_permit) = app.online().await else {
                break;
            };
            if !app
                .get_setting::<UsageStatsSettings>(KEY_USAGE_STATS)
                .await
                .is_ok_and(|s| s.enabled == Some(true))
            {
                break;
            }
            if let Ok(exp) = app.usage.rpc.subscription_expiry(TOPICS[0].topic, &me).await {
                if exp >= need {
                    lock(&app.usage.chain).own_expires_at = Some(exp);
                    confirmed = true;
                    break;
                }
            }
        }
        lock(&app.usage.chain).pending_since = None;
        if confirmed && !app.offline() {
            tracing::info!("NKN usage check-in confirmed on chain");
            lock(&app.usage.chain).last_refresh = None;
            let _ = refresh(&app).await;
        } else if !app.shutdown.is_cancelled() && !app.offline() {
            tracing::warn!("NKN usage check-in not confirmed on chain");
            if let Ok(mut s) = app.get_setting::<UsageStatsSettings>(KEY_USAGE_STATS).await {
                s.last_signed_at = None;
                s.last_error = Some(NOT_CONFIRMED.to_string());
                let _ = app.put_setting(KEY_USAGE_STATS, s).await;
            }
        }
        app.usage.confirming.store(false, Ordering::SeqCst);
        emit_status(&app).await;
    });
}

/// Sign a check-in if due (every 24 h), then refresh counts.
async fn tick(app: &Arc<App>, force_counts: bool) {
    let Ok(_permit) = app.online().await else {
        return;
    };
    let Ok(mut s) = app.get_setting::<UsageStatsSettings>(KEY_USAGE_STATS).await else {
        return;
    };
    if s.enabled != Some(true) {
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
    app.usage.apply_nodes(&s.rpc_nodes);
    let _ = discover_inner(app, false).await;
    let due = s
        .last_signed_at
        .as_deref()
        .and_then(parse_time)
        .is_none_or(|t| chrono::Utc::now() - t >= chrono::Duration::hours(24));
    if due && !app.usage.confirming.load(Ordering::SeqCst) {
        let height_before = app.usage.rpc.latest_block_height().await.ok();
        let meta: &[u8] = &[];
        match genome_nkn::heartbeat(&app.usage.identity, &app.usage.rpc, meta).await {
            Ok(hashes) => {
                tracing::info!(txs = hashes.len(), "NKN usage check-in signed");
                s.last_signed_at = Some(crate::now());
                s.last_error = None;
                let _ = app.put_setting(KEY_USAGE_STATS, s).await;
                lock(&app.usage.chain).pending_since = Some(crate::now());
                spawn_confirm(app, height_before);
            }
            Err(e) => {
                tracing::warn!(error = %e, "NKN usage check-in failed");
                s.last_error = Some(e.0);
                let _ = app.put_setting(KEY_USAGE_STATS, s).await;
            }
        }
    }
    refresh_chain(app, force_counts).await;
    emit_status(app).await;
}

pub fn spawn_loop(app: &Arc<App>) -> tokio::task::JoinHandle<()> {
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
    })
}
