// SPDX-License-Identifier: AGPL-3.0-only
//! Local, synthetic backups only. Exercise the persisted queue and its public views.
use genome_core::model::{Job, JobKind, JobState};
use genome_core::ErrorCode;
use genome_service::config::{AppConfig, Mode};
use genome_service::events::Event;
use genome_service::jobs::{self, CreateJobRequest, PackVerification};
use genome_service::{files, App};
use genome_tools::testdata::Rng;
use serde_json::json;
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

async fn wait(app: &App, job: Job, expected: JobState) -> Job {
    for _ in 0..1200 {
        let j = jobs::get(app, &job.id).await.unwrap();
        if j.state.is_terminal() {
            assert_eq!(j.state, expected, "{:?} {:?}", j.stage, j.error_code);
            return j;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("backup job timed out");
}

fn check_privacy(value: &impl serde::Serialize) {
    assert!(!serde_json::to_string(value).unwrap().contains("PrivateQA"));
}

fn verify(id: &str, copy: Option<&Path>) -> CreateJobRequest {
    CreateJobRequest {
        kind: JobKind::PackVerify,
        verification: Some(PackVerification {
            source_job_id: id.to_string(),
            copy_path: copy.map(|p| p.to_str().unwrap().to_owned()),
        }),
        ..Default::default()
    }
}

struct Fixture {
    app: Arc<App>,
    file_id: String,
    source_id: String,
    archive: PathBuf,
    copy: PathBuf,
    bytes: Vec<u8>,
}

impl Fixture {
    async fn new(root: &Path, reads: usize) -> Self {
        let dir = root.join("PrivateQA-data");
        let output = dir.join("PrivateQA-output");
        let copies = dir.join("PrivateQA-副本 # % &");
        fs::create_dir_all(&output).unwrap();
        fs::create_dir_all(&copies).unwrap();
        let cfg = AppConfig {
            mode: Mode::Server,
            data_dir: root.join("db"),
            public_dir: root.join("public"),
            engine_dirs: vec![],
            allowed_roots: vec![dir.clone()],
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
        // Exercise a missing local engine even on CI hosts that ship samtools.
        app.engines.write().await.samtools.ok = false;

        let raw = dir.join("PrivateQA-reads.fastq");
        let mut rng = Rng::new(398);
        let mut records = Vec::new();
        for i in 0..reads {
            records.extend_from_slice(format!("@PrivateQA-{i}\n{}\n+\n", "ACTG".repeat(64)).as_bytes());
            records.extend((0..256).map(|_| b'!' + rng.below(41) as u8));
            records.push(b'\n');
        }
        fs::write(&raw, &records).unwrap();
        let file_id = files::register(&app, raw.to_str().unwrap(), true).await.unwrap().id;
        let name = "PrivateQA-original.zip";
        let req = CreateJobRequest {
            kind: JobKind::ReadsZip,
            file_id: Some(file_id.clone()),
            output_dir: Some(output.to_str().unwrap().to_owned()),
            output_name: Some(name.into()),
            ..Default::default()
        };
        let job = jobs::create(&app, req).await.unwrap();
        let source = wait(&app, job, JobState::Completed).await;
        let archive = output.join(name);
        let bytes = fs::read(&archive).unwrap();
        assert_eq!(source.result.unwrap()["sha256"], hex::encode(Sha256::digest(&bytes)));
        assert_eq!(fs::read(raw).unwrap(), records);
        Self {
            app,
            file_id,
            source_id: source.id,
            archive,
            copy: copies.join("PrivateQA-移动后.zip"),
            bytes,
        }
    }

    async fn rejected(&self, req: CreateJobRequest, expected: ErrorCode) {
        let err = jobs::create(&self.app, req).await.unwrap_err();
        assert_eq!(err.code, expected);
        check_privacy(&err);
    }

    async fn checked(&self, job: Job, expected: JobState, copy: bool) -> Job {
        let mut finished = wait(&self.app, job, expected).await;
        assert_eq!(finished.kind, JobKind::PackVerify);
        assert!(finished.output_path.is_none());
        if expected == JobState::Completed {
            assert_eq!(
                finished.result,
                Some(json!({
                    "verified": true,
                    "source_job_id": self.source_id,
                    "source_kind": "reads_zip",
                    "bytes": self.bytes.len(),
                    "index_bytes": 0,
                    "copy": copy,
                }))
            );
        } else {
            assert!(finished.result.is_none());
        }
        jobs::public_job(&mut finished);
        check_privacy(&finished);
        check_privacy(&jobs::events(&self.app, &finished.id).await.unwrap());
        finished
    }
}

#[tokio::test]
async fn original_then_relocated_copy_and_public_snapshots() {
    let tmp = tempfile::tempdir().unwrap();
    let f = Fixture::new(tmp.path(), 3).await;
    let mut updates = f.app.subscribe();
    let original = jobs::create(&f.app, verify(&f.source_id, None)).await.unwrap();
    f.checked(original, JobState::Completed, false).await;
    assert_eq!(fs::read(&f.archive).unwrap(), f.bytes);

    fs::rename(&f.archive, &f.copy).unwrap();
    f.rejected(verify(&f.source_id, None), ErrorCode::NotFound).await;
    let moved = jobs::create(&f.app, verify(&f.source_id, Some(&f.copy))).await.unwrap();
    f.checked(moved, JobState::Completed, true).await;
    assert!(!f.archive.exists());
    assert_eq!(fs::read(&f.copy).unwrap(), f.bytes);
    assert_eq!(fs::read_dir(f.copy.parent().unwrap()).unwrap().count(), 1);
    let mut seen = false;
    while let Ok(event) = updates.try_recv() {
        if let Event::JobUpdated(mut snapshot) = event {
            if snapshot.kind == JobKind::PackVerify {
                jobs::public_job(&mut snapshot);
                check_privacy(&snapshot);
                seen = true;
            }
        }
    }
    assert!(seen);
    f.app.stop().await;
}

#[tokio::test]
async fn explicit_backup_in_hidden_folder_and_missing_parent() {
    let tmp = tempfile::tempdir().unwrap();
    let f = Fixture::new(tmp.path(), 1).await;
    let folder = f.copy.parent().unwrap().join(".backups");
    let archive = folder.join("renamed.ZIP");
    f.rejected(verify(&f.source_id, Some(&archive)), ErrorCode::NotFound)
        .await;
    fs::create_dir(&folder).unwrap();
    fs::copy(&f.archive, &archive).unwrap();
    let job = jobs::create(&f.app, verify(&f.source_id, Some(&archive)))
        .await
        .unwrap();
    f.checked(job, JobState::Completed, true).await;
    assert_eq!(fs::read(archive).unwrap(), f.bytes);
    f.app.stop().await;
}

#[tokio::test]
async fn manually_selecting_original_or_hardlink_never_counts_as_a_separate_copy() {
    let tmp = tempfile::tempdir().unwrap();
    let f = Fixture::new(tmp.path(), 2).await;
    f.rejected(verify(&f.source_id, Some(&f.archive)), ErrorCode::SameFile)
        .await;
    fs::hard_link(&f.archive, &f.copy).unwrap();
    f.rejected(verify(&f.source_id, Some(&f.copy)), ErrorCode::SameFile)
        .await;
    let original = jobs::create(&f.app, verify(&f.source_id, None)).await.unwrap();
    f.checked(original, JobState::Completed, false).await;
    fs::remove_file(&f.copy).unwrap();
    fs::copy(&f.archive, &f.copy).unwrap();
    let valid = jobs::create(&f.app, verify(&f.source_id, Some(&f.copy))).await.unwrap();
    f.checked(valid, JobState::Completed, true).await;
    f.app.stop().await;
}

#[tokio::test]
async fn reject_unauthorized_missing_truncated_and_recursive_verification() {
    let tmp = tempfile::tempdir().unwrap();
    let f = Fixture::new(tmp.path(), 1).await;
    let outside_dir = tmp.path().join("PrivateQA-data-sibling");
    fs::create_dir(&outside_dir).unwrap();
    let outside = outside_dir.join("PrivateQA-outside.zip");
    fs::write(&outside, &f.bytes).unwrap();
    f.rejected(verify(&f.source_id, Some(&outside)), ErrorCode::PathForbidden)
        .await;
    f.rejected(verify(&f.source_id, Some(&f.copy)), ErrorCode::NotFound)
        .await;
    let wrong_type = f.copy.with_extension("zip.exe");
    fs::write(&wrong_type, &f.bytes).unwrap();
    f.rejected(verify(&f.source_id, Some(&wrong_type)), ErrorCode::InvalidInput)
        .await;
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&outside, &f.copy).unwrap();
        f.rejected(verify(&f.source_id, Some(&f.copy)), ErrorCode::PathForbidden)
            .await;
        fs::remove_file(&f.copy).unwrap();
    }
    let partial = &f.bytes[..f.bytes.len() - 1];
    fs::write(&f.copy, partial).unwrap();
    f.rejected(verify(&f.source_id, Some(&f.copy)), ErrorCode::Conflict)
        .await;
    assert_eq!(fs::read(&f.copy).unwrap(), partial);
    let first = jobs::create(&f.app, verify(&f.source_id, None)).await.unwrap();
    let checked = f.checked(first, JobState::Completed, false).await;
    f.rejected(verify(&checked.id, Some(&f.archive)), ErrorCode::InvalidInput)
        .await;
    assert_eq!(fs::read(&f.archive).unwrap(), f.bytes);
    assert_eq!(fs::read(outside).unwrap(), f.bytes);
    f.app.stop().await;
}

#[tokio::test]
async fn offline_sha256_works_without_tools_but_is_not_an_archive_record() {
    let tmp = tempfile::tempdir().unwrap();
    let f = Fixture::new(tmp.path(), 1).await;
    assert!(matches!(f.app.tools().await, Err(e) if e.code == ErrorCode::EngineNotFound));
    let sha = jobs::create(
        &f.app,
        CreateJobRequest {
            kind: JobKind::Sha256,
            file_id: Some(f.file_id.clone()),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let unrelated = wait(&f.app, sha, JobState::Completed).await;
    let raw = fs::read(tmp.path().join("PrivateQA-data/PrivateQA-reads.fastq")).unwrap();
    assert_eq!(unrelated.result.unwrap()["sha256"], hex::encode(Sha256::digest(&raw)));
    f.rejected(verify(&unrelated.id, Some(&f.archive)), ErrorCode::InvalidInput)
        .await;
    assert_eq!(fs::read(&f.archive).unwrap(), f.bytes);
    f.app.stop().await;
}

#[tokio::test]
async fn equal_size_corruption_fails_asynchronously_and_preserves_both_files() {
    let tmp = tempfile::tempdir().unwrap();
    let f = Fixture::new(tmp.path(), 3).await;
    let mut damaged = f.bytes.clone();
    damaged[f.bytes.len() / 2] ^= 1;
    fs::write(&f.copy, &damaged).unwrap();
    let job = jobs::create(&f.app, verify(&f.source_id, Some(&f.copy))).await.unwrap();
    let failed = f.checked(job, JobState::Failed, true).await;
    assert_eq!(failed.error_code.as_deref(), Some(ErrorCode::ChecksumFailed.as_str()));
    assert_eq!(fs::read(&f.copy).unwrap(), damaged);
    assert_eq!(fs::read(&f.archive).unwrap(), f.bytes);
    f.app.stop().await;
}

#[tokio::test]
async fn cancelled_copy_retries_the_same_path_without_original() {
    let tmp = tempfile::tempdir().unwrap();
    // Keep hashing long enough to exercise cancellation even on fast disks.
    let f = Fixture::new(tmp.path(), 16384).await;
    fs::rename(&f.archive, &f.copy).unwrap();
    let job = jobs::create(&f.app, verify(&f.source_id, Some(&f.copy))).await.unwrap();
    jobs::cancel(&f.app, &job.id).await.unwrap();
    let cancelled = f.checked(job, JobState::Cancelled, true).await;
    assert_eq!(fs::read(&f.copy).unwrap(), f.bytes);
    let retry = jobs::retry(&f.app, &cancelled.id).await.unwrap();
    assert_ne!(retry.id, cancelled.id);
    f.checked(retry, JobState::Completed, true).await;
    assert_eq!(fs::read(&f.copy).unwrap(), f.bytes);
    assert!(!f.archive.exists());
    f.app.stop().await;
}
