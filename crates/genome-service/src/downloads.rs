// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Viper-Boss and GenomeDock contributors

//! Download manager on top of aria2: public resources over HTTPS or
//! BitTorrent (with official web seeds), daily BT upload quota, speed
//! history and post-download reference import.

use crate::events::Event;
use crate::references::ImportSource;
use crate::settings::{DownloadSettings, KEY_DOWNLOADS};
use crate::App;
use base64::Engine as _;
use genome_core::model::DownloadRecord;
use genome_core::{AppError, AppResult, ErrorCode};
use genome_download::aria2::{Aria2, Aria2Config, Status};
use genome_download::manifest;
use genome_download::quota::{self, Quota, QuotaStatus};
use genome_download::url_guard;
use genome_storage::downloads::{self as store, NewDownload};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::RwLock;

const SPEED_HISTORY: usize = 900; // 30 min at 2 s

#[derive(Debug, Clone, Serialize)]
pub struct SpeedPoint {
    pub time: String,
    pub download_bps: u64,
    pub upload_bps: u64,
}

#[derive(Default)]
pub struct DownloadRuntime {
    aria2: RwLock<Option<Arc<Aria2>>>,
    // Serialise changes to the daemon, its counters and its ledger. Never
    // hold this while downloading a checksum, resolving names or importing.
    control: tokio::sync::Mutex<()>,
    upload_limit: Mutex<Option<u64>>,
    speed: Mutex<VecDeque<SpeedPoint>>,
    engine_error: Mutex<Option<String>>,
    last_date: Mutex<Option<String>>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct AddRequest {
    pub uri: Option<String>,
    pub torrent_base64: Option<String>,
    pub resource_id: Option<String>,
    /// For catalogue resources: force HTTPS even if a torrent exists.
    pub force_http: bool,
    /// One request, one explicit opt-in. Older clients use HTTPS.
    pub allow_reference_bt: bool,
    pub client_request_id: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct EngineState {
    pub running: bool,
    pub dht_enabled: bool,
    pub version: Option<String>,
    pub error: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct DownloadsView {
    pub items: Vec<DownloadRecord>,
    pub download_bps: u64,
    pub upload_bps: u64,
    pub active: usize,
    pub quota: QuotaStatus,
    pub engine: EngineState,
    pub speed_history: Vec<SpeedPoint>,
}

/// `thunder://` link for handing a URL to an installed Xunlei/Thunder
/// client (external application delegation; Windows only in the UI).
pub fn thunder_link(url: &str) -> String {
    format!(
        "thunder://{}",
        base64::engine::general_purpose::STANDARD.encode(format!("AA{url}ZZ"))
    )
}

async fn engine(app: &App) -> AppResult<Arc<Aria2>> {
    app.downloads.aria2.read().await.clone().ok_or_else(|| {
        let detail = app
            .downloads
            .engine_error
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
            .unwrap_or_else(|| "aria2c".into());
        AppError::new(ErrorCode::EngineNotFound).with_detail(detail)
    })
}

fn aria2_config(app: &App, bin: PathBuf, s: &DownloadSettings) -> Aria2Config {
    Aria2Config {
        binary: bin,
        dir: app.cfg.downloads_dir(),
        state_dir: app.cfg.aria2_state_dir(),
        max_concurrent: s.max_concurrent,
        bt_listen_ports: s.bt_listen_ports.clone(),
        enable_dht: s.enable_dht,
        seed_ratio: s.seed_ratio,
        seed_time_minutes: s.seed_time_minutes,
        max_download_limit: s.max_download_speed,
        max_upload_limit: s.max_upload_speed,
        user_agent: format!("GenomeDock/{}", genome_core::VERSION),
        ca_certificate: ["/etc/ssl/certs/ca-certificates.crt", "/etc/pki/tls/certs/ca-bundle.crt"]
            .iter()
            .map(PathBuf::from)
            .find(|p| cfg!(unix) && p.exists()),
    }
}

fn engine_error(e: genome_download::aria2::Aria2Error) -> AppError {
    AppError::new(ErrorCode::EngineFailed).with_detail(e.0)
}

fn set_limit_cache(app: &App, limit: u64) {
    *app.downloads.upload_limit.lock().unwrap_or_else(|p| p.into_inner()) = Some(limit);
}

async fn disable(app: &App, a: &Aria2) {
    // Never leave a daemon uploading after losing control of a safety
    // setting. Do not touch any unrelated aria2 process on the machine.
    a.terminate().await;
    *app.downloads.aria2.write().await = None;
    *app.downloads.engine_error.lock().unwrap_or_else(|p| p.into_inner()) =
        Some("下载保护无法确认，请重启下载服务 / Cannot verify upload protection. Restart downloads.".into());
}

async fn quota_for(app: &App, settings: &DownloadSettings) -> AppResult<QuotaStatus> {
    let now = quota::now_local();
    let date = quota::local_date_of(&now);
    let used = app
        .db
        .call(move |c| store::usage_for(c, &date))
        .await?
        .map(|u| u.bytes_sampled)
        .unwrap_or(0);
    Ok(quota::status_with_speed(
        &now,
        used,
        Quota {
            bytes: settings.daily_upload_quota,
        },
        settings.max_upload_speed,
    ))
}

pub async fn quota_today(app: &App) -> AppResult<QuotaStatus> {
    let s: DownloadSettings = app.get_setting(KEY_DOWNLOADS).await?;
    quota_for(app, &s).await
}

async fn managed(app: &App) -> AppResult<Vec<DownloadRecord>> {
    app.db.call(|c| store::managed(c)).await
}

fn reference_bt_allowed(req: &AddRequest, settings: &DownloadSettings, quota: &QuotaStatus) -> bool {
    req.allow_reference_bt && settings.prefer_bt && !req.force_http && !quota.bt_blocked
}

fn quota_pause(rec: &mut DownloadRecord) {
    rec.status = "paused".into();
    rec.quota_paused = true;
    rec.download_speed = 0;
    rec.upload_speed = 0;
    rec.connections = 0;
    rec.error_message = Some("今日 BT 上传额度不足，已暂停 / Paused to protect today's BT quota".into());
}

async fn restore(app: &App, a: &Aria2, quota: &QuotaStatus, automatic: bool) -> AppResult<()> {
    // All session entries were loaded paused, even legacy sessions. Only
    // registrations in the database can be resumed. Removed, unknown or
    // manually paused entries never get an unpause RPC.
    let previous_day: Option<String> = app.get_setting(LAST_QUOTA_DAY).await?;
    let next_day = previous_day.is_some_and(|date| date < quota.local_date);
    let recs = managed(app).await?;
    app.db
        .call(|c| {
            c.execute(
                "UPDATE downloads SET upload_bytes_last_sample = 0 WHERE upload_bytes_last_sample <> 0",
                [],
            )
            .map_err(AppError::internal)?;
            Ok(())
        })
        .await?;
    for mut rec in recs {
        rec.upload_bytes_last_sample = 0;
        let Some(gid) = rec.aria_gid.clone() else { continue };
        let from_quota = rec.is_bt() && rec.status == "paused" && rec.quota_paused && automatic && next_day;
        if rec.status == "paused" && !from_quota {
            continue;
        }
        if !rec.is_bt() {
            let checked = a
                .rpc
                .tell_status(&gid)
                .await
                .map_err(engine_error)
                .and_then(|st| check_transfer_type(&rec, &st));
            if let Err(e) = checked {
                rec.status = "error".into();
                rec.error_message = Some(format!("{} / {}", e.message_zh, e.message_en));
                save(app, &rec).await?;
                continue;
            }
        }
        if rec.is_bt() && quota.bt_blocked {
            quota_pause(&mut rec);
        } else if a.rpc.unpause(&gid).await.is_ok() {
            rec.status = "waiting".into();
            rec.error_message = None;
            rec.quota_paused = false;
        } else if rec.status == "seeding" && rec.finished_at.is_some() {
            // aria2 may omit completed seeds from saved sessions.
            rec.status = "complete".into();
            rec.upload_speed = 0;
        } else {
            rec.status = "error".into();
            rec.error_message = Some("无法恢复下载，请手动重试 / Could not restore download. Retry manually.".into());
            rec.quota_paused = false;
        }
        save(app, &rec).await?;
    }
    Ok(())
}

const LAST_QUOTA_DAY: &str = "downloads_quota_day";

// Older releases followed torrent metadata in ordinary HTTP responses and
// stored the child GID without changing the source type. A legacy web row
// must never silently authorize peer traffic after a restart or retry.
fn check_transfer_type(rec: &DownloadRecord, status: &Status) -> AppResult<()> {
    if !rec.is_bt() && (status.info_hash.is_some() || status.bittorrent.is_some() || !status.followed_by.is_empty()) {
        return Err(AppError::new(ErrorCode::Conflict).with_messages(
            "原链接关联了 BT 任务。请移除旧记录并重新选择下载方式。",
            "This URL was linked to a BT task. Remove the old entry and choose the source again.",
        ));
    }
    Ok(())
}

async fn begin(app: &App, binary: PathBuf) -> AppResult<Aria2> {
    let s: DownloadSettings = app.get_setting(KEY_DOWNLOADS).await?;
    let quota = quota_for(app, &s).await?;
    let mut cfg = aria2_config(app, binary, &s);
    cfg.max_upload_limit = quota.effective_upload_bps;
    let a = Aria2::start(&cfg).await.map_err(engine_error)?;
    restore(app, &a, &quota, s.auto_resume_next_day).await?;
    set_limit_cache(app, quota.effective_upload_bps);
    app.put_setting(LAST_QUOTA_DAY, quota.local_date.clone()).await?;
    *app.downloads.last_date.lock().unwrap_or_else(|p| p.into_inner()) = Some(quota.local_date);
    Ok(a)
}

pub async fn start(app: &Arc<App>) {
    let _guard = app.downloads.control.lock().await;
    if app.offline() || app.downloads.aria2.read().await.is_some() {
        return;
    }
    let eng = app.engines.read().await.aria2c.clone();
    if !eng.ok {
        *app.downloads.engine_error.lock().unwrap_or_else(|p| p.into_inner()) = Some("aria2c not found".into());
        tracing::warn!("aria2c not found; downloads disabled");
    } else {
        match begin(app, eng.path).await {
            Ok(a) => {
                tracing::info!(version = %a.version, "aria2 started");
                *app.downloads.aria2.write().await = Some(Arc::new(a));
                *app.downloads.engine_error.lock().unwrap_or_else(|p| p.into_inner()) = None;
            }
            Err(e) => {
                tracing::error!(code = ?e.code, "aria2 failed to start");
                *app.downloads.engine_error.lock().unwrap_or_else(|p| p.into_inner()) =
                    Some("无法启动下载服务，请检查引擎及限额 / Check download engine and quota settings.".into());
            }
        }
    }
}

pub async fn stop(app: &App) {
    let _guard = app.downloads.control.lock().await;
    if let Some(a) = app.downloads.aria2.write().await.take() {
        // Finish charging the last measured bytes before stopping. This
        // does not change a user's pause or the requested restart policy.
        if let Ok(recs) = managed(app).await {
            for mut rec in recs.into_iter().filter(|r| r.is_bt()) {
                if let Some(gid) = &rec.aria_gid {
                    let _ = a.rpc.pause(gid).await;
                    if let Ok(status) = a.rpc.tell_status(gid).await {
                        let _ = record_upload(app, &mut rec, status.upload_length).await;
                    }
                }
            }
        }
        a.stop().await;
    }
}

// A quota edit can narrow an active limit, including to zero, immediately.
// A zero rate would mean unlimited to aria2 so the last small reserve uses
// 1 B/s plus a pause of *only* BT tasks.
async fn protect(app: &App, a: &Aria2, s: &DownloadSettings, q: &QuotaStatus, full: bool) -> AppResult<()> {
    let bps = q.effective_upload_bps;
    let changed = *app.downloads.upload_limit.lock().unwrap_or_else(|p| p.into_inner()) != Some(bps);
    if changed || full {
        let mut opts = json!({"max-overall-upload-limit": bps.to_string()});
        if full {
            opts["max-overall-download-limit"] = json!(s.max_download_speed.to_string());
            opts["max-concurrent-downloads"] = json!(s.max_concurrent.to_string());
            opts["seed-ratio"] = json!(format!("{:.2}", s.seed_ratio));
            opts["seed-time"] = json!(s.seed_time_minutes.to_string());
        }
        a.rpc.change_global_option(opts).await.map_err(engine_error)?;
        a.rpc
            .verify_speed_limits(s.max_download_speed, bps)
            .await
            .map_err(engine_error)?;
        set_limit_cache(app, bps);
    }
    if q.bt_blocked {
        for mut rec in managed(app)
            .await?
            .into_iter()
            .filter(|r| r.is_bt() && r.status != "paused")
        {
            let Some(gid) = rec.aria_gid.clone() else { continue };
            if a.rpc.pause(&gid).await.is_err() {
                // An already-completed or already-paused task is safe.
                // A rejected pause with an active peer cannot be ignored.
                let st = a.rpc.tell_status(&gid).await.map_err(engine_error)?;
                if !matches!(st.status.as_str(), "complete" | "paused" | "removed" | "error") {
                    return Err(AppError::new(ErrorCode::EngineFailed));
                }
                if st.status != "paused" {
                    continue;
                }
            }
            quota_pause(&mut rec);
            save(app, &rec).await?;
        }
    }
    Ok(())
}

pub async fn apply_settings(app: &App, s: &DownloadSettings) -> AppResult<()> {
    if s.max_download_speed > i64::MAX as u64
        || s.max_upload_speed > i64::MAX as u64
        || s.daily_upload_quota.is_some_and(|q| q > i64::MAX as u64)
    {
        return Err(AppError::invalid("速度或配额超出范围", "Rate or quota out of range"));
    }
    let _guard = app.downloads.control.lock().await;
    let a = app.downloads.aria2.read().await.clone();
    if let Some(a) = &a {
        let q = quota_for(app, s).await?;
        if let Err(e) = protect(app, a, s, &q, true).await {
            disable(app, a).await;
            return Err(e);
        }
    }
    if let Err(e) = app.put_setting(KEY_DOWNLOADS, s.clone()).await {
        if let Some(a) = a {
            disable(app, &a).await;
        }
        return Err(e);
    }
    emit_view(app).await;
    Ok(())
}

// Check again just before admitting a task, including on a manual resume
// between two samples. Do not rely on a preflight from before a DNS lookup.
async fn guarded_budget(app: &App, a: &Aria2, s: &DownloadSettings) -> AppResult<QuotaStatus> {
    let q = quota_for(app, s).await?;
    if let Err(e) = protect(app, a, s, &q, false).await {
        disable(app, a).await;
        return Err(e);
    }
    Ok(q)
}

async fn fetch_checksum(r: &manifest::Resource) -> Option<(String, String)> {
    let c = r.checksum.as_ref()?;
    if let Some(v) = &c.value {
        return Some((c.algo.clone(), v.clone()));
    }
    let url = c.source_url.as_ref()?;
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(20))
        .build()
        .ok()?;
    let text = client
        .get(url)
        .send()
        .await
        .ok()?
        .error_for_status()
        .ok()?
        .text()
        .await
        .ok()?;
    manifest::find_checksum(&text, &r.file_name()).map(|v| (c.algo.clone(), v))
}

pub async fn add(app: &Arc<App>, req: AddRequest) -> AppResult<DownloadRecord> {
    let _permit = app.online().await?;
    engine(app).await?;
    let mut new = NewDownload {
        is_public_resource: true,
        client_request_id: req.client_request_id.clone(),
        ..Default::default()
    };
    let mut torrent: Option<Vec<u8>> = None;

    if let Some(rid) = req.resource_id.as_deref() {
        let m = manifest::load();
        let r = m
            .resources
            .iter()
            .find(|r| r.id == rid)
            .ok_or_else(AppError::not_found)?
            .clone();
        new.name = r.file_name();
        new.resource_id = Some(r.id.clone());
        new.post_action = Some("import_reference".into());
        let (algo, v) = fetch_checksum(&r).await.ok_or_else(|| {
            AppError::new(ErrorCode::ChecksumFailed).with_messages(
                "无法取得参考文件的校验值，请重试或手动导入已核实的 FASTA",
                "No reference checksum available. Retry or import a verified FASTA.",
            )
        })?;
        new.checksum_algo = Some(algo);
        new.checksum_expected = Some(v);
        new.source_kind = "http".into();
        new.source_uri = r.url.clone();
        new.url_redacted = url_guard::redact(&r.url);
        if req.allow_reference_bt && !req.force_http {
            torrent = r.torrent();
        }
    } else if let Some(b64t) = req.torrent_base64.as_deref() {
        let data = base64::engine::general_purpose::STANDARD
            .decode(b64t.trim())
            .map_err(|_| AppError::invalid("种子文件无效", "Invalid torrent file"))?;
        if data.len() > 8 << 20 {
            return Err(AppError::invalid("种子文件过大", "Torrent file too large"));
        }
        let summary = genome_download::torrent::inspect(&data).map_err(|e| {
            AppError::invalid("种子文件无效或包含不安全路径", "Invalid or unsafe torrent").with_detail(e)
        })?;
        new.source_kind = "torrent".into();
        new.name = summary.name.clone();
        new.source_uri = format!("torrent:{}", summary.info_hash);
        new.url_redacted = format!("torrent:{}", summary.info_hash);
        new.total_bytes = Some(summary.total_length);
        torrent = Some(data);
    } else if let Some(uri) = req.uri.as_deref().map(str::trim).filter(|u| !u.is_empty()) {
        let kind = url_guard::classify(uri)
            .map_err(|e| AppError::invalid("链接格式不受支持", "Unsupported link").with_detail(e))?;
        if kind != url_guard::SourceKind::Magnet {
            let (u, allow) = (uri.to_string(), app.cfg.allow_private_downloads);
            tokio::task::spawn_blocking(move || url_guard::check_ssrf(&u, allow))
                .await
                .map_err(AppError::internal)?
                .map_err(|e| {
                    AppError::new(ErrorCode::Forbidden)
                        .with_messages(
                            "不允许下载本机或内网地址",
                            "Downloads from local/private addresses are not allowed",
                        )
                        .with_detail(e)
                })?;
        }
        new.source_kind = kind.as_str().into();
        new.name = url_guard::file_name_from_url(uri).unwrap_or_else(|| "download".into());
        new.source_uri = uri.to_string();
        new.url_redacted = url_guard::redact(uri);
    } else {
        return Err(AppError::invalid(
            "请输入下载链接或选择种子文件",
            "Enter a link or choose a torrent",
        ));
    }

    let _guard = app.downloads.control.lock().await;
    let a = engine(app).await?;
    let settings: DownloadSettings = app.get_setting(KEY_DOWNLOADS).await?;
    let quota_status = guarded_budget(app, &a, &settings).await?;
    if new.resource_id.is_some() {
        if torrent.is_some() && reference_bt_allowed(&req, &settings, &quota_status) {
            new.source_kind = "torrent".into();
            new.url_redacted = format!("BT (web seed: {})", new.url_redacted);
        } else {
            torrent = None;
        }
    } else if matches!(new.source_kind.as_str(), "torrent" | "magnet") && quota_status.bt_blocked {
        return Err(AppError::new(ErrorCode::DownloadQuotaReached));
    }

    // Each download gets its own directory inside the public downloads area.
    let sub = uuid::Uuid::new_v4().simple().to_string();
    let dir = app.cfg.downloads_dir().join(&sub[..12]);
    std::fs::create_dir_all(&dir)?;
    new.target_dir = dir.to_string_lossy().to_string();
    let (mut rec, created) = {
        let n = new.clone();
        app.db.call(move |c| store::insert(c, &n)).await?
    };
    if !created {
        let _ = std::fs::remove_dir(&dir);
        return Ok(rec);
    }
    let mut opts = json!({"dir": new.target_dir});
    if rec.is_bt() {
        // A lost RPC response or interrupted SQLite commit must not leave
        // an untracked BT transfer running.
        opts["pause"] = json!("true");
    }
    let gid = match &torrent {
        Some(t) => {
            opts["check-integrity"] = json!("true");
            a.rpc.add_torrent(t, opts).await
        }
        None => a.rpc.add_uri(&[new.source_uri.clone()], opts).await,
    };
    match gid {
        Ok(g) => {
            rec.aria_gid = Some(g);
            rec.status = "waiting".into();
        }
        Err(e) => {
            rec.status = "error".into();
            rec.error_message = Some(e.0);
        }
    }
    save(app, &rec).await?;
    if rec.is_bt() {
        activate_registered(app, &a, &mut rec).await?;
    }
    emit_view(app).await;
    Ok(rec)
}

async fn activate_registered(app: &App, a: &Aria2, rec: &mut DownloadRecord) -> AppResult<()> {
    if let Some(gid) = &rec.aria_gid {
        if a.rpc.unpause(gid).await.is_err() {
            rec.status = "paused".into();
            rec.error_message = Some("无法确认任务已启动，请检查下载状态 / Check whether the download started.".into());
            save(app, rec).await?;
            return Err(AppError::new(ErrorCode::EngineFailed));
        }
    }
    Ok(())
}

async fn get_rec(app: &App, id: &str) -> AppResult<DownloadRecord> {
    let id = id.to_string();
    app.db
        .call(move |c| store::get(c, &id))
        .await?
        .ok_or_else(AppError::not_found)
}

async fn save(app: &App, rec: &DownloadRecord) -> AppResult<()> {
    let r = rec.clone();
    app.db.call(move |c| store::save(c, &r)).await
}

pub async fn pause(app: &App, id: &str) -> AppResult<DownloadRecord> {
    let _guard = app.downloads.control.lock().await;
    let mut rec = get_rec(app, id).await?;
    let a = engine(app).await?;
    if let Some(g) = rec.aria_gid.as_ref().filter(|_| rec.status != "paused") {
        a.rpc
            .pause(g)
            .await
            .map_err(|e| AppError::new(ErrorCode::EngineFailed).with_detail(e.0))?;
    }
    rec.status = "paused".into();
    rec.quota_paused = false;
    rec.error_message = None;
    save(app, &rec).await?;
    emit_view(app).await;
    Ok(rec)
}

pub async fn resume(app: &Arc<App>, id: &str) -> AppResult<DownloadRecord> {
    let _permit = app.online().await?;
    let _guard = app.downloads.control.lock().await;
    let mut rec = get_rec(app, id).await?;
    if !matches!(rec.status.as_str(), "paused" | "error") {
        return Err(AppError::new(ErrorCode::Conflict));
    }
    let a = engine(app).await?;
    if rec.is_bt() {
        let settings: DownloadSettings = app.get_setting(KEY_DOWNLOADS).await?;
        if guarded_budget(app, &a, &settings).await?.bt_blocked {
            return Err(AppError::new(ErrorCode::DownloadQuotaReached));
        }
    }
    let resumed = match &rec.aria_gid {
        // A timeout is ambiguous. Never create a second transfer when
        // aria2 might already have accepted a resume.
        Some(g) => match a.rpc.tell_status(g).await {
            Ok(st) => {
                check_transfer_type(&rec, &st)?;
                if st.status == "paused" {
                    a.rpc.unpause(g).await.map_err(engine_error)?;
                    true
                } else {
                    matches!(st.status.as_str(), "waiting" | "active")
                }
            }
            Err(e) if e.0.contains("is not found") => false,
            Err(e) => return Err(engine_error(e)),
        },
        None => false,
    };
    if !resumed {
        // Engine lost the task (e.g. after an error): re-add from source.
        if rec.source_kind == "torrent" {
            let m = manifest::load();
            let t = rec
                .resource_id
                .as_ref()
                .and_then(|rid| m.resources.iter().find(|r| &r.id == rid))
                .and_then(|r| r.torrent())
                .ok_or_else(|| {
                    AppError::new(ErrorCode::Conflict).with_messages(
                        "无法恢复该种子任务，请重新添加种子",
                        "Cannot resume this torrent; add it again",
                    )
                })?;
            rec.aria_gid = Some(
                a.rpc
                    .add_torrent(
                        &t,
                        json!({"dir": rec.target_dir, "check-integrity": "true", "pause": "true"}),
                    )
                    .await
                    .map_err(|e| AppError::new(ErrorCode::EngineFailed).with_detail(e.0))?,
            );
        } else {
            rec.aria_gid = Some(
                a.rpc
                    .add_uri(
                        &[rec.source_uri.clone()],
                        json!({"dir": rec.target_dir, "pause": "true"}),
                    )
                    .await
                    .map_err(|e| AppError::new(ErrorCode::EngineFailed).with_detail(e.0))?,
            );
        }
        rec.upload_bytes_last_sample = 0;
    }
    rec.status = "waiting".into();
    rec.quota_paused = false;
    rec.error_message = None;
    save(app, &rec).await?;
    if !resumed {
        activate_registered(app, &a, &mut rec).await?;
    }
    emit_view(app).await;
    Ok(rec)
}

/// Stop a download. With `delete_files`, its directory inside the public
/// downloads area is removed (never anything outside it, and never files a
/// reference genome still uses).
pub async fn remove(app: &App, id: &str, delete_files: bool) -> AppResult<()> {
    let _guard = app.downloads.control.lock().await;
    let mut rec = get_rec(app, id).await?;
    let delete_dir = if delete_files {
        let dir = PathBuf::from(&rec.target_dir);
        let root = genome_core::paths::canonical(&app.cfg.downloads_dir())?;
        let canon = genome_core::paths::canonical(&dir).unwrap_or(dir.clone());
        if !canon.starts_with(&root) || canon == root {
            return Err(AppError::new(ErrorCode::PathForbidden));
        }
        let refs = crate::references::list(app).await?;
        if refs.iter().any(|r| Path::new(&r.fasta_path).starts_with(&canon)) {
            return Err(AppError::new(ErrorCode::InUse).with_messages(
                "该下载的文件正被参考基因组使用，请先删除参考基因组",
                "A reference genome uses these files; delete the reference first",
            ));
        }
        Some(canon)
    } else {
        None
    };
    if let Some(g) = rec.aria_gid.clone().as_deref() {
        match engine(app).await {
            Ok(a) => {
                if rec.is_bt() {
                    let _ = a.rpc.pause(g).await;
                    if let Ok(st) = a.rpc.tell_status(g).await {
                        record_upload(app, &mut rec, st.upload_length).await?;
                    }
                }
                let result = a.rpc.remove(g).await;
                if matches!(rec.status.as_str(), "waiting" | "active" | "paused" | "seeding") {
                    result.map_err(|e| AppError::new(ErrorCode::EngineFailed).with_detail(e.0))?;
                }
            }
            Err(e) if matches!(rec.status.as_str(), "waiting" | "active" | "paused" | "seeding") => return Err(e),
            Err(_) => {}
        }
    }
    if let Some(dir) = delete_dir {
        if dir.exists() {
            std::fs::remove_dir_all(&dir)?;
        }
    }
    rec.status = "removed".into();
    save(app, &rec).await?;
    emit_view(app).await;
    Ok(())
}

pub async fn view(app: &App, group: &str) -> AppResult<DownloadsView> {
    let g = group.to_string();
    let items = app.db.call(move |c| store::list(c, &g)).await?;
    let quota = quota_today(app).await?;
    let a = app.downloads.aria2.read().await.clone();
    let (download_bps, upload_bps) = app
        .downloads
        .speed
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .back()
        .map(|p| (p.download_bps, p.upload_bps))
        .unwrap_or((0, 0));
    Ok(DownloadsView {
        active: items
            .iter()
            .filter(|d| matches!(d.status.as_str(), "active" | "seeding" | "waiting"))
            .count(),
        items,
        download_bps,
        upload_bps,
        quota,
        engine: EngineState {
            running: a.is_some(),
            dht_enabled: a.as_ref().is_some_and(|aria| aria.dht_enabled),
            version: a.as_ref().map(|a| a.version.clone()),
            error: app
                .downloads
                .engine_error
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .clone(),
        },
        speed_history: app
            .downloads
            .speed
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .iter()
            .cloned()
            .collect(),
    })
}

async fn emit_view(app: &App) {
    if let Ok(v) = view(app, "all").await {
        if let Ok(j) = serde_json::to_value(&v) {
            app.emit(Event::DownloadsUpdated(j));
        }
    }
}

fn map_status(st: &Status) -> String {
    match st.status.as_str() {
        "active" if st.is_seeding() => "seeding".into(),
        "active" => "active".into(),
        "waiting" => "waiting".into(),
        "paused" => "paused".into(),
        "complete" => "complete".into(),
        "removed" => "removed".into(),
        "error" => "error".into(),
        other => other.to_string(),
    }
}

pub(crate) fn spawn_sampler(app: &Arc<App>) -> tokio::task::JoinHandle<()> {
    let app = app.clone();
    tokio::spawn(async move {
        loop {
            tokio::select! {
                _ = app.shutdown.cancelled() => break,
                _ = tokio::time::sleep(Duration::from_secs(2)) => {}
            }
            if let Err(e) = sample_once(&app).await {
                tracing::debug!(error = %e, "download sampler");
            }
        }
    })
}

async fn record_upload(app: &App, rec: &mut DownloadRecord, count: u64) -> AppResult<()> {
    if !rec.is_bt() {
        return Ok(());
    }
    let delta = quota::upload_delta(rec.upload_bytes_last_sample, count);
    if delta == 0 && rec.upload_bytes_last_sample == count {
        return Ok(());
    }
    let now = quota::now_local();
    let date = quota::local_date_of(&now);
    let tz = quota::timezone_label(&now);
    rec.upload_bytes_lifetime = rec
        .upload_bytes_lifetime
        .checked_add(delta)
        .filter(|n| *n <= i64::MAX as u64)
        .ok_or_else(|| AppError::new(ErrorCode::EngineFailed))?;
    rec.upload_bytes_last_sample = count;
    let row = rec.clone();
    app.db
        .call(move |c| {
            let settings: DownloadSettings = genome_storage::settings::get_or_default(c, KEY_DOWNLOADS)?;
            store::save_sample(c, &row, &date, &tz, delta, settings.daily_upload_quota)
        })
        .await
}

async fn sample_once(app: &Arc<App>) -> AppResult<()> {
    let control = app.downloads.control.lock().await;
    let Some(a) = app.downloads.aria2.read().await.clone() else {
        return Ok(());
    };
    let sample = sample_locked(app, &a).await;
    if sample.is_err() {
        disable(app, &a).await;
    }
    drop(control);
    let (completed, changed) = sample?;
    for rec in completed {
        on_complete(app, rec).await;
    }
    if changed {
        emit_view(app).await;
    }
    Ok(())
}

async fn sample_locked(app: &App, a: &Aria2) -> AppResult<(Vec<DownloadRecord>, bool)> {
    let settings: DownloadSettings = app.get_setting(KEY_DOWNLOADS).await?;
    let recs = managed(app).await?;
    let mut changed = !recs.is_empty();
    let mut completed = Vec::new();
    for mut rec in recs {
        let gid = rec.aria_gid.clone().unwrap_or_default();
        let st = match a.rpc.tell_status(&gid).await {
            Ok(s) => s,
            Err(e) => {
                if e.0.contains("is not found") {
                    rec.status = "error".into();
                    rec.error_message = Some(
                        "下载引擎中已找不到该任务，可点击继续重新开始 / task lost by engine; resume to restart".into(),
                    );
                    rec.quota_paused = false;
                    save(app, &rec).await?;
                } else if rec.is_bt() {
                    return Err(engine_error(e));
                }
                continue;
            }
        };
        record_upload(app, &mut rec, st.upload_length).await?;
        if let Some(next) = st.followed_by.first() {
            // --pause-metadata=true means no unmetered child can start.
            // Move the link to the child *before* deciding to allow upload.
            if !rec.is_bt() || st.followed_by.len() != 1 {
                return Err(AppError::new(ErrorCode::EngineFailed));
            }
            rec.aria_gid = Some(next.clone());
            rec.upload_bytes_last_sample = 0;
            if rec.status != "paused" {
                if quota_for(app, &settings).await?.bt_blocked {
                    quota_pause(&mut rec);
                } else {
                    save(app, &rec).await?;
                    a.rpc.unpause(next).await.map_err(engine_error)?;
                    rec.status = "waiting".into();
                }
            }
            save(app, &rec).await?;
            continue;
        }
        if st.total_length > 0 {
            rec.total_bytes = Some(st.total_length);
        }
        rec.completed_bytes = st.completed_length;
        rec.download_speed = st.download_speed;
        rec.upload_speed = st.upload_speed;
        rec.connections = st.connections;
        if let Some(n) = st.torrent_name() {
            rec.name = n;
        }
        if let Some(f) = st.files.first().filter(|f| !f.path.is_empty()) {
            rec.target_path = Some(f.path.clone());
        }
        let was_done = rec.finished_at.is_some();
        rec.status = map_status(&st);
        if rec.status == "error" {
            rec.error_message = st.error_message.clone().or(st.error_code.clone());
        }
        let done = rec.status == "complete"
            || (rec.status == "seeding" && st.total_length > 0 && st.completed_length >= st.total_length);
        if done && !was_done {
            rec.finished_at = Some(crate::now());
            completed.push(rec.clone());
        }
        save(app, &rec).await?;
    }
    let q = quota_for(app, &settings).await?;
    protect(app, a, &settings, &q, false).await?;
    let previous = app
        .downloads
        .last_date
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .clone();
    if previous.as_deref() != Some(q.local_date.as_str()) {
        if previous.is_some_and(|day| day < q.local_date) && settings.auto_resume_next_day && !q.bt_blocked {
            for mut rec in managed(app)
                .await?
                .into_iter()
                .filter(|r| r.is_bt() && r.status == "paused" && r.quota_paused)
            {
                let Some(gid) = rec.aria_gid.clone() else { continue };
                if a.rpc.unpause(&gid).await.is_ok() {
                    rec.status = "waiting".into();
                    rec.error_message = None;
                    rec.quota_paused = false;
                    save(app, &rec).await?;
                }
            }
        }
        app.put_setting(LAST_QUOTA_DAY, q.local_date.clone()).await?;
        *app.downloads.last_date.lock().unwrap_or_else(|p| p.into_inner()) = Some(q.local_date);
        changed = true;
    }
    if let Ok(g) = a.rpc.global_stat().await {
        let mut sp = app.downloads.speed.lock().unwrap_or_else(|p| p.into_inner());
        if sp.len() >= SPEED_HISTORY {
            sp.pop_front();
        }
        let active = g.num_active > 0 || g.download_speed > 0 || g.upload_speed > 0;
        sp.push_back(SpeedPoint {
            time: crate::now(),
            download_bps: g.download_speed,
            upload_bps: g.upload_speed,
        });
        changed |= active;
    }
    Ok((completed, changed))
}

async fn on_complete(app: &Arc<App>, mut rec: DownloadRecord) {
    if rec.checksum_expected.is_none()
        || rec.checksum_algo.is_none()
        || rec.post_action.as_deref() != Some("import_reference")
    {
        return;
    }
    let m = manifest::load();
    let Some(r) = rec
        .resource_id
        .as_ref()
        .and_then(|rid| m.resources.iter().find(|r| &r.id == rid))
        .cloned()
    else {
        return;
    };
    let Some(path) = rec.target_path.clone() else { return };
    let src = ImportSource {
        path: PathBuf::from(path),
        name: Some(r.name.clone()),
        release_id: Some(r.release.clone()),
        source_uri: Some(r.url.clone()),
        license_url: Some(r.homepage.clone()),
        downloaded: true,
        checksum_algo: rec.checksum_expected.as_ref().and(rec.checksum_algo.clone()),
        checksum_expected: rec.checksum_expected.clone(),
        manifest: serde_json::to_value(&r).ok(),
        check_policy: false,
    };
    match crate::references::import(app, src).await {
        Ok((_, job)) => rec.checksum_result = Some(format!("job:{}", job.id)),
        Err(e) => rec.error_message = Some(format!("{} / {}", e.message_zh, e.message_en)),
    }
    let _guard = app.downloads.control.lock().await;
    if let Ok(mut current) = get_rec(app, &rec.id).await {
        if current.status != "removed" {
            current.checksum_result = rec.checksum_result;
            if rec.error_message.is_some() {
                current.error_message = rec.error_message;
            }
            let _ = save(app, &current).await;
        }
    }
}

#[cfg(test)]
mod limits_tests;

#[cfg(test)]
mod tests {
    #[test]
    fn thunder_links() {
        assert_eq!(super::thunder_link("https://x/a"), "thunder://QUFodHRwczovL3gvYVpa");
    }
}
