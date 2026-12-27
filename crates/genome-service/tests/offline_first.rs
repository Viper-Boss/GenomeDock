// SPDX-License-Identifier: AGPL-3.0-only
//! The offline-first desktop starts in the existing application offline mode,
//! even without an installer marker. No external requests in these checks.
use genome_core::ErrorCode;
use genome_service::{
    config::{AppConfig, Mode},
    downloads,
    settings::{UsageStatsSettings, KEY_USAGE_STATS},
    usage, App,
};

fn config(root: &std::path::Path) -> AppConfig {
    AppConfig {
        mode: Mode::Desktop,
        data_dir: root.join("data"),
        public_dir: root.join("public"),
        engine_dirs: vec![],
        allowed_roots: vec![],
        allow_private_downloads: false,
        platform_label: "synthetic desktop".into(),
        usage_optout_markers: vec![],
    }
}

#[tokio::test]
async fn private_desktop_defaults_are_persisted_before_startup() {
    let tmp = tempfile::tempdir().unwrap();
    let cfg = config(tmp.path());
    let app = App::start_offline_by_default(cfg.clone()).await.unwrap();
    assert!(app.offline());
    assert!(app.get_setting::<bool>("offline").await.unwrap());
    let status = usage::status(&app).await.unwrap();
    assert!(status.offline && status.decided);
    assert_eq!(status.enabled, Some(false));
    assert_eq!(
        app.get_setting::<UsageStatsSettings>(KEY_USAGE_STATS)
            .await
            .unwrap()
            .enabled,
        Some(false)
    );
    let engine = downloads::view(&app, "all").await.unwrap().engine;
    assert!(!engine.running && engine.error.is_none());
    assert_eq!(
        usage::set_enabled(&app, true).await.unwrap_err().code,
        ErrorCode::Forbidden
    );
    app.stop().await;
    drop(app);
    let second = App::start(cfg).await.unwrap();
    assert!(second.offline());
    assert!(!downloads::view(&second, "all").await.unwrap().engine.running);
    second.stop().await;
}

#[tokio::test]
async fn dedicated_desktop_option_does_not_modify_server_defaults() {
    let tmp = tempfile::tempdir().unwrap();
    let mut cfg = config(tmp.path());
    cfg.mode = Mode::Server;
    let db = cfg.db_path();
    assert_eq!(
        App::start_offline_by_default(cfg).await.err().unwrap().code,
        ErrorCode::InvalidInput
    );
    assert!(!db.exists());
}
