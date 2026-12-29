// SPDX-License-Identifier: AGPL-3.0-only
//! Synthetic references. Exercise actual faidx, offline fallback and rollback.
use flate2::{write::GzEncoder, Compression};
use genome_core::model::{Job, JobState, ValidationStatus};
use genome_core::ErrorCode;
use genome_service::config::{AppConfig, Mode};
use genome_service::references::{self, ImportSource};
use genome_service::{jobs, App};
use sha2::{Digest, Sha256};
use std::{fs, io::Write, path::Path, sync::Arc, time::Duration};

async fn app(root: &Path) -> Arc<App> {
    let cfg = AppConfig {
        mode: Mode::Server,
        data_dir: root.join("db"),
        public_dir: root.join("public"),
        engine_dirs: vec![],
        allowed_roots: vec![root.join("data")],
        allow_private_downloads: false,
        platform_label: "test".into(),
        usage_optout_markers: vec![],
    };
    fs::create_dir_all(root.join("data")).unwrap();
    cfg.ensure_dirs().unwrap();
    genome_storage::Db::open(&cfg.db_path())
        .unwrap()
        .with(|c| genome_storage::settings::set(c, "offline", &true))
        .unwrap();
    let app = App::start(cfg).await.unwrap();
    assert!(app.offline());
    assert!(app.engines.read().await.samtools.ok);
    app.jobs.update_limits(1, 1);
    app
}

fn source(path: &Path) -> ImportSource {
    ImportSource {
        path: path.into(),
        check_policy: true,
        ..Default::default()
    }
}

async fn wait(app: &App, initial: &Job, expected: JobState) -> Job {
    for _ in 0..1000 {
        let j = jobs::get(app, &initial.id).await.unwrap();
        if j.state.is_terminal() {
            assert_eq!(
                j.state, expected,
                "{:?} {:?} {:?}",
                j.stage, j.error_code, j.error_message
            );
            return j;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("reference job timed out");
}

fn gzip(data: &[u8]) -> Vec<u8> {
    let mut enc = GzEncoder::new(Vec::new(), Compression::fast());
    enc.write_all(data).unwrap();
    enc.finish().unwrap()
}

fn clean(app: &App) {
    for dir in [
        app.cfg.references_dir(),
        app.cfg.private_dir(),
        app.cfg.allowed_roots[0].clone(),
    ] {
        assert!(!fs::read_dir(dir)
            .unwrap()
            .flatten()
            .any(|p| p.file_name().to_string_lossy().starts_with(".reference-part-")));
    }
}

#[tokio::test]
async fn read_only_indexes_are_checked_and_preserved_offline() {
    let tmp = tempfile::tempdir().unwrap();
    let a = app(tmp.path()).await;
    let folder = tmp.path().join("data/参考 目录");
    fs::create_dir(&folder).unwrap();
    let original = b">s\r\nacgt\r\n";
    for (stem, index, expected) in [
        ("原件", "s\t4\t4\t4\t6\r\n", JobState::Completed),
        ("旧索引", "s\t4\t3\t4\t6\n", JobState::Failed),
        ("缺列", "s\t4\n", JobState::Failed),
        ("offline", "s\t4\t4\t4\t6", JobState::Completed),
        ("过期偏移", "s\t4\t3\t4\t6\n", JobState::Failed),
    ] {
        if stem == "offline" {
            a.engines.write().await.samtools.ok = false;
        }
        let fasta = folder.join(format!("{stem}.fa"));
        let fai = folder.join(format!("{stem}.fa.fai"));
        fs::write(&fasta, original).unwrap();
        fs::write(&fai, index).unwrap();
        let (_, job) = references::import(&a, source(&fasta)).await.unwrap();
        let done = wait(&a, &job, expected).await;
        if expected == JobState::Failed {
            assert_eq!(done.error_code.as_deref(), Some("CHECKSUM_FAILED"));
        }
        assert_eq!(fs::read(fasta).unwrap(), original);
        assert_eq!(fs::read(fai).unwrap(), index.as_bytes());
        clean(&a);
    }
    assert_eq!(fs::read_dir(folder).unwrap().count(), 10);
    a.stop().await;
}

#[tokio::test]
async fn offline_existing_fai_must_match_wrapping_including_late_contigs() {
    let tmp = tempfile::tempdir().unwrap();
    let a = app(tmp.path()).await;
    a.engines.write().await.samtools.ok = false;
    let mut data = b">first\r\n".to_vec();
    let n = 2 * 1024 * 1024;
    data.extend(std::iter::repeat_n(b'c', n));
    data.extend_from_slice(b"\r\n>next\r\n");
    let offset = data.len();
    data.extend_from_slice(b"AACA\r\nccgt\r\nTT");
    for (stem, width, expected) in [("current", 6, JobState::Completed), ("stale", 5, JobState::Failed)] {
        let fasta = tmp.path().join(format!("data/{stem}.fa"));
        let fai = fasta.with_extension("fa.fai");
        let index = format!("first\t{n}\t8\t{n}\t{}\nnext\t10\t{offset}\t4\t{width}\n", n + 2);
        fs::write(&fasta, &data).unwrap();
        fs::write(&fai, &index).unwrap();
        let (_, job) = references::import(&a, source(&fasta)).await.unwrap();
        wait(&a, &job, expected).await;
        assert_eq!(fs::read(fasta).unwrap(), data);
        assert_eq!(fs::read_to_string(fai).unwrap(), index);
    }
    clean(&a);
    a.stop().await;
}

#[tokio::test]
async fn rollback_only_our_new_files_on_db_error_and_reject_stale_retry() {
    let tmp = tempfile::tempdir().unwrap();
    let a = app(tmp.path()).await;
    let path = tmp.path().join("data/合成 参考.fa.gz");
    let contents = b">s\nACGT\n";
    let bytes = gzip(contents);
    fs::write(&path, &bytes).unwrap();
    let dir = a.cfg.references_dir();
    let mut src = source(&path);
    src.checksum_algo = Some("sha256".into());
    src.checksum_expected = Some(hex::encode(Sha256::digest(&bytes)));
    a.db.with(|c| {
        c.execute_batch(
            "CREATE TRIGGER refuse BEFORE INSERT ON reference_contigs
      BEGIN SELECT RAISE(ABORT,'test'); END;",
        )
        .unwrap();
        Ok(())
    })
    .unwrap();
    let (r, job) = references::import(&a, src).await.unwrap();
    let done = wait(&a, &job, JobState::Failed).await;
    assert_eq!(done.error_code.as_deref(), Some("INTERNAL"));
    assert_ne!(bytes.len(), contents.len());
    assert_eq!(
        references::get(&a, &r.id).await.unwrap().total_bytes,
        bytes.len() as u64
    );
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);
    a.db.with(|c| {
        c.execute_batch("DROP TRIGGER refuse").unwrap();
        Ok(())
    })
    .unwrap();
    let retried = jobs::retry(&a, &job.id).await.unwrap();
    let done = wait(&a, &retried, JobState::Completed).await;
    assert_eq!(done.result.unwrap()["checksum"]["verified"], true);
    assert_eq!(jobs::retry(&a, &job.id).await.unwrap_err().code, ErrorCode::InUse);
    assert_eq!(
        references::get(&a, &r.id).await.unwrap().validation_status,
        ValidationStatus::Verified
    );
    assert_eq!(
        references::get(&a, &r.id).await.unwrap().total_bytes,
        contents.len() as u64
    );
    assert_eq!(fs::read(dir.join("合成 参考.fa")).unwrap(), contents);
    assert!(dir.join("合成 参考.fa.fai").is_file());
    assert_eq!(fs::read(path).unwrap(), bytes);
    clean(&a);
    a.stop().await;
}

#[tokio::test]
async fn gzip_damage_or_prior_index_failure_leaves_no_partial_fasta() {
    let tmp = tempfile::tempdir().unwrap();
    let a = app(tmp.path()).await;
    let dir = a.cfg.references_dir();
    let old = dir.join("prior.fa.fai");
    fs::write(&old, b"s\t4\t1\t4\t5\n").unwrap();
    for stem in ["crc", "prior", "duplicate"] {
        let path = tmp.path().join(format!("data/{stem}.fa.gz"));
        let mut bytes = gzip(b">s\nACGT\n");
        if stem == "crc" {
            bytes.extend(gzip(b">t\nAAAA\n"));
            bytes.pop();
        }
        if stem == "duplicate" {
            bytes.extend(gzip(b">s\nAAAA\n"));
        }
        fs::write(&path, &bytes).unwrap();
        let (r, job) = references::import(&a, source(&path)).await.unwrap();
        wait(&a, &job, JobState::Failed).await;
        assert_eq!(
            references::get(&a, &r.id).await.unwrap().validation_status,
            ValidationStatus::Failed
        );
        assert_eq!(fs::read(&old).unwrap(), b"s\t4\t1\t4\t5\n");
        assert_eq!(fs::read(path).unwrap(), bytes);
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        clean(&a);
    }
    a.stop().await;
}

#[tokio::test]
async fn cancelled_unpack_stops_after_writing_and_removes_only_private_outputs() {
    let tmp = tempfile::tempdir().unwrap();
    let a = app(tmp.path()).await;
    let path = tmp.path().join("data/cancel.fa.gz");
    // Highly compressed multi-member input. Even a decoder with the whole
    // compressed stream buffered must stop between output blocks.
    let mut bytes = gzip(b">s\n");
    let block = gzip(&vec![b'A'; 1 << 20]);
    for _ in 0..256 {
        bytes.extend(&block);
    }
    fs::write(&path, &bytes).unwrap();
    let dir = a.cfg.references_dir();
    let (r, job) = references::import(&a, source(&path)).await.unwrap();
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            if fs::read_dir(&dir)
                .unwrap()
                .flatten()
                .any(|p| p.path().join("input.fa").metadata().is_ok_and(|m| m.len() > 0))
            {
                break;
            }
            tokio::time::sleep(Duration::from_millis(2)).await;
        }
    })
    .await
    .expect("did not observe decompression");
    let cancelling = jobs::cancel(&a, &job.id).await.unwrap();
    assert_eq!(cancelling.stage.as_deref(), Some("decompressing"));
    wait(&a, &job, JobState::Cancelled).await;
    assert_eq!(
        references::get(&a, &r.id).await.unwrap().validation_status,
        ValidationStatus::Failed
    );
    assert_eq!(fs::read(path).unwrap(), bytes);
    assert_eq!(fs::read_dir(dir).unwrap().count(), 0);
    a.stop().await;
}

#[tokio::test]
async fn queued_cancel_and_same_size_source_replacement_never_publish_indexes() {
    let tmp = tempfile::tempdir().unwrap();
    let a = app(tmp.path()).await;
    let data = tmp.path().join("data");
    for name in ["first", "cancel", "replace", "new"] {
        fs::write(data.join(name), b">s\nAAAA\n").unwrap();
    }
    // Keep the first import waiting for the local samtools descriptor
    // while the next jobs queue behind its single I/O permit.
    let held = a.engines.write().await;
    let (_, first) = references::import(&a, source(&data.join("first"))).await.unwrap();
    tokio::time::timeout(Duration::from_secs(5), async {
        while jobs::get(&a, &first.id).await.unwrap().state != JobState::Running {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    let (r, cancelled) = references::import(&a, source(&data.join("cancel"))).await.unwrap();
    jobs::cancel(&a, &cancelled.id).await.unwrap();
    wait(&a, &cancelled, JobState::Cancelled).await;
    assert_eq!(
        references::get(&a, &r.id).await.unwrap().validation_status,
        ValidationStatus::Failed
    );
    let (_, replaced) = references::import(&a, source(&data.join("replace"))).await.unwrap();
    fs::write(data.join("new"), b">s\nCCCC\n").unwrap();
    fs::rename(data.join("replace"), data.join("kept")).unwrap();
    fs::rename(data.join("new"), data.join("replace")).unwrap();
    let retry = jobs::retry(&a, &cancelled.id).await.unwrap();
    assert_eq!(jobs::retry(&a, &cancelled.id).await.unwrap_err().code, ErrorCode::InUse);
    drop(held);
    wait(&a, &first, JobState::Completed).await;
    assert_eq!(
        wait(&a, &replaced, JobState::Failed).await.error_code.as_deref(),
        Some("CONFLICT")
    );
    wait(&a, &retry, JobState::Completed).await;
    assert!(data.join("cancel.fai").is_file());
    assert!(!data.join("replace.fai").exists());
    assert_eq!(fs::read(data.join("kept")).unwrap(), b">s\nAAAA\n");
    assert_eq!(fs::read(data.join("replace")).unwrap(), b">s\nCCCC\n");
    clean(&a);
    a.stop().await;
}
