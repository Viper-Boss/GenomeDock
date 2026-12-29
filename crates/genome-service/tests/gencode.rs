// SPDX-License-Identifier: AGPL-3.0-only
//! Test-only reference dictionary. No sequence files or personal data.
use genome_core::{
    fasta::ContigDigest,
    model::{JobKind, JobState},
    ErrorCode,
};
use genome_service::{
    config::{AppConfig, Mode},
    genes,
    jobs::{self, CreateJobRequest},
    App,
};
use genome_storage::references::{self, NewReference};

#[tokio::test]
async fn gencode_offline_and_curated_release() {
    let tmp = tempfile::tempdir().unwrap();
    let app = App::start(AppConfig {
        mode: Mode::Server,
        data_dir: tmp.path().join("private"),
        public_dir: tmp.path().join("public"),
        engine_dirs: vec![],
        allowed_roots: vec![],
        allow_private_downloads: false,
        platform_label: "test".into(),
        usage_optout_markers: vec![],
    })
    .await
    .unwrap();
    app.set_offline(true).await.unwrap();
    let id = app
        .db
        .call(|c| {
            let r = references::insert(
                c,
                &NewReference {
                    name: "dictionary-fixture".into(),
                    release_id: None,
                    source_uri: None,
                    fasta_path: "dictionary-only".into(),
                    total_bytes: 0,
                    license_url: None,
                    downloaded_at: None,
                    manifest: None,
                },
            )?;
            let rows: Vec<_> = include_str!("../../genome-core/src/assembly19.tsv")
                .lines()
                .skip(1)
                .take(25)
                .map(|line| {
                    let mut col = line.split('\t');
                    ContigDigest {
                        name: col.next().unwrap().into(),
                        length: col.next().unwrap().parse().unwrap(),
                        md5: col.next().unwrap().into(),
                    }
                })
                .collect();
            references::store_contigs(c, &r.id, &rows, None, r.total_bytes)?;
            Ok(r.id)
        })
        .await
        .unwrap();
    let req = || CreateJobRequest {
        kind: JobKind::GencodeUpdate,
        reference_id: Some(id.clone()),
        ..Default::default()
    };
    let offer = genes::gencode::offer(&app, &id).await.unwrap();
    assert_eq!(offer["release"], "GENCODE v19");
    assert_eq!(jobs::create(&app, req()).await.unwrap_err().code, ErrorCode::Forbidden);
    if std::env::var("GD_TEST_GENCODE_NETWORK").as_deref() == Ok("1") {
        app.set_offline(false).await.unwrap();
        // Cancel a real request in the download stage and verify that no index survives.
        let running = jobs::create(&app, req()).await.unwrap();
        tokio::time::timeout(std::time::Duration::from_secs(60), async {
            loop {
                let job = jobs::get(&app, &running.id).await.unwrap();
                assert!(!job.state.is_terminal());
                if job.stage.as_deref() == Some("GENCODE · HTTPS") {
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_millis(50)).await;
            }
            jobs::cancel(&app, &running.id).await.unwrap();
            loop {
                let job = jobs::get(&app, &running.id).await.unwrap();
                if job.state.is_terminal() {
                    assert_eq!(job.state, JobState::Cancelled);
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_millis(100)).await;
            }
        })
        .await
        .unwrap();
        assert!(genes::list(&app).await.unwrap().is_empty());
        assert!(!std::fs::read_dir(app.cfg.private_dir()).unwrap().any(|f| f
            .unwrap()
            .file_name()
            .to_string_lossy()
            .ends_with(".gtf.gz.part")));
        for pass in 0..2 {
            let job = jobs::create(&app, req()).await.unwrap();
            let done = tokio::time::timeout(std::time::Duration::from_secs(600), async {
                loop {
                    let j = jobs::get(&app, &job.id).await.unwrap();
                    if j.state.is_terminal() {
                        break j;
                    }
                    tokio::time::sleep(std::time::Duration::from_millis(500)).await;
                }
            })
            .await
            .unwrap();
            assert_eq!(done.state, JobState::Completed, "{:?}", done.error_code);
            let result = done.result.unwrap();
            assert_eq!(result["sha256"], offer["sha256"]);
            assert_eq!(result["genes"], 57820);
            assert_eq!(result["unchanged"].as_bool().unwrap_or(false), pass == 1);
        }
        assert_eq!(genes::list(&app).await.unwrap().len(), 1);
    }
    app.stop().await;
}
