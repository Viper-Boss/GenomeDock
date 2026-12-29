// SPDX-License-Identifier: AGPL-3.0-only
//! Isolated temporary workspaces, no trackers, DHT, peers or external hosts.
use super::*;
use crate::config::{AppConfig, Mode};

fn threshold(used: u64, limit: Option<u64>) -> QuotaStatus {
    quota::status(&quota::now_local(), used, Quota { bytes: limit })
}

#[test]
fn reference_bt_requires_both_preferences_and_a_live_budget() {
    let mut request: AddRequest = serde_json::from_value(json!({"resource_id":"example"})).unwrap();
    let mut settings = DownloadSettings::default();
    assert!(!settings.prefer_bt);
    let q = threshold(0, None);
    assert!(!reference_bt_allowed(&request, &settings, &q));
    settings.prefer_bt = true;
    assert!(!reference_bt_allowed(&request, &settings, &q));
    request.allow_reference_bt = true;
    assert!(reference_bt_allowed(&request, &settings, &q));
    request.force_http = true;
    assert!(!reference_bt_allowed(&request, &settings, &q));
    request.force_http = false;
    assert!(!reference_bt_allowed(&request, &settings, &threshold(0, Some(0))));
    assert!(!reference_bt_allowed(
        &request,
        &settings,
        &threshold(1, Some(quota::RESERVE_BYTES + 1))
    ));
    settings.prefer_bt = false;
    assert!(!reference_bt_allowed(&request, &settings, &q));
}

async fn isolated(root: &Path) -> Arc<App> {
    let cfg = AppConfig {
        mode: Mode::Desktop,
        data_dir: root.join("data"),
        public_dir: root.join("public"),
        engine_dirs: vec![],
        allowed_roots: vec![],
        allow_private_downloads: true,
        platform_label: "synthetic desktop".into(),
        usage_optout_markers: vec![],
    };
    let app = App::start_offline_by_default(cfg).await.unwrap();
    assert!(app.offline());
    let s = DownloadSettings {
        bt_listen_ports: std::net::TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port()
            .to_string(),
        daily_upload_quota: Some(quota::RESERVE_BYTES + 8000),
        max_download_speed: 2_097_152,
        ..Default::default()
    };
    apply_settings(&app, &s).await.unwrap();
    assert!(!view(&app, "all").await.unwrap().engine.running);
    app
}

async fn registration(app: &App, source: &str, gid: &str, paused: bool) -> DownloadRecord {
    let n = NewDownload {
        source_kind: source.into(),
        name: format!("{gid}.test"),
        target_dir: app.cfg.downloads_dir().to_string_lossy().into_owned(),
        is_public_resource: true,
        ..Default::default()
    };
    let mut row = app.db.call(move |c| Ok(store::insert(c, &n)?.0)).await.unwrap();
    row.aria_gid = Some(gid.to_string());
    row.status = if paused { "paused" } else { "active" }.into();
    save(app, &row).await.unwrap();
    row
}

#[tokio::test]
async fn watermarks_include_resets_and_survive_restarts() {
    let tmp = tempfile::tempdir().unwrap();
    let app = isolated(tmp.path()).await;
    let mut row = registration(&app, "torrent", "f000000000000001", false).await;
    for n in [100, 100, 0, 30, 10, 10] {
        record_upload(&app, &mut row, n).await.unwrap();
    }
    let mut http = registration(&app, "http", "f000000000000004", false).await;
    record_upload(&app, &mut http, 400).await.unwrap();
    assert_eq!(quota_today(&app).await.unwrap().used_bytes, 140);
    let cfg = app.cfg.clone();
    app.stop().await;
    drop(app);
    let app = App::start(cfg).await.unwrap();
    assert!(app.offline());
    assert_eq!(quota_today(&app).await.unwrap().used_bytes, 140);
    let saved = get_rec(&app, &row.id).await.unwrap();
    assert_eq!(saved.upload_bytes_lifetime, 140);
    assert_eq!(saved.upload_bytes_last_sample, 10);
    app.stop().await;
}

#[tokio::test]
async fn live_protection_restarts_and_midnight_only_resume_eligible_tasks() {
    if genome_tools::engine::locate("aria2c", &[]).is_none() {
        eprintln!("aria2c unavailable for the real RPC test");
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let app = isolated(tmp.path()).await;
    let mut s: DownloadSettings = app.get_setting(KEY_DOWNLOADS).await.unwrap();
    let active = registration(&app, "torrent", "f000000000000001", false).await;
    let manual = registration(&app, "magnet", "f000000000000002", true).await;
    let http = registration(&app, "http", "f000000000000003", false).await;
    // Exercise scheduling with inert loopback jobs in the real daemon.
    // No peer traffic is needed. The database supplies each protocol role.
    let server = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = server.local_addr().unwrap();
    let mut session = String::new();
    for row in [&active, &manual, &http] {
        let gid = row.aria_gid.as_deref().unwrap();
        session.push_str(&format!("http://{addr}/{gid}.test\n gid={gid}\n pause=false\n"));
    }
    // A legacy auto-follow may have left a torrent under a web registration.
    // Even an unlimited setting must not allow an implicit protocol switch.
    let legacy = registration(&app, "http", "f000000000000004", false).await;
    let torrent =
        genome_download::torrent::create_from_reader(b"local".as_slice(), 5, "unplanned.bin", &[], &[], |_| true)
            .unwrap();
    let path = tmp.path().join("legacy.torrent");
    std::fs::write(&path, torrent.torrent).unwrap();
    session.push_str(&format!("{}\n gid=f000000000000004\n pause=false\n", path.display()));
    std::fs::create_dir_all(app.cfg.aria2_state_dir()).unwrap();
    std::fs::write(app.cfg.aria2_state_dir().join("aria2.session"), &session).unwrap();
    let today = quota::now_local();
    let (date, tz) = (quota::local_date_of(&today), quota::timezone_label(&today));
    app.db
        .call(move |c| store::add_upload_usage(c, &date, &tz, 8000, None))
        .await
        .unwrap();
    app.set_offline(false).await.unwrap();
    let a = engine(&app).await.unwrap();
    let flags = a.rpc.call("aria2.getGlobalOption", vec![]).await.unwrap();
    assert_eq!(flags["enable-dht"], "false");
    assert_eq!(flags["enable-dht6"], "false");
    assert_eq!(flags["bt-enable-lpd"], "false");
    assert!(!view(&app, "all").await.unwrap().engine.dht_enabled);
    a.rpc.verify_speed_limits(2_097_152, 1).await.unwrap();
    let status = |r: &DownloadRecord| {
        let gid = r.aria_gid.clone().unwrap();
        let engine = a.clone();
        async move { engine.rpc.tell_status(&gid).await.unwrap().status }
    };
    assert_eq!(status(&active).await, "paused");
    assert!(get_rec(&app, &active.id).await.unwrap().quota_paused);
    assert_eq!(status(&legacy).await, "paused");
    assert_eq!(get_rec(&app, &legacy.id).await.unwrap().status, "error");
    assert_eq!(status(&manual).await, "paused");
    assert!(!get_rec(&app, &manual.id).await.unwrap().quota_paused);
    assert_ne!(status(&http).await, "paused");
    assert_eq!(
        resume(&app, &active.id).await.unwrap_err().code,
        ErrorCode::DownloadQuotaReached
    );
    let blocked = add(
        &app,
        AddRequest {
            uri: Some("magnet:?xt=urn:btih:1111111111111111111111111111111111111111".into()),
            ..Default::default()
        },
    )
    .await
    .unwrap_err();
    assert_eq!(blocked.code, ErrorCode::DownloadQuotaReached);

    s.daily_upload_quota = Some(quota::RESERVE_BYTES + 16000);
    s.max_upload_speed = 2000;
    s.auto_resume_next_day = true;
    apply_settings(&app, &s).await.unwrap();
    a.rpc.verify_speed_limits(2_097_152, 1000).await.unwrap();
    assert_eq!(status(&active).await, "paused", "raising quota is not a new day");
    *app.downloads.last_date.lock().unwrap() = Some("2000-01-01".into());
    sample_once(&app).await.unwrap();
    assert_ne!(status(&active).await, "paused");
    assert_eq!(status(&manual).await, "paused");

    s.daily_upload_quota = Some(0);
    apply_settings(&app, &s).await.unwrap();
    a.rpc.verify_speed_limits(2_097_152, 1).await.unwrap();
    assert_eq!(status(&active).await, "paused");
    assert_ne!(status(&http).await, "paused");
    assert_eq!(status(&manual).await, "paused");
    s.daily_upload_quota = None;
    s.max_upload_speed = 0;
    s.auto_resume_next_day = false;
    apply_settings(&app, &s).await.unwrap();
    a.rpc.verify_speed_limits(2_097_152, 0).await.unwrap();
    assert_eq!(resume(&app, &legacy.id).await.unwrap_err().code, ErrorCode::Conflict);
    assert_eq!(status(&legacy).await, "paused");
    *app.downloads.last_date.lock().unwrap() = Some("2000-01-01".into());
    sample_once(&app).await.unwrap();
    assert_eq!(status(&active).await, "paused");
    assert_eq!(quota_today(&app).await.unwrap().used_bytes, 8000);

    // A real torrent without trackers, DHT or web seeds cannot reach an
    // external source. It must be registered before unpause, and its
    // actual RPC status must change when the daily quota becomes zero.
    let data = b"synthetic bytes only";
    let torrent =
        genome_download::torrent::create_from_reader(data.as_slice(), data.len() as u64, "tiny.bin", &[], &[], |_| {
            true
        })
        .unwrap();
    let request = AddRequest {
        torrent_base64: Some(base64::engine::general_purpose::STANDARD.encode(torrent.torrent)),
        ..Default::default()
    };
    let local = add(&app, request.clone()).await.unwrap();
    assert!(local.is_bt());
    assert!(matches!(status(&local).await.as_str(), "waiting" | "active"));
    s.daily_upload_quota = Some(0);
    apply_settings(&app, &s).await.unwrap();
    let gid = local.aria_gid.as_deref().unwrap();
    for _ in 0..20 {
        if status(&local).await == "paused" {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert_eq!(status(&local).await, "paused");
    assert_eq!(a.rpc.tell_status(gid).await.unwrap().upload_length, 0);
    assert!(get_rec(&app, &local.id).await.unwrap().quota_paused);
    assert_eq!(
        add(&app, request).await.unwrap_err().code,
        ErrorCode::DownloadQuotaReached
    );
    assert_ne!(status(&http).await, "paused");
    app.set_offline(true).await.unwrap();
    assert!(!a.is_running().await);
    assert_eq!(resume(&app, &active.id).await.unwrap_err().code, ErrorCode::Forbidden);
    app.stop().await;
}
