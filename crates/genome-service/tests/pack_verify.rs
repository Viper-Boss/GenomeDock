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

fn recovered(id: &str, directory: &Path) -> CreateJobRequest {
    serde_json::from_value(json!({
        "kind":"pack_verify", "recovered":{"source_job_id":id,"directory":directory}
    }))
    .unwrap()
}

fn with_receipt(id: &str, directory: &Path, receipt: &serde_json::Value) -> CreateJobRequest {
    serde_json::from_value(json!({
        "kind":"pack_verify", "recovered":{"source_job_id":id,"directory":directory,"receipt":receipt}
    }))
    .unwrap()
}

fn reads_receipt(zip: &[u8], raw: &[u8]) -> serde_json::Value {
    json!({
        "format":"GenomeDock-extracted-v1", "kind":"reads_zip",
        "archive_sha256":sha(zip),"archive_bytes":zip.len(),"input_bytes":raw.len(),
        "files":[{"entry":"R1.fastq","bytes":raw.len(),"sha256":sha(raw)}]
    })
}

#[test]
fn receipt_schema_is_closed_and_bounded() {
    let reads = reads_receipt(b"zip", b"a");
    let instrument = json!({
        "format":"GenomeDock-extracted-v1","kind":"instrument_zip","archive_sha256":sha(b"zip"),
        "archive_bytes":3, "input_bytes":0, "inventory_sha256":sha(b"bcl"),"file_count":1,
        "formats":{"bcl.gz":1},"skipped":99_999
    });
    let body = |receipt: &serde_json::Value| {
        json!({
            "kind":"pack_verify", "recovered":{"source_job_id":"previous","directory":"x","receipt":receipt}
        })
    };
    let rejects = |r: &serde_json::Value| {
        assert!(serde_json::from_value::<CreateJobRequest>(body(r)).is_err(), "{r}");
    };
    rejects(&json!(null));
    for record in [&reads, &instrument] {
        let decoded: CreateJobRequest = serde_json::from_value(body(record)).unwrap();
        assert_eq!(decoded.recovered.unwrap().receipt.as_ref(), Some(record));
        for (k, v) in [
            ("format", json!("GenomeDock-extracted-v2")),
            ("format", json!({"GenomeDock-extracted-v1": null})),
            ("archive_bytes", json!(1u64 << 53)),
            ("archive_bytes", json!(0)),
            ("archive_bytes", json!(1.5)),
            ("archive_sha256", json!("A".repeat(64))),
            ("input_bytes", json!(-1)),
            ("kind", json!("reads_cram")),
            ("directory", json!("PrivateQA")),
        ] {
            let mut malformed = record.clone();
            malformed[k] = v;
            rejects(&malformed);
        }
    }
    let mut paired = reads.clone();
    paired["files"]
        .as_array_mut()
        .unwrap()
        .push(json!({"entry":"R2.fastq.gz","bytes":3,"sha256":sha(b"abc")}));
    paired["input_bytes"] = json!(4);
    assert!(serde_json::from_value::<CreateJobRequest>(body(&paired)).is_ok());
    paired["files"][1]["entry"] = json!("R1.fastq");
    rejects(&paired);
    let mut positional = reads.clone();
    positional["files"][0] = json!(["R1.fastq", 1, sha(b"a")]);
    rejects(&positional);
    positional["files"] = json!([]);
    rejects(&positional);
    for (k, v) in [
        ("entry", json!("R2.fastq")),
        ("entry", json!("../R1.fastq")),
        ("bytes", json!(0)),
        ("bytes", json!(2)),
        ("sha256", json!("f".repeat(63))),
        ("path", json!("PrivateQA")),
    ] {
        let mut malformed = reads.clone();
        malformed["files"][0][k] = v;
        rejects(&malformed);
    }
    for (k, v) in [
        ("file_count", json!(0)),
        ("file_count", json!(40_001)),
        ("formats", json!({".bcl":1})),
        ("formats", json!({"bcl":0,"cbcl":1})),
        ("formats", json!({"bcl":2})),
        ("formats", json!({})),
        ("formats", json!({"bcl":1,"other":1})),
        ("skipped", json!(100_000)),
        ("input_bytes", json!((8u64 << 40) + 1)),
        ("files", json!([])),
        ("inventory_sha256", json!("B".repeat(64))),
    ] {
        let mut malformed = instrument.clone();
        malformed[k] = v;
        rejects(&malformed);
    }
    for (record, key) in [
        (&instrument, r#""bcl.gz":1"#),
        (&reads, r#""bytes":1"#),
        (&reads, r#""archive_bytes":3"#),
    ] {
        let payload = body(record).to_string();
        let repeated = payload.replace(key, &format!("{key},{key}"));
        assert_ne!(payload, repeated);
        assert!(serde_json::from_str::<CreateJobRequest>(&repeated).is_err());
    }
}

#[tokio::test]
async fn reads_zip_request_id_is_bound_to_the_original_submission_in_both_directions() {
    let tmp = tempfile::tempdir().unwrap();
    let f = Fixture::new(tmp.path(), 2).await;
    let key = "mp17jf10-abc129xy-1";
    let hash_key = "mp17jf10--2";
    let request = CreateJobRequest {
        kind: JobKind::ReadsZip,
        client_request_id: Some(key.into()),
        file_id: Some(f.file_id.clone()),
        output_dir: Some(f.copy.parent().unwrap().to_str().unwrap().into()),
        output_name: Some("PrivateQA-first.zip".into()),
        ..Default::default()
    };
    let first = jobs::create(&f.app, request.clone()).await.unwrap();
    let done = wait(&f.app, first, JobState::Completed).await;
    let archive = PathBuf::from(done.output_path.as_ref().unwrap());
    // The path is now occupied. Lookup must never re-plan or re-submit.
    let found = jobs::lookup_reads_zip(&f.app, key).await.unwrap();
    assert_eq!(found.id, done.id);
    assert_eq!(found.state, JobState::Completed);
    fs::rename(&archive, &f.copy).unwrap();
    let hash = CreateJobRequest {
        kind: JobKind::Sha256,
        client_request_id: Some(hash_key.into()),
        file_id: Some(f.file_id.clone()),
        ..Default::default()
    };
    let hashed = jobs::create(&f.app, hash.clone()).await.unwrap();
    wait(&f.app, hashed, JobState::Completed).await;
    for other in [hash_key, "mp17jf10-abc129xy-3"] {
        assert_eq!(
            jobs::lookup_reads_zip(&f.app, other).await.unwrap_err().code,
            ErrorCode::NotFound
        );
    }
    for changed in [
        CreateJobRequest {
            output_name: Some("PrivateQA-other.zip".into()),
            ..request.clone()
        },
        CreateJobRequest {
            threads: Some(1),
            ..request.clone()
        },
        CreateJobRequest {
            client_request_id: Some(hash_key.into()),
            ..request.clone()
        },
        CreateJobRequest {
            client_request_id: Some(key.into()),
            ..hash
        },
    ] {
        f.rejected(changed, ErrorCode::Conflict).await;
    }
    let same = jobs::create(&f.app, request).await.unwrap();
    assert_eq!(same.id, done.id);
    assert_eq!(jobs::list(&f.app, "all", 1, 10).await.unwrap().1, 3);
    assert!(!archive.exists());
    f.app.stop().await;
}

#[tokio::test]
async fn zip_round_trip_counts_original_bytes_across_gzip_members_and_mixed_mates() {
    use std::io::{Read, Write};
    let tmp = tempfile::tempdir().unwrap();
    let f = Fixture::new(tmp.path(), 1).await;
    let root = f.copy.parent().unwrap();
    let r1 = root.join("PrivateQA-读段.FQ.GZ");
    let r2 = root.join("PrivateQA-另一端.FASTQ");
    // One record spans a CRLF split over gzip members, including an empty member.
    let mut first = Vec::new();
    for part in [
        b"@PrivateQA-0/1 1:N:0:TAG comment\r\nacGT\r".as_slice(),
        b"",
        b"\n+PrivateQA-0/1\r\n@+!!\r\n@PrivateQA-1/1 1:N:0:TAG\r\nRY\r\nN\r\n+\r\n@!\r\n+",
    ] {
        let mut encoder = flate2::write::GzEncoder::new(&mut first, flate2::Compression::fast());
        encoder.write_all(part).unwrap();
        encoder.finish().unwrap();
    }
    let second = b"@PrivateQA-0/2 2:N:0:TAG\nAC\n+\nII\n@PrivateQA-1/2 2:N:0:TAG\nTGA\n+\n~~~\n";
    fs::write(&r1, &first).unwrap();
    fs::write(&r2, second).unwrap();
    let a = files::register(&f.app, r1.to_str().unwrap(), true).await.unwrap();
    let b = files::register(&f.app, r2.to_str().unwrap(), true).await.unwrap();
    for paired in [false, true] {
        let req = CreateJobRequest {
            kind: JobKind::ReadsZip,
            file_id: Some(a.id.clone()),
            second_file_id: paired.then(|| b.id.clone()),
            output_name: paired.then(|| "pair.zip".into()),
            ..Default::default()
        };
        let job = jobs::create(&f.app, req).await.unwrap();
        let total = first.len() + if paired { second.len() } else { 0 };
        assert_eq!(
            job.params["estimated_output_bytes"],
            total + total.div_ceil(50) + (16 << 20)
        );
        let result = wait(&f.app, job, JobState::Completed).await.result.unwrap();
        let path = root.join(if paired {
            "pair.zip"
        } else {
            "PrivateQA-读段.reads.zip"
        });
        let bytes = fs::read(path).unwrap();
        assert_eq!(result["sha256"], sha(&bytes));
        assert_eq!(result["bytes"], bytes.len());
        assert_eq!(result["input_bytes"], total);
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
        let mut entries = Vec::new();
        for (name, raw, bases) in [("R1.fastq.gz", first.as_slice(), 7), ("R2.fastq", second, 5)] {
            let mut restored = Vec::new();
            zip.by_name(name).unwrap().read_to_end(&mut restored).unwrap();
            assert_eq!(restored, raw);
            entries.push(json!({"entry":name,"bytes":raw.len(),"sha256":sha(raw),"reads":2,"bases":bases}));
            if !paired {
                break;
            }
        }
        assert_eq!(zip.len(), entries.len() + 1);
        assert_eq!(result["files"], json!(entries));
        let manifest: serde_json::Value = serde_json::from_reader(zip.by_name("manifest.json").unwrap()).unwrap();
        let layout = if paired { "paired" } else { "single" };
        assert_eq!(
            manifest,
            json!({"schema":1,"layout":layout,"files":entries,"reference":null})
        );
    }
    assert_eq!(fs::read(r1).unwrap(), first);
    assert_eq!(fs::read(r2).unwrap(), second);
    f.app.stop().await;
}

#[tokio::test]
async fn zip_rejects_gapped_later_record_after_successful_format_detection() {
    let tmp = tempfile::tempdir().unwrap();
    let f = Fixture::new(tmp.path(), 1).await;
    let root = f.copy.parent().unwrap();
    let source = root.join("PrivateQA-gaps.fq");
    let raw = b"@PrivateQA-0\nAC\n+\n!!\n@PrivateQA-1\nA-C.\n+\n!!!!\n";
    fs::write(&source, raw).unwrap();
    let input = files::register(&f.app, source.to_str().unwrap(), true).await.unwrap();
    let req = CreateJobRequest {
        kind: JobKind::ReadsZip,
        file_id: Some(input.id),
        ..Default::default()
    };
    let job = jobs::create(&f.app, req).await.unwrap();
    let mut failed = wait(&f.app, job, JobState::Failed).await;
    assert_eq!(failed.error_code.as_deref(), Some(ErrorCode::InvalidInput.as_str()));
    assert!(failed.result.is_none());
    jobs::public_job(&mut failed);
    check_privacy(&failed);
    assert_eq!(fs::read(source).unwrap(), raw);
    assert_eq!(fs::read_dir(root).unwrap().count(), 1);
    f.app.stop().await;
}

#[tokio::test]
async fn recovered_paired_uses_exact_gzip_bytes_and_checks_both_originals() {
    use std::io::Write;
    let tmp = tempfile::tempdir().unwrap();
    let f = Fixture::new(tmp.path(), 1).await;
    let root = f.copy.parent().unwrap();
    let second = root.parent().unwrap().join("PrivateQA-second");
    fs::create_dir(&second).unwrap();
    let r2 = second.join("R2.fastq.gz");
    let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    let seq = format!("@PrivateQA-0\n{}\n+\n{}\n", "ACGT".repeat(64), "I".repeat(256));
    gz.write_all(seq.as_bytes()).unwrap();
    let packed = gz.finish().unwrap();
    fs::write(&r2, &packed).unwrap();
    let id = files::register(&f.app, r2.to_str().unwrap(), true).await.unwrap().id;
    let source = jobs::create(
        &f.app,
        CreateJobRequest {
            kind: JobKind::ReadsZip,
            file_id: Some(f.file_id.clone()),
            second_file_id: Some(id.clone()),
            output_dir: Some(f.archive.parent().unwrap().to_str().unwrap().to_owned()),
            output_name: Some("PrivateQA-pair.zip".into()),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let source = wait(&f.app, source, JobState::Completed).await;
    f.rejected(recovered(&source.id, &second), ErrorCode::SameFile).await;
    let raw = files::get(&f.app, &f.file_id).await.unwrap().path;
    let r1_bytes = fs::copy(&raw, root.join("R1.fastq")).unwrap();
    let entry = root.join("R2.fastq.gz");
    let mut other = packed.clone();
    // Change only gzip's mtime. Plain reads remain exactly the same.
    other[5] ^= 1;
    fs::write(&entry, &other).unwrap();
    let job = jobs::create(&f.app, recovered(&source.id, root)).await.unwrap();
    let failed = wait(&f.app, job, JobState::Failed).await;
    assert_eq!(failed.error_code.as_deref(), Some(ErrorCode::ChecksumFailed.as_str()));
    assert_eq!(fs::read(&entry).unwrap(), other);
    assert_eq!(fs::read(&r2).unwrap(), packed);
    fs::write(&entry, &packed).unwrap();
    let retry = jobs::retry(&f.app, &failed.id).await.unwrap();
    let done = wait(&f.app, retry, JobState::Completed).await;
    assert_eq!(done.result.as_ref().unwrap()["files"], 2);
    assert_eq!(done.result.as_ref().unwrap()["bytes"], r1_bytes + packed.len() as u64);
    check_recovered(done, &source.id, JobKind::ReadsZip);
    assert!(f
        .app
        .db
        .with(|c| genome_storage::files::delete_registration(c, &id))
        .unwrap());
    let e = jobs::create(&f.app, recovered(&source.id, root)).await.unwrap_err();
    assert_eq!(e.code, ErrorCode::InvalidInput);
    assert!(e.message_en.contains("R2") && e.message_en.contains("ZIP"));
    check_privacy(&e);
    f.app.stop().await;
}

#[tokio::test]
async fn recovered_instrument_requires_new_inventory_and_a_separate_tree() {
    let tmp = tempfile::tempdir().unwrap();
    let f = Fixture::new(tmp.path(), 1).await;
    let root = f.copy.parent().unwrap();
    let parent = root.parent().unwrap();
    let input = parent.join("PrivateQA-run");
    let lane = input.join("Lane");
    fs::create_dir_all(&lane).unwrap();
    let original = lane.join("PrivateQA.bcl");
    fs::write(&original, b"1234").unwrap();
    fs::write(input.join("notes.txt"), b"not archived").unwrap();
    fs::write(input.join(".hidden"), b"private").unwrap();
    let directory = input.to_str().unwrap().to_owned();
    let preview = jobs::preview_instrument(&f.app, directory.clone()).await.unwrap();
    let archive = jobs::create(
        &f.app,
        CreateJobRequest {
            kind: JobKind::InstrumentZip,
            output_dir: Some(f.archive.parent().unwrap().to_str().unwrap().to_owned()),
            instrument: Some(jobs::InstrumentSelection {
                directory,
                fingerprint: preview["fingerprint"].as_str().unwrap().to_owned(),
                confirmed: true,
            }),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let archive = wait(&f.app, archive, JobState::Completed).await;
    for forbidden in [parent, &input, &lane] {
        f.rejected(recovered(&archive.id, forbidden), ErrorCode::SameFile).await;
    }
    fs::create_dir(root.join("Lane")).unwrap();
    let target = root.join("Lane/PrivateQA.bcl");
    fs::copy(&original, &target).unwrap();
    fs::write(root.join("manifest.json"), "untrusted").unwrap();
    let req = recovered(&archive.id, root);
    let job = jobs::create(&f.app, req.clone()).await.unwrap();
    let done = wait(&f.app, job, JobState::Completed).await;
    assert_eq!(
        done.result,
        Some(json!({
            "verified":true,"recovered":true,"source_job_id":archive.id,"source_kind":"instrument_zip",
            "files":1,"bytes":4,"skipped":1,"source_skipped":2
        }))
    );
    check_recovered(done, &archive.id, JobKind::InstrumentZip);
    let zip = PathBuf::from(archive.output_path.as_ref().unwrap());
    let bytes = fs::read(&zip).unwrap();
    let checked = jobs::create(&f.app, portable(&zip, &bytes, None)).await.unwrap();
    let checked = wait(&f.app, checked, JobState::Completed).await;
    let record = archive.result.as_ref().unwrap();
    let receipt = json!({
        "format":"GenomeDock-extracted-v1","kind":"instrument_zip","archive_sha256":record["sha256"],
        "archive_bytes":record["bytes"],"input_bytes":record["input_bytes"],
        "inventory_sha256":record["inventory_sha256"],"file_count":record["file_count"],
        "formats":record["formats"],"skipped":record["skipped"]
    });
    let from_receipt = with_receipt(&checked.id, root, &receipt);
    let check = jobs::create(&f.app, from_receipt.clone()).await.unwrap();
    let mut done = wait(&f.app, check, JobState::Completed).await;
    jobs::public_job(&mut done);
    assert_eq!(
        done.result,
        Some(json!({
            "verified":true,"recovered":true,"from_receipt":true,"source_job_id":checked.id,"source_kind":"instrument_zip",
            "files":1,"bytes":4,"skipped":1,"source_skipped":2
        }))
    );
    assert_eq!(
        done.params,
        json!({
            "recovered":true,"from_receipt":true,"source_job_id":checked.id,"source_kind":"instrument_zip"
        })
    );
    check_privacy(&done);
    let renamed = root.join("Lane/moved.bcl");
    fs::rename(&target, &renamed).unwrap();
    let check = jobs::create(&f.app, from_receipt).await.unwrap();
    let failed = wait(&f.app, check, JobState::Failed).await;
    assert_eq!(failed.error_code.as_deref(), Some("CHECKSUM_FAILED"));
    fs::rename(&renamed, &target).unwrap();
    assert_eq!(fs::read(&zip).unwrap(), bytes);
    fs::write(&target, "1235").unwrap();
    let job = jobs::create(&f.app, req.clone()).await.unwrap();
    let failed = wait(&f.app, job, JobState::Failed).await;
    assert_eq!(failed.error_code.as_deref(), Some(ErrorCode::ChecksumFailed.as_str()));
    check_recovered(failed, &archive.id, JobKind::InstrumentZip);
    assert_eq!(fs::read(&original).unwrap(), b"1234");
    assert_eq!(fs::read(&target).unwrap(), b"1235");
    let mut old = archive.result.unwrap();
    old.as_object_mut().unwrap().remove("inventory_sha256");
    f.app
        .db
        .with(|c| genome_storage::jobs::set_result(c, &archive.id, &old))
        .unwrap();
    f.rejected(req, ErrorCode::InvalidInput).await;
    f.app.stop().await;
}

fn check_recovered(mut job: Job, source: &str, kind: JobKind) {
    assert!(job.output_path.is_none());
    assert!(job.params["request"]["recovered"].get("directory").is_none());
    jobs::public_job(&mut job);
    assert_eq!(
        job.params,
        json!({"source_job_id":source, "source_kind":kind, "recovered":true})
    );
    check_privacy(&job);
}

#[tokio::test]
async fn recovered_fastq_checks_only_fixed_names_without_zip_or_manifest() {
    let tmp = tempfile::tempdir().unwrap();
    let f = Fixture::new(tmp.path(), 8).await;
    let raw = files::get(&f.app, &f.file_id).await.unwrap().path;
    let root = f.copy.parent().unwrap();
    let expected = fs::read(&raw).unwrap();
    fs::write(root.join("R1.fastq"), &expected).unwrap();
    let fake = b"not a manifest: PrivateQA";
    fs::write(root.join("manifest.json"), fake).unwrap();
    fs::rename(&f.archive, &f.copy).unwrap();
    let mut req = recovered(&f.source_id, root);
    req.client_request_id = Some("verify-extracted".to_owned());
    let mut events = f.app.subscribe();
    let job = jobs::create(&f.app, req.clone()).await.unwrap();
    let done = wait(&f.app, job, JobState::Completed).await;
    assert_eq!(
        done.result,
        Some(json!({
            "verified":true,"recovered":true,"source_job_id":f.source_id, "source_kind":"reads_zip",
            "files":1,"bytes":expected.len(),"skipped":0
        }))
    );
    assert_eq!(jobs::create(&f.app, req.clone()).await.unwrap().id, done.id);
    let mut other = req.clone();
    other.recovered.as_mut().unwrap().directory = f.archive.parent().unwrap().to_str().unwrap().to_owned();
    f.rejected(other, ErrorCode::Conflict).await;
    let mut switched = verify(&f.source_id, Some(&f.copy));
    switched.client_request_id = req.client_request_id.clone();
    f.rejected(switched, ErrorCode::Conflict).await;
    f.rejected(recovered(&done.id, root), ErrorCode::InvalidInput).await;
    check_privacy(&jobs::events(&f.app, &done.id).await.unwrap());
    let mut seen = false;
    while let Ok(event) = events.try_recv() {
        if let Event::JobUpdated(job) = event {
            if job.id == done.id {
                check_recovered(job, &f.source_id, JobKind::ReadsZip);
                seen = true;
            }
        }
    }
    assert!(seen);
    check_recovered(done, &f.source_id, JobKind::ReadsZip);
    assert_eq!(fs::read(&raw).unwrap(), expected);
    assert_eq!(fs::read(root.join("R1.fastq")).unwrap(), expected);
    assert_eq!(fs::read(root.join("manifest.json")).unwrap(), fake);
    assert_eq!(fs::read(&f.copy).unwrap(), f.bytes);
    f.app.stop().await;
}

#[tokio::test]
async fn recovered_checks_authorization_aliases_modes_and_recorded_names() {
    let tmp = tempfile::tempdir().unwrap();
    let f = Fixture::new(tmp.path(), 2).await;
    let raw = files::get(&f.app, &f.file_id).await.unwrap().path;
    let parent = Path::new(&raw).parent().unwrap();
    let root = f.copy.parent().unwrap();
    let req = recovered(&f.source_id, root);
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
            portable: portable(&f.archive, &f.bytes, None).portable,
            ..req.clone()
        },
        CreateJobRequest {
            threads: Some(2),
            ..req.clone()
        },
        CreateJobRequest {
            output_name: Some("new.zip".into()),
            ..req.clone()
        },
    ] {
        f.rejected(mixed, ErrorCode::InvalidInput).await;
    }
    f.rejected(recovered(&f.source_id, parent), ErrorCode::SameFile).await;
    f.rejected(recovered(&f.source_id, tmp.path()), ErrorCode::PathForbidden)
        .await;
    f.rejected(recovered(&f.source_id, Path::new("child")), ErrorCode::PathForbidden)
        .await;
    let link = root.join("R1.fastq");
    let job = jobs::create(&f.app, req.clone()).await.unwrap();
    let missing = wait(&f.app, job, JobState::Failed).await;
    assert_eq!(missing.error_code.as_deref(), Some(ErrorCode::NotFound.as_str()));
    fs::hard_link(&raw, &link).unwrap();
    let job = jobs::create(&f.app, req.clone()).await.unwrap();
    let failed = wait(&f.app, job, JobState::Failed).await;
    assert_eq!(failed.error_code.as_deref(), Some(ErrorCode::PathForbidden.as_str()));
    check_recovered(failed, &f.source_id, JobKind::ReadsZip);
    #[cfg(unix)]
    {
        let other = f.archive.parent().unwrap();
        std::os::unix::fs::symlink(&raw, other.join("R1.fastq")).unwrap();
        let job = jobs::create(&f.app, recovered(&f.source_id, other)).await.unwrap();
        let failed = wait(&f.app, job, JobState::Failed).await;
        assert_eq!(failed.error_code.as_deref(), Some(ErrorCode::PathForbidden.as_str()));
        let alias = root.join("alias");
        std::os::unix::fs::symlink(parent, &alias).unwrap();
        f.rejected(recovered(&f.source_id, &alias), ErrorCode::PathForbidden)
            .await;
    }
    let mut record = jobs::get(&f.app, &f.source_id).await.unwrap().result.unwrap();
    for bad in ["../PrivateQA-reads.fastq", "R2.fastq", "r1.fastq", "R1.fastq:ads"] {
        record["files"][0]["entry"] = json!(bad);
        f.app
            .db
            .with(|c| genome_storage::jobs::set_result(c, &f.source_id, &record))
            .unwrap();
        f.rejected(req.clone(), ErrorCode::InvalidInput).await;
    }
    f.app.stop().await;
}

#[tokio::test]
async fn recovered_cancel_retry_checks_the_original_selection_again() {
    let tmp = tempfile::tempdir().unwrap();
    let f = Fixture::new(tmp.path(), 8192).await;
    let raw = files::get(&f.app, &f.file_id).await.unwrap().path;
    let root = f.copy.parent().unwrap();
    fs::copy(&raw, root.join("R1.fastq")).unwrap();
    let job = jobs::create(&f.app, recovered(&f.source_id, root)).await.unwrap();
    jobs::cancel(&f.app, &job.id).await.unwrap();
    let cancelled = wait(&f.app, job, JobState::Cancelled).await;
    let next = jobs::retry(&f.app, &cancelled.id).await.unwrap();
    let done = wait(&f.app, next, JobState::Completed).await;
    check_recovered(done, &f.source_id, JobKind::ReadsZip);
    f.app.stop().await;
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
async fn receipt_reconnects_on_fresh_database_without_original_or_zip_access() {
    let tmp = tempfile::tempdir().unwrap();
    let f = Fixture::new(tmp.path(), 2).await;
    let original = files::get(&f.app, &f.file_id).await.unwrap().path;
    let raw = fs::read(&original).unwrap();
    let receipt = reads_receipt(&f.bytes, &raw);
    let root = f.copy.parent().unwrap();
    let entry = root.join("R1.fastq");
    fs::copy(&original, &entry).unwrap();
    let mut cfg = f.app.cfg.clone();
    cfg.data_dir = tmp.path().join("fresh");
    cfg.ensure_dirs().unwrap();
    genome_storage::Db::open(&cfg.db_path())
        .unwrap()
        .with(|db| genome_storage::settings::set(db, "offline", &true))
        .unwrap();
    f.app.stop().await;
    let app = App::start(cfg).await.unwrap();
    assert_eq!(jobs::list(&app, "all", 1, 10).await.unwrap().1, 0);
    let check = jobs::create(&app, portable(&f.archive, &f.bytes, None)).await.unwrap();
    let checked = wait(&app, check, JobState::Completed).await;
    // Only the private successful check is needed, not a newly opened ZIP.
    fs::rename(&f.archive, &f.copy).unwrap();
    fs::write(root.join("manifest.json"), b"ignored").unwrap();
    let mut req = with_receipt(&checked.id, root, &receipt);
    req.client_request_id = Some("test-receipt".into());
    let mut events = app.subscribe();
    let job = jobs::create(&app, req.clone()).await.unwrap();
    let mut done = wait(&app, job, JobState::Completed).await;
    assert_eq!(jobs::create(&app, req.clone()).await.unwrap().id, done.id);
    assert_eq!(done.params["request"]["recovered"]["receipt"], receipt);
    assert!(done.params["request"]["recovered"].get("directory").is_none());
    let params = json!({"recovered":true,"from_receipt":true,"source_job_id":checked.id,"source_kind":"reads_zip"});
    let result = json!({
        "verified":true,"recovered":true,"from_receipt":true,"source_job_id":checked.id,
        "source_kind":"reads_zip","bytes":raw.len(),"files":1,"skipped":0
    });
    jobs::public_job(&mut done);
    assert_eq!(done.result, Some(result));
    assert_eq!(done.params, params);
    let safe = |value: serde_json::Value| {
        check_privacy(&value);
        let wire = value.to_string();
        for secret in [
            sha(&raw),
            sha(&f.bytes),
            "R1.fastq".to_owned(),
            "archive_sha256".to_owned(),
        ] {
            assert!(!wire.contains(&secret));
        }
    };
    safe(json!(done));
    safe(json!(jobs::events(&app, &done.id).await.unwrap()));
    let mut count = 0;
    while let Ok(event) = events.try_recv() {
        if let Event::JobUpdated(mut job) = event {
            jobs::public_job(&mut job);
            assert_eq!(job.params, params);
            safe(json!(job));
            count += 1;
        }
    }
    assert!(count > 0);
    let mut changed = receipt.clone();
    changed["files"][0]["sha256"] = json!(sha(b"other"));
    let mut different_path = req.clone();
    different_path.recovered.as_mut().unwrap().directory = f.archive.parent().unwrap().to_str().unwrap().into();
    let mut different_fields = req.clone();
    different_fields.recovered.as_mut().unwrap().receipt = Some(changed);
    let mut other_kind = portable(&f.copy, &f.bytes, None);
    other_kind.client_request_id = req.client_request_id.clone();
    for bad in [different_fields, different_path, other_kind] {
        let err = jobs::create(&app, bad).await.unwrap_err();
        assert_eq!(err.code, ErrorCode::Conflict);
        safe(json!(err));
    }
    assert_eq!(fs::read(&original).unwrap(), raw);
    assert_eq!(fs::read(&entry).unwrap(), raw);
    assert_eq!(fs::read(&f.copy).unwrap(), f.bytes);
    app.stop().await;
}

#[tokio::test]
async fn receipt_requires_matching_private_portable_zip_and_rebinds_on_retry() {
    let tmp = tempfile::tempdir().unwrap();
    let f = Fixture::new(tmp.path(), 2).await;
    let root = f.copy.parent().unwrap();
    let raw = fs::read(files::get(&f.app, &f.file_id).await.unwrap().path).unwrap();
    let receipt = reads_receipt(&f.bytes, &raw);
    let check = jobs::create(&f.app, portable(&f.archive, &f.bytes, None))
        .await
        .unwrap();
    let checked = wait(&f.app, check, JobState::Completed).await;
    let req = with_receipt(&checked.id, root, &receipt);
    let main = f.copy.with_extension("cram");
    fs::write(&main, &f.bytes).unwrap();
    fs::write(main.with_extension("cram.crai"), b"index").unwrap();
    for (request, state) in [
        (verify(&f.source_id, None), JobState::Completed),
        (portable(&main, &f.bytes, Some(b"index")), JobState::Completed),
        (portable(&f.archive, b"wrong", None), JobState::Failed),
    ] {
        let other = jobs::create(&f.app, request).await.unwrap();
        let other = wait(&f.app, other, state).await;
        f.rejected(with_receipt(&other.id, root, &receipt), ErrorCode::InvalidInput)
            .await;
    }
    f.rejected(with_receipt(&f.source_id, root, &receipt), ErrorCode::InvalidInput)
        .await;
    f.rejected(with_receipt("absent", root, &receipt), ErrorCode::NotFound)
        .await;
    f.rejected(
        with_receipt(&checked.id, tmp.path(), &receipt),
        ErrorCode::PathForbidden,
    )
    .await;
    f.rejected(recovered(&checked.id, root), ErrorCode::InvalidInput).await;
    for (k, v) in [("archive_sha256", json!(sha(b"other"))), ("archive_bytes", json!(1))] {
        let mut changed = receipt.clone();
        changed[k] = v;
        f.rejected(with_receipt(&checked.id, root, &changed), ErrorCode::Conflict)
            .await;
    }
    for bad in [
        CreateJobRequest {
            portable: portable(&f.archive, &f.bytes, None).portable,
            ..req.clone()
        },
        CreateJobRequest {
            verification: verify(&f.source_id, None).verification,
            ..req.clone()
        },
        CreateJobRequest {
            reference_id: Some("other".into()),
            ..req.clone()
        },
        CreateJobRequest {
            kind: JobKind::Sha256,
            ..req.clone()
        },
    ] {
        f.rejected(bad, ErrorCode::InvalidInput).await;
    }
    let entry = root.join("R1.fastq");
    let mut damaged = raw.clone();
    damaged[0] ^= 1;
    fs::write(&entry, &damaged).unwrap();
    let check = jobs::create(&f.app, req).await.unwrap();
    let failed = wait(&f.app, check, JobState::Failed).await;
    assert_eq!(failed.error_code.as_deref(), Some("CHECKSUM_FAILED"));
    assert!(failed.result.is_none());
    assert_eq!(fs::read(&entry).unwrap(), damaged);
    fs::write(&entry, &raw).unwrap();
    let check = jobs::retry(&f.app, &failed.id).await.unwrap();
    let ok = wait(&f.app, check, JobState::Completed).await;
    f.rejected(with_receipt(&ok.id, root, &receipt), ErrorCode::InvalidInput)
        .await;
    let mut changed = checked.result.unwrap();
    changed["bytes"] = json!(1);
    f.app
        .db
        .with(|db| genome_storage::jobs::set_result(db, &checked.id, &changed))
        .unwrap();
    let err = jobs::retry(&f.app, &failed.id).await.unwrap_err();
    assert_eq!(err.code, ErrorCode::Conflict);
    check_privacy(&err);
    assert_eq!(fs::read(&f.archive).unwrap(), f.bytes);
    f.app.stop().await;
}

#[tokio::test]
async fn receipt_survives_cancel_and_queued_restart_without_downgrading_provenance() {
    use genome_storage::jobs::{enqueue, NewJob};
    let tmp = tempfile::tempdir().unwrap();
    let f = Fixture::new(tmp.path(), 8192).await;
    let root = f.copy.parent().unwrap();
    let raw = fs::read(files::get(&f.app, &f.file_id).await.unwrap().path).unwrap();
    fs::write(root.join("R1.fastq"), &raw).unwrap();
    let receipt = reads_receipt(&f.bytes, &raw);
    let check = jobs::create(&f.app, portable(&f.archive, &f.bytes, None))
        .await
        .unwrap();
    let checked = wait(&f.app, check, JobState::Completed).await;
    let job = jobs::create(&f.app, with_receipt(&checked.id, root, &receipt))
        .await
        .unwrap();
    jobs::cancel(&f.app, &job.id).await.unwrap();
    let cancelled = wait(&f.app, job, JobState::Cancelled).await;
    let retry = jobs::retry(&f.app, &cancelled.id).await.unwrap();
    let finished = wait(&f.app, retry, JobState::Completed).await;
    assert_eq!(finished.result.as_ref().unwrap()["from_receipt"], true);
    assert_eq!(finished.params["request"]["recovered"]["receipt"], receipt);
    let cfg = f.app.cfg.clone();
    f.app.stop().await;
    // Model a shutdown between committing the queue transaction and dispatch.
    let mut pending = NewJob {
        kind: JobKind::PackVerify,
        title: finished.title,
        input_file_id: None,
        input_path: Some(root.to_str().unwrap().to_owned()),
        output_path: None,
        params: finished.params,
        progress_kind: finished.progress_kind,
        client_request_id: None,
    };
    let queued = f.app.db.with(|db| enqueue(db, &pending)).unwrap().0;
    pending.params.as_object_mut().unwrap().remove("from_receipt");
    let damaged = f.app.db.with(|db| enqueue(db, &pending)).unwrap().0;
    // The simulated old process must relinquish the data directory before recovery.
    drop(f.app);
    let app = App::start(cfg).await.unwrap();
    let done = wait(&app, queued, JobState::Completed).await;
    assert_eq!(done.result, finished.result);
    let failed = wait(&app, damaged, JobState::Failed).await;
    assert_eq!(failed.error_code.as_deref(), Some("INVALID_INPUT"));
    let err = jobs::retry(&app, &failed.id).await.unwrap_err();
    assert_eq!(err.code, ErrorCode::InvalidInput);
    check_privacy(&err);
    assert_eq!(fs::read(root.join("R1.fastq")).unwrap(), raw);
    assert_eq!(fs::read(&f.archive).unwrap(), f.bytes);
    app.stop().await;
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
