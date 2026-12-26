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
    pub client_request_id: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct EngineState {
    pub running: bool,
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
        seed_time_minutes: if s.daily_upload_quota == Some(0) {
            0
        } else {
            s.seed_time_minutes
        },
        max_download_limit: s.max_download_speed,
        max_upload_limit: s.max_upload_speed,
        user_agent: format!("GenomeDock/{}", genome_core::VERSION),
        ca_certificate: ["/etc/ssl/certs/ca-certificates.crt", "/etc/pki/tls/certs/ca-bundle.crt"]
            .iter()
            .map(PathBuf::from)
            .find(|p| cfg!(unix) && p.exists()),
    }
}

pub async fn start(app: &Arc<App>) {
    let eng = app.engines.read().await.aria2c.clone();
    if !eng.ok {
        *app.downloads.engine_error.lock().unwrap_or_else(|p| p.into_inner()) = Some("aria2c not found".into());
        tracing::warn!("aria2c not found; downloads disabled");
    } else {
        let s: DownloadSettings = app.get_setting(KEY_DOWNLOADS).await.unwrap_or_default();
        match Aria2::start(&aria2_config(app, eng.path.clone(), &s)).await {
            Ok(a) => {
                tracing::info!(version = %a.version, "aria2 started");
                *app.downloads.aria2.write().await = Some(Arc::new(a));
                *app.downloads.engine_error.lock().unwrap_or_else(|p| p.into_inner()) = None;
                // The engine restarted: aria2's cumulative counters start at 0.
                let _ = app
                    .db
                    .call(|c| {
                        c.execute("UPDATE downloads SET upload_bytes_last_sample = 0", [])
                            .map_err(|e| AppError::internal(e.to_string()))
                    })
                    .await;
            }
            Err(e) => {
                tracing::error!(error = %e, "aria2 failed to start");
                *app.downloads.engine_error.lock().unwrap_or_else(|p| p.into_inner()) = Some(e.0);
            }
        }
    }
}

pub async fn stop(app: &App) {
    if let Some(a) = app.downloads.aria2.write().await.take() {
        a.stop().await;
    }
}

/// Apply changed settings to the running engine.
pub async fn apply_settings(app: &App, s: &DownloadSettings) -> AppResult<()> {
    if let Ok(a) = engine(app).await {
        let seed_time = if s.daily_upload_quota == Some(0) {
            0
        } else {
            s.seed_time_minutes
        };
        a.rpc
            .change_global_option(json!({
                "max-overall-download-limit": s.max_download_speed.to_string(),
                "max-overall-upload-limit": s.max_upload_speed.to_string(),
                "max-concurrent-downloads": s.max_concurrent.max(1).to_string(),
                "seed-ratio": format!("{:.2}", s.seed_ratio.max(0.0)),
                "seed-time": seed_time.to_string(),
            }))
            .await
            .map_err(|e| AppError::new(ErrorCode::EngineFailed).with_detail(e.0))?;
    }
    Ok(())
}

pub async fn quota_today(app: &App) -> AppResult<QuotaStatus> {
    let s: DownloadSettings = app.get_setting(KEY_DOWNLOADS).await?;
    let now = quota::now_local();
    let date = quota::local_date_of(&now);
    let used = app
        .db
        .call(move |c| store::usage_for(c, &date))
        .await?
        .map(|u| u.bytes_sampled)
        .unwrap_or(0);
    Ok(quota::status(
        &now,
        used,
        Quota {
            bytes: s.daily_upload_quota,
        },
    ))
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
    let a = engine(app).await?;
    let settings: DownloadSettings = app.get_setting(KEY_DOWNLOADS).await?;
    let quota_status = quota_today(app).await?;
    let bt_blocked = quota_status.reached;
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
        let t = r.torrent();
        if t.is_some() && settings.prefer_bt && !req.force_http && !bt_blocked {
            new.source_kind = "torrent".into();
            new.source_uri = r.url.clone();
            new.url_redacted = format!("BT (web seed: {})", url_guard::redact(&r.url));
            torrent = t;
        } else {
            new.source_kind = "http".into();
            new.source_uri = r.url.clone();
            new.url_redacted = url_guard::redact(&r.url);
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
        if bt_blocked {
            return Err(AppError::new(ErrorCode::DownloadQuotaReached));
        }
        new.source_kind = "torrent".into();
        new.name = summary.name.clone();
        new.source_uri = format!("torrent:{}", summary.info_hash);
        new.url_redacted = format!("torrent:{}", summary.info_hash);
        new.total_bytes = Some(summary.total_length);
        torrent = Some(data);
    } else if let Some(uri) = req.uri.as_deref().map(str::trim).filter(|u| !u.is_empty()) {
        let kind = url_guard::classify(uri)
            .map_err(|e| AppError::invalid("链接格式不受支持", "Unsupported link").with_detail(e))?;
        if kind == url_guard::SourceKind::Magnet {
            if bt_blocked {
                return Err(AppError::new(ErrorCode::DownloadQuotaReached));
            }
        } else {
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
    if settings.daily_upload_quota == Some(0) {
        opts["seed-time"] = json!("0");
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
    let r2 = rec.clone();
    app.db.call(move |c| store::save(c, &r2)).await?;
    emit_view(app).await;
    Ok(rec)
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
    let mut rec = get_rec(app, id).await?;
    let a = engine(app).await?;
    if let Some(g) = &rec.aria_gid {
        a.rpc
            .pause(g)
            .await
            .map_err(|e| AppError::new(ErrorCode::EngineFailed).with_detail(e.0))?;
    }
    rec.status = "paused".into();
    save(app, &rec).await?;
    emit_view(app).await;
    Ok(rec)
}

pub async fn resume(app: &Arc<App>, id: &str) -> AppResult<DownloadRecord> {
    let _permit = app.online().await?;
    let mut rec = get_rec(app, id).await?;
    if rec.is_bt() && quota_today(app).await?.reached {
        return Err(AppError::new(ErrorCode::DownloadQuotaReached));
    }
    let a = engine(app).await?;
    let resumed = match &rec.aria_gid {
        Some(g) => a.rpc.unpause(g).await.is_ok(),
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
                    .add_torrent(&t, json!({"dir": rec.target_dir, "check-integrity": "true"}))
                    .await
                    .map_err(|e| AppError::new(ErrorCode::EngineFailed).with_detail(e.0))?,
            );
        } else {
            rec.aria_gid = Some(
                a.rpc
                    .add_uri(&[rec.source_uri.clone()], json!({"dir": rec.target_dir}))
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
    emit_view(app).await;
    Ok(rec)
}

/// Stop a download. With `delete_files`, its directory inside the public
/// downloads area is removed (never anything outside it, and never files a
/// reference genome still uses).
pub async fn remove(app: &App, id: &str, delete_files: bool) -> AppResult<()> {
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
    if let Some(g) = &rec.aria_gid {
        match engine(app).await {
            Ok(a) => {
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

pub(crate) fn spawn_sampler(app: &Arc<App>) {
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
    });
}

async fn sample_once(app: &Arc<App>) -> AppResult<()> {
    let Some(a) = app.downloads.aria2.read().await.clone() else {
        return Ok(());
    };
    let settings: DownloadSettings = app.get_setting(KEY_DOWNLOADS).await?;
    let now = quota::now_local();
    let date = quota::local_date_of(&now);
    let tz = quota::timezone_label(&now);
    let recs: Vec<DownloadRecord> = app
        .db
        .call(|c| store::list(c, "all"))
        .await?
        .into_iter()
        .filter(|d| d.aria_gid.is_some() && matches!(d.status.as_str(), "waiting" | "active" | "paused" | "seeding"))
        .collect();
    let mut total_delta = 0u64;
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
                    save(app, &rec).await?;
                }
                continue;
            }
        };
        if let Some(next) = st.followed_by.first() {
            // magnet metadata fetched → real download continues under a new GID
            rec.aria_gid = Some(next.clone());
            rec.upload_bytes_last_sample = 0;
            save(app, &rec).await?;
            continue;
        }
        if rec.is_bt() {
            let delta = quota::upload_delta(rec.upload_bytes_last_sample, st.upload_length);
            total_delta += delta;
            rec.upload_bytes_lifetime += delta;
            rec.upload_bytes_last_sample = st.upload_length;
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
    let q = Quota {
        bytes: settings.daily_upload_quota,
    };
    if total_delta > 0 {
        let (d, t) = (date.clone(), tz.clone());
        app.db
            .call(move |c| store::add_upload_usage(c, &d, &t, total_delta, q.bytes))
            .await?;
    }
    let d2 = date.clone();
    let used = app
        .db
        .call(move |c| store::usage_for(c, &d2))
        .await?
        .map(|u| u.bytes_sampled)
        .unwrap_or(0);

    // Day rollover: optional automatic resume of quota-paused BT tasks.
    let rolled = {
        let mut last = app.downloads.last_date.lock().unwrap_or_else(|p| p.into_inner());
        let r = last.as_deref().is_some_and(|l| l != date);
        *last = Some(date.clone());
        r
    };
    if rolled && settings.auto_resume_next_day && !q.reached(used) {
        for rec in app
            .db
            .call(|c| store::list(c, "bt"))
            .await?
            .into_iter()
            .filter(|r| r.quota_paused)
        {
            let _ = resume(app, &rec.id).await;
        }
    }

    // Enforce the quota: stop seeding and pause BT transfers.
    if q.reached(used) {
        for mut rec in app.db.call(|c| store::list(c, "bt")).await? {
            let Some(g) = rec.aria_gid.clone() else { continue };
            match rec.status.as_str() {
                "seeding" => {
                    let _ = a.rpc.remove(&g).await;
                    rec.status = "complete".into();
                    rec.upload_speed = 0;
                    save(app, &rec).await?;
                    changed = true;
                }
                "active" | "waiting" => {
                    let _ = a.rpc.pause(&g).await;
                    rec.status = "paused".into();
                    rec.quota_paused = true;
                    rec.error_message =
                        Some("今日 BT 上传额度已用尽，BT 任务已暂停 / daily BT upload quota reached".into());
                    save(app, &rec).await?;
                    changed = true;
                }
                _ => {}
            }
        }
    }

    for rec in completed {
        on_complete(app, rec).await;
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
    if changed {
        emit_view(app).await;
    }
    Ok(())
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
    let _ = save(app, &rec).await;
}

#[cfg(test)]
mod tests {
    #[test]
    fn thunder_links() {
        assert_eq!(super::thunder_link("https://x/a"), "thunder://QUFodHRwczovL3gvYVpa");
    }
}
