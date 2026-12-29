// SPDX-License-Identifier: AGPL-3.0-only
//! Offline delivery checks using only synthetic files in a temporary directory.
use genome_core::model::{Job, JobKind, JobState};
use genome_core::ErrorCode;
use genome_service::config::{AppConfig, Mode};
use genome_service::jobs::{self, CreateJobRequest};
use genome_service::{files, App};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;
use std::time::SystemTime;

const ORIGINAL: &[u8] = b">test\nACGT\n";

async fn fixture(root: &Path) -> (Arc<App>, PathBuf, String) {
    let dir = root.join("PrivateQA 交付");
    fs::create_dir(&dir).unwrap();
    let path = dir.join("PrivateQA.fa");
    fs::write(&path, ORIGINAL).unwrap();
    fs::write(dir.join("PrivateQA.fa.fai"), b"test\t4\t6\t4\t5\n").unwrap();
    let cfg = AppConfig {
        mode: Mode::Server,
        data_dir: root.join("db"),
        public_dir: root.join("public"),
        engine_dirs: vec![],
        allowed_roots: vec![dir],
        allow_private_downloads: false,
        platform_label: "test".into(),
        usage_optout_markers: vec![],
    };
    cfg.ensure_dirs().unwrap();
    genome_storage::Db::open(&cfg.db_path())
        .unwrap()
        .with(|c| genome_storage::settings::set(c, "offline", &true))
        .unwrap();
    let app = App::start(cfg).await.unwrap();
    assert!(app.offline());
    app.engines.write().await.samtools.ok = false;
    let registered = files::register(&app, path.to_str().unwrap(), true).await.unwrap();
    let detail = files::detail(&app, &registered.id).await.unwrap();
    assert!(detail.file.exists);
    assert_eq!(detail.index_candidates.len(), 1);
    (app, path, registered.id)
}

fn request(id: &str) -> CreateJobRequest {
    CreateJobRequest {
        kind: JobKind::Sha256,
        file_id: Some(id.into()),
        ..Default::default()
    }
}

fn set_time(path: &Path, time: SystemTime) {
    fs::File::options()
        .write(true)
        .open(path)
        .unwrap()
        .set_modified(time)
        .unwrap();
}

async fn blocked(app: &Arc<App>, id: &str, expected: ErrorCode) {
    let page = files::list(app, Default::default()).await.unwrap();
    assert_eq!(page.total, 1);
    assert_eq!(page.items[0].id, id);
    assert!(!page.items[0].exists);
    assert!(!files::get(app, id).await.unwrap().exists);
    let detail = files::detail(app, id).await.unwrap();
    assert!(!detail.file.exists);
    assert!(detail.index_candidates.is_empty());
    assert!(detail.volume_total.is_none() && detail.volume_available.is_none());
    assert_eq!(jobs::create(app, request(id)).await.unwrap_err().code, expected);
    assert_eq!(jobs::list(app, "all", 1, 10).await.unwrap().1, 0);
}

#[tokio::test]
async fn a_narrower_root_after_restart_does_not_grant_access_via_old_registrations() {
    let tmp = tempfile::tempdir().unwrap();
    let (app, path, id) = fixture(tmp.path()).await;
    let mut cfg = app.cfg.clone();
    app.stop().await;
    drop(app);
    cfg.allowed_roots.clear();
    let app = App::start(cfg).await.unwrap();
    assert!(app.offline());
    blocked(&app, &id, ErrorCode::PathForbidden).await;
    files::remove(&app, &id).await.unwrap();
    assert_eq!(fs::read(path).unwrap(), ORIGINAL);
    app.stop().await;
}

#[tokio::test]
async fn missing_or_non_regular_inputs_are_rejected_before_enqueue() {
    let tmp = tempfile::tempdir().unwrap();
    let (app, path, id) = fixture(tmp.path()).await;
    fs::rename(&path, path.with_extension("saved")).unwrap();
    blocked(&app, &id, ErrorCode::NotFound).await;
    fs::create_dir(&path).unwrap();
    blocked(&app, &id, ErrorCode::PathForbidden).await;
    app.stop().await;
}

#[cfg(unix)]
#[tokio::test]
async fn redirecting_to_the_same_file_even_within_scope_invalidates_the_registration() {
    let tmp = tempfile::tempdir().unwrap();
    let (app, path, id) = fixture(tmp.path()).await;
    let moved = path.with_extension("saved");
    fs::rename(&path, &moved).unwrap();
    std::os::unix::fs::symlink(&moved, &path).unwrap();
    blocked(&app, &id, ErrorCode::PathForbidden).await;
    assert_eq!(fs::read(moved).unwrap(), ORIGINAL);
    app.stop().await;
}

#[tokio::test]
async fn registering_an_unchanged_file_is_idempotent_but_time_or_size_changes_require_review() {
    let tmp = tempfile::tempdir().unwrap();
    let (app, path, id) = fixture(tmp.path()).await;
    let name = path.to_str().unwrap();
    assert_eq!(files::register(&app, name, true).await.unwrap().id, id);
    let original_time = path.metadata().unwrap().modified().unwrap();
    set_time(&path, original_time - Duration::from_secs(60));
    assert_eq!(
        files::register(&app, name, true).await.unwrap_err().code,
        ErrorCode::Conflict
    );
    blocked(&app, &id, ErrorCode::Conflict).await;
    let replacement = b">test\nACGTACGT\n";
    fs::write(&path, replacement).unwrap();
    set_time(&path, original_time);
    assert_eq!(
        files::register(&app, name, true).await.unwrap_err().code,
        ErrorCode::Conflict
    );
    blocked(&app, &id, ErrorCode::Conflict).await;
    assert_eq!(files::get(&app, &id).await.unwrap().byte_size, ORIGINAL.len() as u64);
    assert_eq!(fs::read(path).unwrap(), replacement);
    app.stop().await;
}

fn public(mut job: Job) -> Job {
    jobs::public_job(&mut job);
    assert!(!job.params.to_string().contains("version"));
    assert!(!job.title.contains("PrivateQA"));
    assert!(!job.input_redacted.as_deref().unwrap_or_default().contains("PrivateQA"));
    job
}

async fn hash(app: &Arc<App>, id: &str) -> Job {
    let submitted = public(jobs::create(app, request(id)).await.unwrap());
    wait_for(app, submitted).await
}

async fn wait_for(app: &Arc<App>, submitted: Job) -> Job {
    tokio::time::timeout(Duration::from_secs(30), async {
        loop {
            let job = jobs::get(app, &submitted.id).await.unwrap();
            if job.state.is_terminal() {
                return public(job);
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("delivery SHA-256 timed out")
}

#[tokio::test]
async fn a_replacement_with_the_same_size_and_time_must_not_overwrite_the_first_digest() {
    let tmp = tempfile::tempdir().unwrap();
    let (app, path, id) = fixture(tmp.path()).await;
    let original_time = path.metadata().unwrap().modified().unwrap();
    let digest = hex::encode(Sha256::digest(ORIGINAL));
    let done = hash(&app, &id).await;
    assert_eq!(done.state, JobState::Completed);
    assert_eq!(done.result.unwrap()["sha256"], digest);
    assert_eq!(fs::read(&path).unwrap(), ORIGINAL);

    let replacement = b">test\nTCGT\n";
    fs::rename(&path, path.with_extension("saved")).unwrap();
    fs::write(&path, replacement).unwrap();
    set_time(&path, original_time);
    let meta = path.metadata().unwrap();
    assert_eq!(meta.len(), ORIGINAL.len() as u64);
    assert_eq!(meta.modified().unwrap(), original_time);

    let failed = hash(&app, &id).await;
    assert_eq!(failed.state, JobState::Failed);
    assert_eq!(failed.error_code.as_deref(), Some("CONFLICT"));
    assert!(failed.result.is_none());
    assert_eq!(files::get(&app, &id).await.unwrap().sha256, Some(digest));
    assert_eq!(fs::read(&path).unwrap(), replacement);
    let detail = files::detail(&app, &id).await.unwrap();
    assert!(detail.checksum_conflict);
    let check = genome_service::library::check(&app).await.unwrap();
    assert!(check.items[0].checksum_conflict);
    assert!(!check.items[0].has_digest);
    fs::rename(&path, path.with_extension("changed")).unwrap();
    fs::rename(path.with_extension("saved"), &path).unwrap();
    assert!(files::detail(&app, &id).await.unwrap().checksum_conflict);
    assert_eq!(hash(&app, &id).await.state, JobState::Completed);
    assert!(!files::detail(&app, &id).await.unwrap().checksum_conflict);
    assert!(genome_service::library::check(&app).await.unwrap().items[0].has_digest);
    assert_eq!(fs::read(path).unwrap(), ORIGINAL);
    app.stop().await;
}

#[cfg(windows)]
#[tokio::test]
async fn sibling_indexes_keep_their_actual_extension_on_windows() {
    let tmp = tempfile::tempdir().unwrap();
    let (app, path, id) = fixture(tmp.path()).await;
    let index = path.with_extension("fa.fai");
    let uppercase = path.with_extension("fa.FAI");
    fs::rename(&index, &uppercase).unwrap();
    let detail = files::detail(&app, &id).await.unwrap();
    // A case-sensitive volume intentionally treats .FAI and .fai as distinct.
    if index.is_file() {
        let actual = genome_core::paths::canonical(&uppercase)
            .unwrap()
            .to_string_lossy()
            .into_owned();
        assert_eq!(detail.file.index_path.as_deref(), Some(actual.as_str()));
        assert_eq!(detail.index_candidates, vec![actual]);
    } else {
        assert!(detail.index_candidates.is_empty());
    }
    app.stop().await;
}

#[cfg(unix)]
#[tokio::test]
async fn a_linked_sibling_index_is_not_advertised() {
    let tmp = tempfile::tempdir().unwrap();
    let (app, path, id) = fixture(tmp.path()).await;
    let index = path.with_extension("fa.fai");
    let target = tmp.path().join("outside");
    fs::rename(&index, &target).unwrap();
    std::os::unix::fs::symlink(&target, &index).unwrap();
    let detail = files::detail(&app, &id).await.unwrap();
    assert!(detail.file.exists);
    assert!(detail.file.index_path.is_none());
    assert!(detail.index_candidates.is_empty());
    app.stop().await;
}

#[tokio::test]
async fn upgrade_interrupts_a_legacy_check_and_retry_captures_a_new_snapshot() {
    use genome_core::model::ProgressKind;
    use genome_storage::jobs::{enqueue, NewJob};
    use serde_json::json;
    let tmp = tempfile::tempdir().unwrap();
    let (app, path, id) = fixture(tmp.path()).await;
    let file = files::get(&app, &id).await.unwrap();
    let mut queued = NewJob {
        kind: JobKind::Sha256,
        title: "PrivateQA".into(),
        input_file_id: Some(id.clone()),
        input_path: Some(file.path),
        output_path: None,
        params: json!({"request":request(&id), "file_id":id}),
        progress_kind: ProgressKind::Exact,
        client_request_id: None,
    };
    let (legacy, _) = app.db.with(|c| enqueue(c, &queued)).unwrap();
    // Another pending check had the current size and mtime but a different
    // identity when admitted. It must not certify the current file on restart.
    queued.params["source_version"] = json!("0".repeat(64));
    queued.params["source_bytes"] = json!(file.byte_size);
    queued.params["source_mtime"] = json!(file.mtime);
    let (replaced, _) = app.db.with(|c| enqueue(c, &queued)).unwrap();
    jobs::recover(&app).await.unwrap();
    let old = wait_for(&app, legacy).await;
    assert_eq!(old.state, JobState::Interrupted);
    let failed = wait_for(&app, replaced).await;
    assert_eq!(failed.state, JobState::Failed);
    assert_eq!(failed.error_code.as_deref(), Some("CONFLICT"));
    assert!(files::get(&app, &id).await.unwrap().sha256.is_none());

    let retry = jobs::retry(&app, &old.id).await.unwrap();
    assert_ne!(retry.id, old.id);
    let completed = wait_for(&app, retry).await;
    assert_eq!(completed.state, JobState::Completed);
    let expected = hex::encode(Sha256::digest(ORIGINAL));
    assert_eq!(
        files::get(&app, &id).await.unwrap().sha256.as_deref(),
        Some(expected.as_str())
    );
    assert_eq!(fs::read(path).unwrap(), ORIGINAL);
    app.stop().await;
}
