// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Viper-Boss and GenomeDock contributors

//! End-to-end service test with real engines on synthetic public data.
//! Skipped when samtools is not installed.

use genome_core::model::{JobKind, JobState, ValidationStatus};
use genome_core::ErrorCode;
use genome_service::config::{AppConfig, Mode};
use genome_service::jobs::{self, CreateJobRequest};
use genome_service::references::{self, ImportSource};
use genome_service::{files, App};
use genome_tools::samtools::Tools;
use genome_tools::testdata::{fasta, paired_sam, random_seq, Rng};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

fn engine_dirs() -> Vec<PathBuf> {
    vec![PathBuf::from("/opt/samtools/bin")]
}

async fn wait_job(app: &Arc<App>, id: &str) -> genome_core::model::Job {
    for _ in 0..600 {
        let j = jobs::get(app, id).await.unwrap();
        if j.state.is_terminal() {
            return j;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!("job {id} did not finish");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn cram_workflow_end_to_end() {
    let Some((samtools, _)) = genome_tools::engine::locate("samtools", &engine_dirs()) else {
        eprintln!("samtools not found — skipping");
        return;
    };
    let tmp = tempfile::tempdir().unwrap();
    let data = tmp.path().join("mydata");
    std::fs::create_dir_all(&data).unwrap();
    let outside = tmp.path().join("outside");
    std::fs::create_dir_all(&outside).unwrap();

    // --- synthetic fixtures -------------------------------------------
    let mut rng = Rng::new(7);
    let contigs = vec![
        ("chr1".to_string(), random_seq(&mut rng, 30_000)),
        ("chr2".to_string(), random_seq(&mut rng, 20_000)),
    ];
    let good_fa = data.join("ref_good.fa");
    std::fs::write(&good_fa, fasta(&contigs)).unwrap();
    let digests =
        genome_core::fasta::digest_fasta(std::io::BufReader::new(std::fs::File::open(&good_fa).unwrap()), |_| {
            true
        })
        .unwrap();
    let md5s: Vec<String> = digests.iter().map(|d| d.md5.clone()).collect();
    let sam = tmp.path().join("s.sam");
    let mut reads = paired_sam(&contigs, &md5s, 300, &mut rng);
    reads.push_str("unaligned\t4\t*\t0\t0\t*\t*\t0\t0\tACGT\tIIII\n");
    std::fs::write(&sam, reads).unwrap();
    let tools = Tools {
        samtools: samtools.clone(),
        bgzip: None,
        tabix: None,
        ref_cache: tmp.path().join("rc"),
    };
    let cram = data.join("WGS_30x_sample.cram");
    // A plain samtools CRAM, as another program would write it.
    let encode = genome_tools::ToolCommand::new(&tools.samtools)
        .args(["view", "--no-PG", "-C", "-T"])
        .arg(&good_fa)
        .arg("-o")
        .arg(&cram)
        .arg(&sam);
    let out = genome_tools::run(vec![encode], Default::default(), vec![], |_| {})
        .await
        .unwrap();
    assert!(out.success(), "{:?}", out.stderr_tail);
    // same names/lengths, different content
    let mut bad = contigs.clone();
    bad[1].1[5] = if bad[1].1[5] == b'G' { b'T' } else { b'G' };
    let bad_fa = data.join("ref_bad.fa");
    std::fs::write(&bad_fa, fasta(&bad)).unwrap();
    std::fs::write(outside.join("secret.cram"), b"CRAM\x03\x01").unwrap();

    let before = <sha2::Sha256 as sha2::Digest>::digest(std::fs::read(&cram).unwrap());
    // --- start the service (server mode, only `mydata` authorised) -------
    let cfg = AppConfig {
        mode: Mode::Server,
        data_dir: tmp.path().join("appdata"),
        public_dir: tmp.path().join("public"),
        engine_dirs: engine_dirs(),
        allowed_roots: vec![data.clone()],
        allow_private_downloads: false,
        platform_label: "test".into(),
        usage_optout_markers: vec![],
    };
    let app = App::start(cfg).await.unwrap();

    // Exercise the entire synthetic conversion in application offline mode.
    assert!(app.set_offline(true).await.unwrap().offline);
    assert!(genome_service::usage::set_enabled(&app, true).await.is_err());
    assert!(references::catalog(&app, true).await.is_err());
    assert!(references::catalog(&app, false).await.is_ok());
    assert!(genome_service::tools::install(&app, "seqkit").await.is_err());
    assert!(genome_service::downloads::add(
        &app,
        genome_service::downloads::AddRequest {
            uri: Some("https://example.invalid/test".into()),
            ..Default::default()
        }
    )
    .await
    .is_err());
    // path policy: outside the authorised roots is forbidden
    let e = files::register(&app, &outside.join("secret.cram").to_string_lossy(), true)
        .await
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::PathForbidden);

    // register (zero copy) — header read through samtools
    let f = files::register(&app, &cram.to_string_lossy(), true).await.unwrap();
    assert_eq!(f.format, genome_core::format::FileFormat::Cram);
    assert_eq!(f.declared_depth, Some(30.0), "declared from name only");
    assert_eq!(f.computed_depth, None, "never filled from the name");
    assert_eq!(f.header.as_ref().unwrap().sequences.len(), 2);

    // CRAM → BAM without a reference is refused up-front
    let e = jobs::create(
        &app,
        CreateJobRequest {
            kind: JobKind::CramToBam,
            file_id: Some(f.id.clone()),
            ..Default::default()
        },
    )
    .await
    .unwrap_err();
    assert_eq!(e.code, ErrorCode::ReferenceMissing);

    // import both references
    let (bad_ref, bad_job) = references::import(
        &app,
        ImportSource {
            path: bad_fa.clone(),
            name: Some("bad".into()),
            check_policy: true,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let (good_ref, good_job) = references::import(
        &app,
        ImportSource {
            path: good_fa.clone(),
            name: Some("good".into()),
            check_policy: true,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let bad_done = wait_job(&app, &bad_job.id).await;
    assert_eq!(bad_done.state, JobState::Completed, "{:?}", bad_done.error_message);
    let gj = wait_job(&app, &good_job.id).await;
    assert_eq!(gj.state, JobState::Completed, "{:?}", gj.error_message);
    assert_eq!(
        references::get(&app, &good_ref.id).await.unwrap().validation_status,
        ValidationStatus::Verified
    );

    // the mismatching reference must be rejected (fail closed)
    let e = jobs::create(
        &app,
        CreateJobRequest {
            kind: JobKind::CramToBam,
            file_id: Some(f.id.clone()),
            reference_id: Some(bad_ref.id.clone()),
            ..Default::default()
        },
    )
    .await
    .unwrap_err();
    assert_eq!(e.code, ErrorCode::ReferenceMismatch);
    let e = references::bind(&app, &f.id, Some(&bad_ref.id)).await.unwrap_err();
    assert_eq!(e.code, ErrorCode::ReferenceMismatch);

    // auto-match binds the exact reference
    let matches = references::auto_match(&app, &f.id).await.unwrap();
    assert_eq!(matches.len(), 2);
    assert_eq!(
        files::get(&app, &f.id).await.unwrap().reference_id.as_deref(),
        Some(good_ref.id.as_str())
    );

    // quickcheck
    let q = jobs::create(
        &app,
        CreateJobRequest {
            kind: JobKind::Quickcheck,
            file_id: Some(f.id.clone()),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let q = wait_job(&app, &q.id).await;
    assert_eq!(q.result.unwrap()["passed"], true);

    // CRAM → BAM (+ index), with client_request_id de-duplication
    let req = CreateJobRequest {
        kind: JobKind::CramToBam,
        file_id: Some(f.id.clone()),
        client_request_id: Some("click-1".into()),
        ..Default::default()
    };
    let j1 = jobs::create(&app, req.clone()).await.unwrap();
    let j2 = jobs::create(&app, req).await.unwrap();
    assert_eq!(j1.id, j2.id, "duplicate click must not create a second job");
    let done = wait_job(&app, &j1.id).await;
    assert_eq!(done.state, JobState::Completed, "{:?}", done.error_message);
    let bam = data.join("WGS_30x_sample.bam");
    assert!(bam.exists());
    assert!(data.join("WGS_30x_sample.bam.bai").exists());
    assert!(done.command_summary.unwrap().contains("samtools view"));
    assert_eq!(done.result.unwrap()["verified_records"], 1201);
    // Drop a complete BGZF data block and the EOF block. A decoder can
    // still exit successfully on this prefix and write a valid short file.
    let full = std::fs::read(&bam).unwrap();
    let mut starts = vec![];
    let mut pos = 0;
    while pos < full.len() {
        starts.push(pos);
        pos += 1 + u16::from_le_bytes([full[pos + 16], full[pos + 17]]) as usize;
    }
    assert_eq!(pos, full.len());
    assert!(starts.len() >= 4);
    let cut = data.join("cut.bam");
    let prefix = &full[..starts[starts.len() - 2]];
    std::fs::write(&cut, prefix).unwrap();
    let broken = files::register(&app, &cut.to_string_lossy(), true).await.unwrap();
    for (kind, name) in [
        (JobKind::BamToCram, "cut.cram"),
        (JobKind::BamToSam, "cut.sam"),
        (JobKind::ToFastq, "cut.fastq.gz"),
    ] {
        let task = jobs::create(
            &app,
            CreateJobRequest {
                kind,
                file_id: Some(broken.id.clone()),
                output_name: Some(name.into()),
                reference_id: Some(good_ref.id.clone()),
                quickcheck_after: Some(false),
                ..Default::default()
            },
        )
        .await
        .unwrap();
        let failed = wait_job(&app, &task.id).await;
        assert_eq!(failed.state, JobState::Failed, "{failed:?}");
        assert_eq!(failed.error_code.as_deref(), Some("CHECKSUM_FAILED"));
        assert!(!data.join(name).exists());
        assert!(!data.join("cut.cram.crai").exists());
        assert!(!data.join("cut_R1.fastq.gz").exists());
        assert_eq!(std::fs::read(&cut).unwrap(), prefix);
    }
    // no leftover temporary files, source untouched
    let leftovers: Vec<_> = std::fs::read_dir(&data)
        .unwrap()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().ends_with(".part"))
        .collect();
    assert!(leftovers.is_empty());
    assert!(cram.exists());

    // the output already exists now → refused (no overwrite)
    let e = jobs::create(
        &app,
        CreateJobRequest {
            kind: JobKind::CramToBam,
            file_id: Some(f.id.clone()),
            ..Default::default()
        },
    )
    .await
    .unwrap_err();
    assert_eq!(e.code, ErrorCode::OutputExists);

    // output was registered; flagstat + coverage on it
    let bam_rec = files::list(
        &app,
        genome_storage::files::FileQuery {
            search: Some("sample.bam".into()),
            page: 1,
            page_size: 10,
            ..Default::default()
        },
    )
    .await
    .unwrap()
    .items;
    let bam_rec = bam_rec
        .into_iter()
        .find(|x| x.display_name == "WGS_30x_sample.bam")
        .expect("output registered");
    // Exercise the non-checkpoint SAM paths and verify the job view does not
    // include the local file identity used by the worker.
    for (path, kind, name) in [
        (bam.clone(), JobKind::BamToSam, "roundtrip.sam"),
        (data.join("roundtrip.sam"), JobKind::SamToBam, "restored.bam"),
    ] {
        let original = files::register(&app, &path.to_string_lossy(), true).await.unwrap();
        let mut task = jobs::create(
            &app,
            CreateJobRequest {
                kind,
                file_id: Some(original.id),
                output_name: Some(name.into()),
                ..Default::default()
            },
        )
        .await
        .unwrap();
        jobs::public_job(&mut task);
        assert!(task.params.get("source_version").is_none());
        let done = wait_job(&app, &task.id).await;
        assert_eq!(done.state, JobState::Completed, "{:?}", done.error_message);
        assert_eq!(done.result.unwrap()["verified_records"], 1201);
    }
    // Simulate a failed publish, then resume and repair just one corrupted part.
    for (source, kind, name, index) in [
        (&f, JobKind::CramToBam, "segments.bam", "segments.bam.bai"),
        (&bam_rec, JobKind::BamToCram, "segments.cram", "segments.cram.crai"),
    ] {
        let blocker = data.join(index);
        if kind == JobKind::CramToBam {
            let cancel = jobs::create(
                &app,
                CreateJobRequest {
                    kind,
                    file_id: Some(source.id.clone()),
                    resumable: true,
                    output_name: Some("discard.bam".into()),
                    ..Default::default()
                },
            )
            .await
            .unwrap();
            let session = app
                .cfg
                .private_dir()
                .join(cancel.params["checkpoint_id"].as_str().unwrap());
            assert!(jobs::discard(&app, &cancel.id).await.is_err());
            for _ in 0..1000 {
                if session.join("0.sha256").exists() {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(3)).await;
            }
            jobs::cancel(&app, &cancel.id).await.unwrap();
            assert_eq!(wait_job(&app, &cancel.id).await.state, JobState::Cancelled);
            assert!(!data.join("discard.bam").exists());
            assert!(session.join("0.sha256").exists());
            jobs::discard(&app, &cancel.id).await.unwrap();
            assert!(!session.exists());
        }
        std::fs::write(&blocker, b"keep").unwrap();
        let job = jobs::create(
            &app,
            CreateJobRequest {
                kind,
                file_id: Some(source.id.clone()),
                reference_id: Some(good_ref.id.clone()),
                output_name: Some(name.into()),
                resumable: true,
                ..Default::default()
            },
        )
        .await
        .unwrap();
        let first = wait_job(&app, &job.id).await;
        assert_eq!(first.state, JobState::Failed);
        assert!(!data.join(name).exists());
        assert_eq!(std::fs::read(&blocker).unwrap(), b"keep");
        let root = app
            .cfg
            .private_dir()
            .join(first.params["checkpoint_id"].as_str().unwrap());
        assert!(
            root.join("1.sha256").is_file(),
            "{:?} {:?} {:?}",
            first.error_code,
            first.error_message,
            first.stage
        );
        let identity = std::fs::read(root.join("source.json")).unwrap();
        std::fs::write(root.join("source.json"), "changed").unwrap();
        let stale = jobs::retry(&app, &first.id).await.unwrap();
        assert_eq!(wait_job(&app, &stale.id).await.error_code.as_deref(), Some("CONFLICT"));
        std::fs::write(root.join("source.json"), identity).unwrap();
        std::fs::write(root.join("1.sha256"), "corrupt").unwrap();
        std::fs::remove_file(blocker).unwrap();
        let resumed = jobs::retry(&app, &first.id).await.unwrap();
        let done = wait_job(&app, &resumed.id).await;
        assert_eq!(done.state, JobState::Completed, "{:?}", done.error_message);
        let result = done.result.unwrap();
        assert_eq!(result["checkpoint"]["reused"], 1);
        assert_eq!(result["checkpoint"]["records"], 1201);
        assert!(data.join(index).exists());
        assert!(!root.exists());
    }
    // Neither route may write local directories or commands into the result.
    // A vendor header with a comment that is not UTF-8, and a path of its own.
    let mut bytes = b"@CO\tnote \xb2\xe2\xca\xd4\n".to_vec();
    let sam_text = std::fs::read_to_string(&sam).unwrap();
    let sam_text = sam_text.replacen("\tM5:", "\tUR:/vendor/ref.fa\tM5:", 1);
    let split = sam_text.find("@SQ").unwrap();
    bytes.splice(0..0, sam_text.as_bytes()[..split].iter().copied());
    bytes.extend_from_slice(&sam_text.as_bytes()[split..]);
    std::fs::write(&sam, bytes).unwrap();
    let vendor = data.join("vendor.bam");
    let out = genome_tools::run(
        vec![tools.sam_to_bam(&sam, &vendor, 1)],
        Default::default(),
        vec![],
        |_| {},
    )
    .await
    .unwrap();
    assert!(out.success(), "{:?}", out.stderr_tail);
    let vendor = files::register(&app, &vendor.to_string_lossy(), true).await.unwrap();
    let direct = jobs::create(
        &app,
        CreateJobRequest {
            kind: JobKind::BamToCram,
            file_id: Some(vendor.id.clone()),
            reference_id: Some(good_ref.id.clone()),
            output_name: Some("direct.cram".into()),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let direct = wait_job(&app, &direct.id).await;
    assert_eq!(direct.state, JobState::Completed, "{:?}", direct.error_message);
    for name in ["direct.cram", "segments.cram"] {
        let out = genome_tools::run(
            vec![tools.view_header(&data.join(name))],
            Default::default(),
            vec![],
            |_| {},
        )
        .await
        .unwrap();
        if name == "direct.cram" {
            let comment = b"note \xb2\xe2\xca\xd4\n";
            assert!(out.stdout.windows(comment.len()).any(|w| w == comment));
        }
        let text = out.stdout_text();
        assert!(!text.contains("UR:") && !text.contains("@PG"), "{name}: {text}");
        assert!(!text.contains(tmp.path().to_str().unwrap()), "{name}: {text}");
        assert!(md5s.iter().all(|m| text.contains(&format!("M5:{m}"))), "{name}: {text}");
    }
    assert!(
        !std::fs::read_dir(app.cfg.private_dir())
            .unwrap()
            .flatten()
            .any(|e| e.file_name().to_string_lossy().starts_with(".tmp")),
        "temporary headers are removed"
    );
    let cov = jobs::create(
        &app,
        CreateJobRequest {
            kind: JobKind::Coverage,
            file_id: Some(bam_rec.id.clone()),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let cov = wait_job(&app, &cov.id).await;
    assert_eq!(cov.state, JobState::Completed, "{:?}", cov.error_message);
    let depth = files::get(&app, &bam_rec.id).await.unwrap().computed_depth.unwrap();
    assert!(depth > 0.5 && depth < 5.0, "synthetic depth ~1.2x, got {depth}");

    // FASTQ extraction from CRAM
    let fq = jobs::create(
        &app,
        CreateJobRequest {
            kind: JobKind::ToFastq,
            file_id: Some(f.id.clone()),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let fq = wait_job(&app, &fq.id).await;
    assert_eq!(fq.state, JobState::Completed, "{:?}", fq.error_message);
    assert!(data.join("WGS_30x_sample_R1.fastq.gz").exists());
    assert!(data.join("WGS_30x_sample_R2.fastq.gz").exists());

    // SHA-256 exact
    let sh = jobs::create(
        &app,
        CreateJobRequest {
            kind: JobKind::Sha256,
            file_id: Some(f.id.clone()),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let sh = wait_job(&app, &sh.id).await;
    use sha2::Digest;
    let expect = hex::encode(sha2::Sha256::digest(std::fs::read(&cram).unwrap()));
    assert_eq!(sh.result.unwrap()["sha256"], expect);
    assert_eq!(hex::encode(before), expect);

    // cancel before start is honoured; removing the registration keeps the file
    files::remove(&app, &f.id).await.unwrap();
    assert!(cram.exists(), "removing a registration never deletes data");
    let refs_in_use = references::delete(&app, &good_ref.id).await;
    assert!(refs_in_use.is_ok() || refs_in_use.unwrap_err().code == ErrorCode::InUse);

    app.stop().await;
}

/// A "no" in an installer (marker file) turns the statistics off before
/// anything is sent; re-enabling in the app sticks until a newer "no".
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn installer_optout_marker() {
    use genome_service::config::USAGE_OPTOUT_FILE;
    use genome_service::usage;
    let tmp = tempfile::tempdir().unwrap();
    let marker = tmp.path().join("install").join(USAGE_OPTOUT_FILE);
    let cfg = AppConfig {
        mode: Mode::Server,
        data_dir: tmp.path().join("appdata"),
        public_dir: tmp.path().join("public"),
        engine_dirs: vec![],
        allowed_roots: vec![],
        allow_private_downloads: false,
        platform_label: "test".into(),
        usage_optout_markers: vec![marker.clone()],
    };
    let start = |cfg: AppConfig| async move { App::start(cfg).await.unwrap() };

    // An absent installation marker is not consent. Refresh and discovery
    // must leave the initial decision and network state untouched.
    let app = start(cfg.clone()).await;
    for status in [
        usage::status(&app).await.unwrap(),
        usage::refresh(&app).await.unwrap(),
        usage::discover(&app, true).await.unwrap(),
    ] {
        assert!(!status.decided);
        assert_eq!(status.enabled, Some(false));
        assert!(status.next_sign_at.is_none() && status.last_signed_at.is_none());
        assert!(status.counts.is_none() && status.rpc_node.is_none());
    }
    usage::set_enabled(&app, false).await.unwrap();
    app.stop().await;
    drop(app);
    let app = start(cfg.clone()).await;
    let declined = usage::status(&app).await.unwrap();
    assert!(declined.decided);
    assert_eq!(declined.enabled, Some(false));
    usage::set_enabled(&app, true).await.unwrap();
    app.stop().await;
    drop(app);

    // installer said "no"
    std::fs::create_dir_all(marker.parent().unwrap()).unwrap();
    std::fs::write(&marker, b"").unwrap();
    let app = start(cfg.clone()).await;
    assert_eq!(usage::status(&app).await.unwrap().enabled, Some(false));
    // the user turns it back on in the app: not overridden on the next start
    // (the check-in itself needs a completed wizard, so nothing is sent here)
    usage::set_enabled(&app, true).await.unwrap();
    app.stop().await;
    drop(app);
    let app = start(cfg.clone()).await;
    assert_eq!(usage::status(&app).await.unwrap().enabled, Some(true));
    app.stop().await;
    drop(app);

    // a later installation says "no" again (new marker)
    std::fs::remove_file(&marker).unwrap();
    tokio::time::sleep(Duration::from_millis(20)).await;
    std::fs::write(&marker, b"").unwrap();
    let app = start(cfg).await;
    assert_eq!(usage::status(&app).await.unwrap().enabled, Some(false));
    app.stop().await;
}

#[tokio::test]
async fn local_seqkit_stats() {
    use genome_service::tools;
    if genome_tools::engine::locate("seqkit", &engine_dirs()).is_none() {
        assert!(std::env::var_os("REQUIRE_SEQKIT").is_none(), "SeqKit required");
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let data = tmp.path().join("data");
    std::fs::create_dir(&data).unwrap();
    let cfg = AppConfig {
        mode: Mode::Server,
        data_dir: tmp.path().join("appdata"),
        public_dir: tmp.path().join("public"),
        engine_dirs: engine_dirs(),
        allowed_roots: vec![data.clone()],
        allow_private_downloads: false,
        platform_label: "test".into(),
        usage_optout_markers: vec![],
    };
    let app = App::start(cfg).await.unwrap();

    assert!(app.policy.check_existing(&app.cfg.managed_engines_dir()).is_err());
    app.set_offline(true).await.unwrap();
    let path = data.join("synthetic.fastq");
    let content = b"@synthetic\nACGTACGT\n+\nIIIIIIII\n";
    std::fs::write(&path, content).unwrap();
    let file = files::register(&app, &path.to_string_lossy(), false).await.unwrap();
    let job = tools::run(
        &app,
        "seqkit_stats",
        tools::RunToolRequest {
            file_id: file.id,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let j = wait_job(&app, &job.id).await;
    assert_eq!(j.state, JobState::Completed, "{:?}", j.error_message);
    let result = j.result.unwrap();
    assert_eq!(result["parsed"]["rows"][0]["num_seqs"].as_f64(), Some(1.0));
    assert!(!result.to_string().contains("synthetic.fastq"));
    assert_eq!(std::fs::read(path).unwrap(), content);
    assert_eq!(std::fs::read_dir(&data).unwrap().count(), 1);

    if genome_tools::engine::locate("fastp", &engine_dirs()).is_some() {
        let raw =
            b"@synthetic\nACGTACGTACGTACGTACGTACGTACGTACGTACGTACGT\n+\nIIIIIIIIIIIIIIIIIIIIIIIIIIIIIIIIIIIIIIII\n";
        let path = data.join("qc.fastq");
        std::fs::write(&path, raw).unwrap();
        let record = files::register(&app, &path.to_string_lossy(), false).await.unwrap();
        let run = || {
            tools::run(
                &app,
                "fastp_qc",
                tools::RunToolRequest {
                    file_id: record.id.clone(),
                    ..Default::default()
                },
            )
        };
        let first = run().await.unwrap();
        let j = wait_job(&app, &first.id).await;
        assert_eq!(j.state, JobState::Completed, "{:?}", j.error_message);
        let res = j.result.unwrap();
        let rid = res["report_ids"][0].as_str().unwrap();
        let (_, bytes) = genome_service::reports::read_content(&app, rid).await.unwrap();
        assert!(String::from_utf8_lossy(&bytes).contains("fastp"));
        assert_eq!(res["parsed"]["summary"]["before_filtering"]["total_reads"], 1);
        use genome_core::model::WorkflowState;
        use genome_service::workflows;
        let dir = data.join("chain");
        std::fs::create_dir(&dir).unwrap();
        let wf = workflows::start(
            &app,
            workflows::StartWorkflowRequest {
                template_id: "fastq_qc_stats".into(),
                file_id: record.id.clone(),
                output_dir: Some(dir.to_string_lossy().into_owned()),
                ..Default::default()
            },
        )
        .await
        .unwrap();
        let completed = tokio::time::timeout(Duration::from_secs(60), async {
            loop {
                let state = workflows::get(&app, &wf.id).await.unwrap();
                if !matches!(state.state, WorkflowState::Pending | WorkflowState::Running) {
                    break state;
                }
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        })
        .await
        .unwrap();
        assert_eq!(
            completed.state,
            WorkflowState::Completed,
            "{:?}",
            completed.error_message
        );
        assert_eq!(completed.steps.len(), 2);
        let last = jobs::get(&app, completed.steps[1].job_id.as_ref().unwrap())
            .await
            .unwrap();
        assert_eq!(last.input_file_id, completed.steps[0].output_file_id);
        let again = run().await.unwrap();
        assert_eq!(wait_job(&app, &again.id).await.state, JobState::Failed);
        assert_eq!(std::fs::read(path).unwrap(), raw);
        assert!(!std::fs::read_dir(&data).unwrap().any(|p| p
            .unwrap()
            .file_name()
            .to_string_lossy()
            .ends_with(".part")));
    } else {
        assert!(std::env::var_os("REQUIRE_FASTP").is_none());
    }
    app.shutdown.cancel();
}
