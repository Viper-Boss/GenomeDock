// SPDX-License-Identifier: AGPL-3.0-only
//! Temporary, offline data directories. Simulate a running archive without
//! starting an engine or relying on a large fixture to keep a worker alive.
use genome_core::model::{JobKind, JobState, ProgressKind};
use genome_core::ErrorCode;
use genome_service::config::{AppConfig, Mode};
use genome_service::App;
use genome_storage::jobs::{self, NewJob};
use std::fs;
use std::path::Path;

fn config(root: &Path) -> AppConfig {
    AppConfig {
        mode: Mode::Desktop,
        data_dir: root.join("data"),
        public_dir: root.join("public"),
        engine_dirs: vec![],
        allowed_roots: vec![],
        allow_private_downloads: false,
        platform_label: "test".into(),
        usage_optout_markers: vec![],
    }
}

#[tokio::test]
async fn idle_stop_drains_service_loops_before_immediate_restart() {
    let tmp = tempfile::tempdir().unwrap();
    let cfg = config(tmp.path());
    let app = App::start_offline_by_default(cfg.clone()).await.unwrap();
    let weak = std::sync::Arc::downgrade(&app);
    let owner = app.clone();
    tokio::join!(app.stop(), app.stop());
    drop(app);
    // A live owner must still exclude a competing instance, even after stop.
    assert_eq!(weak.strong_count(), 1, "background tasks still own the service");
    assert_eq!(App::start(cfg.clone()).await.err().unwrap().code, ErrorCode::InUse);
    drop(owner);
    assert!(weak.upgrade().is_none());
    let restarted = App::start(cfg).await.unwrap();
    assert!(restarted.offline());
    restarted.stop().await;
}

#[tokio::test]
async fn second_start_cannot_interrupt_active_work_or_reset_offline_mode() {
    let tmp = tempfile::tempdir().unwrap();
    let cfg = config(tmp.path());
    let app = App::start_offline_by_default(cfg.clone()).await.unwrap();
    assert!(app.offline());
    let lock = cfg.data_dir.join(".service/.instance.lock");
    assert_eq!(
        app.policy.check_existing(&lock).unwrap_err().code,
        ErrorCode::PathForbidden
    );
    let job = app
        .db
        .with(|c| {
            let (queued, _) = jobs::enqueue(
                c,
                &NewJob {
                    kind: JobKind::ReadsZip,
                    title: "test".into(),
                    input_file_id: None,
                    input_path: None,
                    output_path: None,
                    params: serde_json::json!({}),
                    progress_kind: ProgressKind::Unsupported,
                    client_request_id: None,
                },
            )?;
            jobs::transition(c, &queued.id, JobState::Running, "test", None)
        })
        .unwrap();
    let mut duplicate = cfg.clone();
    duplicate.mode = Mode::Server;
    duplicate.data_dir.push(".");
    let second = App::start(duplicate).await;
    let status = || app.db.with(|c| jobs::get(c, &job.id)).unwrap().unwrap().state;
    assert_eq!(status(), JobState::Running);
    let error = second.err().expect("a second instance started");
    assert_eq!(error.code, ErrorCode::InUse);
    assert!(error.detail.is_none());
    assert!(app.offline());

    let other = App::start_offline_by_default(config(&tmp.path().join("other")))
        .await
        .unwrap();
    assert!(other.offline());
    other.stop().await;
    app.stop().await;
    drop(app);
    let restarted = App::start(cfg).await.unwrap();
    assert!(restarted.offline());
    let recovered = restarted.db.with(|c| jobs::get(c, &job.id)).unwrap().unwrap();
    assert_eq!(recovered.state, JobState::Interrupted);
    restarted.stop().await;
}

#[tokio::test]
async fn separate_process_is_denied_before_database_creation() {
    use std::process::Command;
    // The parent supplies a fresh, synthetic root as the child's working directory.
    const CHILD: &str = "GD_TEST_INSTANCE_CHILD";
    if std::env::var_os(CHILD).is_some() {
        let cwd = std::env::current_dir().unwrap();
        let cfg = config(&cwd);
        assert!(cfg.data_dir.join(".service/.instance.lock").is_file());
        assert!(!cfg.db_path().exists());
        let err = App::start_offline_by_default(cfg)
            .await
            .err()
            .expect("duplicate service");
        assert_eq!(err.code, ErrorCode::InUse);
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let cfg = config(tmp.path());
    let path = cfg.data_dir.join(".service/.instance.lock");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let owner = fs::File::create_new(&path).unwrap();
    owner.try_lock().unwrap();
    let result = Command::new(std::env::current_exe().unwrap())
        .current_dir(tmp.path())
        .env(CHILD, "1")
        .args(["--exact", "separate_process_is_denied_before_database_creation"])
        .status()
        .unwrap();
    assert!(result.success());
    assert!(!cfg.db_path().exists());
    assert!(path.is_file());
    owner.unlock().unwrap();
    let app = App::start_offline_by_default(cfg).await.unwrap();
    assert!(app.offline());
    app.stop().await;
}

#[tokio::test]
async fn rejects_linked_locks_without_writing_targets() {
    let tmp = tempfile::tempdir().unwrap();
    let cfg = config(tmp.path());
    let dir = cfg.data_dir.join(".service");
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join(".instance.lock");
    let original = tmp.path().join("empty");
    fs::write(&original, b"").unwrap();
    fs::hard_link(&original, &path).unwrap();
    let blocked = async || {
        let err = App::start_offline_by_default(cfg.clone())
            .await
            .err()
            .expect("unsafe lock");
        assert_eq!(err.code, ErrorCode::PathForbidden);
        assert!(err.detail.is_none());
        assert!(!cfg.db_path().exists());
    };
    blocked().await;
    assert_eq!(fs::metadata(&original).unwrap().len(), 0);
    fs::remove_file(&path).unwrap();
    fs::write(&path, b"unrelated").unwrap();
    blocked().await;
    assert_eq!(fs::read(&path).unwrap(), b"unrelated");
    #[cfg(unix)]
    {
        fs::remove_file(&path).unwrap();
        std::os::unix::fs::symlink(&original, &path).unwrap();
        blocked().await;
        fs::remove_file(&path).unwrap();
        fs::remove_dir(&dir).unwrap();
        std::os::unix::fs::symlink(tmp.path(), &dir).unwrap();
        blocked().await;
        assert!(!tmp.path().join(".instance.lock").exists());
    }
}
