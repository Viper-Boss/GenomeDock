// SPDX-License-Identifier: AGPL-3.0-only
//! Offline space snapshots using disposable directories and a local registry.
use axum::body::{to_bytes, Body};
use axum::http::{header, Request, StatusCode};
use genome_api::{auth::AuthMode, router, ApiState};
use genome_core::{format::FileFormat, paths::canonical};
use genome_service::{
    config::{AppConfig, Mode},
    settings::{StorageSettings, KEY_STORAGE},
    App,
};
use genome_storage::{files, jobs, references};
use serde_json::{json, Value};
use std::{fs, path::Path};
use tower::ServiceExt;

async fn query(router: &axum::Router, body: Value, status: StatusCode) -> Value {
    let mut request = Request::post("/api/v1/archive/space")
        .header("X-GenomeDock", "1")
        .header(header::CONTENT_TYPE, "application/json");
    if status != StatusCode::UNAUTHORIZED {
        request = request.header(header::AUTHORIZATION, "Bearer synthetic");
    }
    let response = router
        .clone()
        .oneshot(request.body(Body::from(body.to_string())).unwrap())
        .await
        .unwrap();
    assert_eq!(response.headers()[header::CACHE_CONTROL], "private, no-store");
    let code = response.status();
    let bytes = to_bytes(response.into_body(), 8192).await.unwrap();
    let value: Value = serde_json::from_slice(&bytes).unwrap();
    assert!(!value.to_string().contains("sensitive"));
    assert!(value["detail"].is_null());
    assert_eq!(code, status, "{value}");
    value
}

fn register(app: &App, path: &Path, format: FileFormat, bytes: u64) -> String {
    let record = files::NewFile {
        display_name: "sensitive".into(),
        canonical_path: path.to_str().unwrap().to_owned(),
        format,
        format_version: None,
        bgzf: false,
        gvcf: false,
        extension_mismatch: false,
        byte_size: bytes,
        mtime: None,
        header: None,
        build_guess: None,
        declared_depth: None,
        declared_depth_source: None,
        index_path: None,
    };
    app.db.with(|db| files::insert(db, &record)).unwrap().id
}

#[tokio::test]
async fn authenticated_directory_only_space_snapshot() {
    let temp = tempfile::tempdir().unwrap();
    let root = canonical(temp.path()).unwrap();
    let allowed = root.join("sensitive 目录");
    let other = allowed.join("sensitive 出力");
    let outside = root.join("sensitive outside");
    fs::create_dir_all(&other).unwrap();
    fs::create_dir_all(&outside).unwrap();
    let cfg = AppConfig {
        mode: Mode::Server,
        data_dir: root.join("db"),
        public_dir: root.join("public"),
        engine_dirs: vec![],
        allowed_roots: vec![allowed.clone()],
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
    let api = router(ApiState {
        app: app.clone(),
        auth: AuthMode::Token("synthetic".into()),
        limiter: Default::default(),
    });
    // Deliberately omit the FASTQ files. This API only estimates from registration,
    // while actual submission checks file existence, format and source changes.
    let first = register(&app, &allowed.join("sensitive.fq"), FileFormat::Fastq, 51);
    let second = register(&app, &allowed.join("sensitive.fq.gz"), FileFormat::FastqGz, 150);
    let outside_id = register(&app, &outside.join("sensitive.fq"), FileFormat::Fastq, 15);
    let invalid = register(&app, &allowed.join("sensitive.bam"), FileFormat::Bam, 99);
    let zip = json!({"kind":"reads_zip","file_id":first});
    let request = json!({"items":[zip]});
    query(&api, request.clone(), StatusCode::UNAUTHORIZED).await;
    query(
        &api,
        json!({"items":[zip],"sensitive":true}),
        StatusCode::UNPROCESSABLE_ENTITY,
    )
    .await;
    query(
        &api,
        json!({"items":[{"kind":"reads_zip","file_id":first,"path":"sensitive"}]}),
        StatusCode::UNPROCESSABLE_ENTITY,
    )
    .await;
    query(
        &api,
        json!({"items":[{"kind":"reads_zip","file_id":first,"output_dir":"sensitive".repeat(8192)}]}),
        StatusCode::PAYLOAD_TOO_LARGE,
    )
    .await;
    query(
        &api,
        json!({"items":[{"kind":"reads_zip","file_id":"sensitive-unknown"}]}),
        StatusCode::NOT_FOUND,
    )
    .await;
    for item in [
        json!({"kind":"reads_zip","file_id":outside_id,"output_dir":other}),
        json!({"kind":"reads_zip","file_id":first,"output_dir":outside}),
        json!({"kind":"reads_zip","file_id":first,"output_dir":outside.join("missing")}),
        json!({"kind":"reads_zip","file_id":first,"output_dir":allowed.join("..").join("missing")}),
        json!({"kind":"instrument_zip","estimated_output_bytes":42,"output_dir":outside}),
        json!({"kind":"reads_zip","file_id":first,"output_dir":app.cfg.private_dir()}),
        json!({"kind":"reads_zip","file_id":first,"output_dir":"//sensitive.invalid/share"}),
    ] {
        let response = query(&api, json!({"items":[item]}), StatusCode::FORBIDDEN).await;
        assert_eq!(response["code"], "PATH_FORBIDDEN");
    }
    let response = query(
        &api,
        json!({"items":[{"kind":"reads_zip","file_id":invalid}]}),
        StatusCode::UNPROCESSABLE_ENTITY,
    )
    .await;
    assert_eq!(response["code"], "FORMAT_UNSUPPORTED");
    let response = query(&api, request.clone(), StatusCode::OK).await;
    let reserve = 5u64 << 30;
    assert_eq!(response["low_water_bytes"], reserve);
    let groups = response["groups"].as_array().unwrap();
    assert_eq!(groups.len(), 1);
    let available = groups[0]["available_bytes"].as_u64().unwrap();
    assert_eq!(
        groups[0]["shortfall_bytes"],
        (reserve + (16 << 20) + 53).saturating_sub(available)
    );
    assert_eq!(groups[0]["needed_bytes"], (16 << 20) + 53);
    app.put_setting(
        KEY_STORAGE,
        StorageSettings {
            output_dir: outside.to_str().unwrap().to_owned(),
            low_water_bytes: 500,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    query(&api, request, StatusCode::FORBIDDEN).await;
    let together = query(
        &api,
        json!({"items":[
            {"kind":"reads_zip","file_id":first,"output_dir":allowed},
            {"kind":"reads_zip","file_id":second,"output_dir":other}
        ]}),
        StatusCode::OK,
    )
    .await;
    let needed = 2 * (16u64 << 20) + 53 + 153;
    let free = together["groups"][0]["available_bytes"].as_u64().unwrap();
    assert_eq!(
        together,
        json!({"low_water_bytes":500,"groups":[{
            "rows":[0,1],"available_bytes":free,"needed_bytes":needed,
            "shortfall_bytes":(needed+500).saturating_sub(free),"grouped":true
        }]})
    );
    let instrument = query(
        &api,
        json!({"items":[{"kind":"instrument_zip","estimated_output_bytes":1200000000,"output_dir":other}]}),
        StatusCode::OK,
    )
    .await;
    assert_eq!(instrument["groups"][0]["needed_bytes"], 1200000000);

    // Recreate a compact .fa.gz registration whose verified, decoded FASTA is larger.
    let path = allowed.join("sensitive.fa");
    let fasta = format!(">synthetic\n{}\n", "ACGT".repeat(500));
    fs::write(&path, &fasta).unwrap();
    let reference = app
        .db
        .with(|db| {
            references::insert(
                db,
                &references::NewReference {
                    name: "sensitive".into(),
                    fasta_path: path.to_str().unwrap().to_owned(),
                    total_bytes: 55,
                    ..Default::default()
                },
            )
        })
        .unwrap();
    let cram = json!({"items":[{"kind":"reads_cram","file_id":first,"second_file_id":second,"output_dir":other,"reference_id":reference.id}]});
    let pending = query(&api, cram.clone(), StatusCode::UNPROCESSABLE_ENTITY).await;
    assert_eq!(pending["code"], "REFERENCE_MISMATCH");
    let contigs = genome_core::fasta::digest_fasta(fasta.as_bytes(), |_| true).unwrap();
    app.db
        .with(|c| references::store_contigs(c, &reference.id, &contigs, None, reference.total_bytes))
        .unwrap();
    let summary = query(&api, cram.clone(), StatusCode::OK).await;
    assert_eq!(
        summary["groups"][0]["needed_bytes"],
        (128 << 20) + 51 * 4 + 150 * 16 + fasta.len()
    );
    assert_eq!(fs::read_to_string(&path).unwrap(), fasta);
    fs::remove_file(path).unwrap();
    query(&api, cram, StatusCode::NOT_FOUND).await;
    let with_ref = query(
        &api,
        json!({"items":[{"kind":"reads_zip","file_id":first,"reference_id":reference.id,"output_dir":other}]}),
        StatusCode::OK,
    )
    .await;
    assert_eq!(with_ref["groups"][0]["needed_bytes"], (16 << 20) + 53);
    assert_eq!(app.db.with(|db| jobs::list(db, "all", 1, 10)).unwrap().1, 0);
    assert_eq!(fs::read_dir(&other).unwrap().count(), 0);
    assert_eq!(fs::read_dir(&allowed).unwrap().count(), 1);
    app.stop().await;
}
