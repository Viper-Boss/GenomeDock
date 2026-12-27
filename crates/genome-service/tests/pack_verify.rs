// SPDX-License-Identifier: AGPL-3.0-only
//! Local, synthetic backups only. Exercise the persisted queue and its public views.
use genome_core::model::{Job, JobKind, JobState};
use genome_core::ErrorCode;
use genome_service::config::{AppConfig, Mode};
use genome_service::events::Event;
use genome_service::jobs::{self, CreateJobRequest, PackVerification};
use genome_service::{files, references, App};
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

fn sha(data: &[u8]) -> String {
    hex::encode(Sha256::digest(data))
}

fn portable(path: &Path, data: &[u8], index: Option<&[u8]>) -> CreateJobRequest {
    serde_json::from_value(json!({
        "kind": "pack_verify",
        "portable": {"path":path, "sha256":sha(data), "index_sha256":index.map(sha)}
    }))
    .unwrap()
}

fn check_portable(mut job: Job, digests: &[String]) {
    assert!(job.params["request"]["portable"].get("path").is_none());
    jobs::public_job(&mut job);
    assert_eq!(job.params, json!({"portable":true}));
    check_privacy(&job);
    let snapshot = json!(job).to_string().to_ascii_lowercase();
    for hash in digests {
        assert!(!snapshot.contains(hash));
    }
}

#[tokio::test]
async fn portable_zip_verifies_without_history_and_never_exposes_digests() {
    let tmp = tempfile::tempdir().unwrap();
    let f = Fixture::new(tmp.path(), 3).await;
    fs::copy(&f.archive, &f.copy).unwrap();
    // A different data directory has no job history and no registered input.
    let mut cfg = f.app.cfg.clone();
    cfg.data_dir = tmp.path().join("fresh");
    cfg.ensure_dirs().unwrap();
    genome_storage::Db::open(&cfg.db_path())
        .unwrap()
        .with(|db| genome_storage::settings::set(db, "offline", &true))
        .unwrap();
    f.app.stop().await;
    let app = App::start(cfg).await.unwrap();
    app.engines.write().await.samtools.ok = false;
    assert_eq!(jobs::list(&app, "all", 1, 10).await.unwrap().1, 0);
    let hash = sha(&f.bytes);
    let req: CreateJobRequest = serde_json::from_value(json!({
        "kind":"pack_verify","portable":{"path":f.copy,"sha256":hash.to_uppercase()},"client_request_id":"test-key"
    }))
    .unwrap();
    let mut events = app.subscribe();
    let queued = jobs::create(&app, req.clone()).await.unwrap();
    let finished = wait(&app, queued, JobState::Completed).await;
    assert_eq!(
        finished.result,
        Some(json!({
            "verified":true,"portable":true,"bytes":f.bytes.len(),"index_bytes":0
        }))
    );
    assert_eq!(fs::read(&f.copy).unwrap(), f.bytes);
    assert!(jobs::archive_path(&app, &finished.id).await.is_err());
    let mut duplicate = req.clone();
    duplicate.portable.as_mut().unwrap().sha256 = hash.clone();
    assert_eq!(jobs::create(&app, duplicate).await.unwrap().id, finished.id);
    let mut changed_path = req.clone();
    changed_path.portable.as_mut().unwrap().path = f.archive.to_str().unwrap().into();
    let mut changed_hash = req;
    changed_hash.portable.as_mut().unwrap().sha256 = sha(b"other");
    for changed in [changed_path, changed_hash] {
        let err = jobs::create(&app, changed).await.unwrap_err();
        assert_eq!(err.code, ErrorCode::Conflict);
        check_privacy(&err);
    }
    let timeline = jobs::events(&app, &finished.id).await.unwrap();
    assert!(!json!(timeline).to_string().contains(&hash));
    check_privacy(&timeline);
    check_portable(finished, std::slice::from_ref(&hash));
    let mut seen = false;
    while let Ok(event) = events.try_recv() {
        if let Event::JobUpdated(job) = event {
            check_portable(job, std::slice::from_ref(&hash));
            seen = true;
        }
    }
    assert!(seen);
    app.stop().await;
}

#[tokio::test]
async fn portable_rejects_unsupported_extensions_bad_hashes_mixed_modes_and_aliases() {
    let tmp = tempfile::tempdir().unwrap();
    let f = Fixture::new(tmp.path(), 1).await;
    let req = portable(&f.archive, &f.bytes, None);
    for bad in [
        String::new(),
        "0".repeat(63),
        "f".repeat(65),
        "g".repeat(64),
        " ".to_string() + &sha(&f.bytes),
    ] {
        let mut malformed = req.clone();
        malformed.portable.as_mut().unwrap().sha256 = bad;
        f.rejected(malformed, ErrorCode::InvalidInput).await;
    }
    // Unknown fields in the nested object, in particular a second path,
    // must not be silently accepted.
    assert!(serde_json::from_value::<CreateJobRequest>(json!({
        "kind":"pack_verify", "portable":{"path":f.archive,"sha256":sha(&f.bytes),"index_path":f.copy}
    }))
    .is_err());
    for mixed in [
        CreateJobRequest {
            kind: JobKind::Sha256,
            ..req.clone()
        },
        CreateJobRequest {
            file_id: Some(f.file_id.clone()),
            ..req.clone()
        },
        CreateJobRequest {
            verification: verify(&f.source_id, None).verification,
            ..req.clone()
        },
        CreateJobRequest {
            chain_path: Some("other".into()),
            ..req.clone()
        },
        CreateJobRequest {
            threads: Some(1),
            ..req.clone()
        },
        CreateJobRequest {
            reference_id: Some("ref".into()),
            ..req.clone()
        },
        portable(Path::new("relative.zip"), &f.bytes, None),
        portable(&f.archive.with_extension("zip.exe"), &f.bytes, None),
        portable(&f.archive.with_extension("cram"), &f.bytes, None),
        portable(&f.archive, &f.bytes, Some(b"x")),
    ] {
        f.rejected(mixed, ErrorCode::InvalidInput).await;
    }
    let mut no_reference = req.clone();
    no_reference.portable.as_mut().unwrap().reference_sha256 = Some(sha(b"ref"));
    f.rejected(no_reference, ErrorCode::InvalidInput).await;
    let outside = tmp.path().join("PrivateQA-outside.zip");
    fs::copy(&f.archive, &outside).unwrap();
    f.rejected(portable(&outside, &f.bytes, None), ErrorCode::PathForbidden)
        .await;
    fs::hard_link(&outside, &f.copy).unwrap();
    f.rejected(portable(&f.copy, &f.bytes, None), ErrorCode::PathForbidden)
        .await;
    #[cfg(unix)]
    {
        fs::remove_file(&f.copy).unwrap();
        std::os::unix::fs::symlink(&f.archive, &f.copy).unwrap();
        f.rejected(portable(&f.copy, &f.bytes, None), ErrorCode::PathForbidden)
            .await;
    }
    #[cfg(windows)]
    {
        f.rejected(
            portable(Path::new(r"\\PrivateQA\share\copy.zip"), &f.bytes, None),
            ErrorCode::PathForbidden,
        )
        .await;
        f.rejected(
            portable(&f.copy.with_extension("zip:stream.zip"), &f.bytes, None),
            ErrorCode::PathForbidden,
        )
        .await;
    }
    f.app.stop().await;
}

#[tokio::test]
async fn portable_cram_requires_the_adjacent_index_and_retries_both_original_digests() {
    let tmp = tempfile::tempdir().unwrap();
    let f = Fixture::new(tmp.path(), 1).await;
    let main = f.copy.with_extension("CRAM");
    let idx = main.with_extension("CRAM.crai");
    // Verification is byte-only. No parsing or alignment tools are needed.
    let data = b"synthetic CRAM bytes";
    let index = b"synthetic index";
    fs::write(&main, data).unwrap();
    fs::write(main.with_extension("crai"), index).unwrap();
    let mut req = portable(&main, data, Some(index));
    let mut invalid = req.clone();
    invalid.portable.as_mut().unwrap().index_sha256 = Some("bad".into());
    f.rejected(invalid, ErrorCode::InvalidInput).await;
    f.rejected(req.clone(), ErrorCode::NotFound).await;
    fs::hard_link(&main, &idx).unwrap();
    f.rejected(req.clone(), ErrorCode::InvalidInput).await;
    fs::remove_file(&idx).unwrap();
    fs::write(&idx, b"damaged").unwrap();
    req.client_request_id = Some("portable-index-key".into());
    let job = jobs::create(&f.app, req.clone()).await.unwrap();
    let failed = wait(&f.app, job, JobState::Failed).await;
    assert_eq!(failed.error_code.as_deref(), Some("CHECKSUM_FAILED"));
    let mut different = req;
    different.portable.as_mut().unwrap().index_sha256 = Some(sha(b"damaged"));
    f.rejected(different, ErrorCode::Conflict).await;
    fs::write(&idx, index).unwrap();
    fs::write(&main, b"also damaged").unwrap();
    let retry = jobs::retry(&f.app, &failed.id).await.unwrap();
    let wrong_main = wait(&f.app, retry, JobState::Failed).await;
    assert_eq!(wrong_main.error_code.as_deref(), Some("CHECKSUM_FAILED"));
    fs::write(&main, data).unwrap();
    let retry = jobs::retry(&f.app, &wrong_main.id).await.unwrap();
    let done = wait(&f.app, retry, JobState::Completed).await;
    assert_eq!(
        done.result,
        Some(json!({"verified":true,"portable":true,"bytes":data.len(),"index_bytes":index.len()}))
    );
    assert_eq!(fs::read(&main).unwrap(), data);
    assert_eq!(fs::read(&idx).unwrap(), index);
    for snapshot in [failed, wrong_main, done] {
        check_portable(snapshot, &[sha(data), sha(index)]);
    }
    f.app.stop().await;
}

async fn register_reference(app: &Arc<App>, path: &Path) -> String {
    fs::write(path, b">chr1\nACGTACGT\n").unwrap();
    fs::write(path.with_extension("fa.fai"), b"chr1\t8\t6\t8\t9\n").unwrap();
    let (record, job) = references::import(
        app,
        references::ImportSource {
            path: path.into(),
            check_policy: true,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    wait(app, job, JobState::Completed).await;
    record.id
}

#[tokio::test]
async fn portable_reference_requires_matching_bytes_even_if_m5_is_unchanged() {
    let tmp = tempfile::tempdir().unwrap();
    let f = Fixture::new(tmp.path(), 2).await;
    let path = f.copy.with_extension("fa");
    let rid = register_reference(&f.app, &path).await;
    let renamed = path.with_file_name("PrivateQA-renamed.fa");
    let other = register_reference(&f.app, &renamed).await;
    let original = fs::read(&path).unwrap();
    let mut req = portable(&f.archive, &f.bytes, None);
    req.client_request_id = Some("portable-with-fasta".into());
    req.reference_id = Some(other.clone());
    req.portable.as_mut().unwrap().reference_sha256 = Some("bad".into());
    f.rejected(req.clone(), ErrorCode::InvalidInput).await;
    req.portable.as_mut().unwrap().reference_sha256 = Some(sha(&original));
    let job = jobs::create(&f.app, req.clone()).await.unwrap();
    assert_eq!(job.params["reference_id"], other);
    let result = wait(&f.app, job, JobState::Completed).await;
    assert_eq!(
        result.result,
        Some(json!({
            "verified":true,"portable":true,"bytes":f.bytes.len(),"index_bytes":0,"reference_verified":true
        }))
    );
    check_portable(result, &[sha(&f.bytes), sha(&original)]);
    let mut conflict = req.clone();
    conflict.reference_id = Some(rid);
    f.rejected(conflict, ErrorCode::Conflict).await;
    let mut conflict = req.clone();
    conflict.portable.as_mut().unwrap().reference_sha256 = Some(sha(b"other"));
    f.rejected(conflict, ErrorCode::Conflict).await;
    req.client_request_id = None;
    let mut invalid_main = req.clone();
    invalid_main.portable.as_mut().unwrap().sha256 = sha(b"other");
    let job = jobs::create(&f.app, invalid_main).await.unwrap();
    let failed = wait(&f.app, job, JobState::Failed).await;
    assert_eq!(failed.error_code.as_deref(), Some("CHECKSUM_FAILED"));
    let windows = b">chr1\r\nACGTACGT\r\n";
    fs::write(&renamed, windows).unwrap();
    let job = jobs::create(&f.app, req.clone()).await.unwrap();
    let mismatch = wait(&f.app, job, JobState::Failed).await;
    assert_eq!(mismatch.error_code.as_deref(), Some("REFERENCE_MISMATCH"));
    assert!(mismatch.error_message.as_deref().unwrap().contains("SHA-256"));
    assert!(mismatch.result.is_none());
    let id = mismatch.id.clone();
    check_portable(mismatch, &[sha(&f.bytes), sha(&original), sha(windows)]);
    // Matching file SHA-256 cannot override the library's old sequence M5.
    let changed = b">chr1\nTCGTACGT\n";
    fs::write(&renamed, changed).unwrap();
    req.portable.as_mut().unwrap().reference_sha256 = Some(sha(changed));
    let job = jobs::create(&f.app, req).await.unwrap();
    let failed = wait(&f.app, job, JobState::Failed).await;
    assert_eq!(failed.error_code.as_deref(), Some("REFERENCE_MISMATCH"));
    fs::write(&renamed, &original).unwrap();
    let job = jobs::retry(&f.app, &id).await.unwrap();
    let result = wait(&f.app, job, JobState::Completed).await;
    assert_eq!(result.result.unwrap()["reference_verified"], true);
    f.app.stop().await;
}

#[tokio::test]
async fn portable_cancelled_job_retries_the_selected_path_and_digest() {
    let tmp = tempfile::tempdir().unwrap();
    let f = Fixture::new(tmp.path(), 1).await;
    let content = vec![13u8; 8 << 20];
    fs::write(&f.copy, &content).unwrap();
    let req = portable(&f.copy, &content, None);
    let job = jobs::create(&f.app, req).await.unwrap();
    jobs::cancel(&f.app, &job.id).await.unwrap();
    let cancelled = wait(&f.app, job, JobState::Cancelled).await;
    let retry = jobs::retry(&f.app, &cancelled.id).await.unwrap();
    let result = wait(&f.app, retry, JobState::Completed).await;
    assert_eq!(result.result.unwrap()["bytes"], content.len());
    assert_eq!(fs::read(&f.copy).unwrap(), content);
    f.app.stop().await;
}
