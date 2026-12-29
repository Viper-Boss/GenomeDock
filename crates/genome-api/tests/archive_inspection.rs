// SPDX-License-Identifier: AGPL-3.0-only
//! Offline HTTP regression for reviewing interrupted archive outputs.
use axum::body::{to_bytes, Body};
use axum::http::{header, Request, StatusCode};
use genome_api::{auth::AuthMode, router, ApiState};
use genome_core::model::{JobKind, JobState, ProgressKind};
use genome_service::{
    config::{AppConfig, Mode},
    App,
};
use genome_storage::jobs::{self, NewJob};
use serde_json::{json, Value};
use std::{fs, path::Path};
use tower::ServiceExt;

fn record(app: &App, path: &Path, kind: JobKind, state: JobState) -> String {
    app.db
        .with(|c| {
            let (job, _) = jobs::insert(
                c,
                &NewJob {
                    kind,
                    title: "synthetic".into(),
                    input_file_id: None,
                    input_path: None,
                    output_path: Some(path.to_str().unwrap().into()),
                    params: json!({}),
                    progress_kind: ProgressKind::Unsupported,
                    client_request_id: None,
                },
            )?;
            if state == JobState::Cancelled {
                jobs::transition(c, &job.id, JobState::CancelRequested, "cancel", None)?;
            } else if state == JobState::Completed {
                jobs::transition(c, &job.id, JobState::Queued, "queued", None)?;
                jobs::transition(c, &job.id, JobState::Running, "running", None)?;
            }
            jobs::transition(c, &job.id, state, "test", None)?;
            Ok(job.id)
        })
        .unwrap()
}

async fn inspect(r: &axum::Router, id: &str, status: StatusCode) -> Value {
    let mut req = Request::post(format!("/api/v1/jobs/{id}/archive-inspection"))
        .header("X-GenomeDock", "1")
        .header(header::CONTENT_TYPE, "application/json");
    if status != StatusCode::UNAUTHORIZED {
        req = req.header(header::AUTHORIZATION, "Bearer synthetic");
    }
    let res = r.clone().oneshot(req.body(Body::from("{}")).unwrap()).await.unwrap();
    assert_eq!(res.headers()[header::CACHE_CONTROL], "private, no-store");
    let code = res.status();
    let body = to_bytes(res.into_body(), 8192).await.unwrap();
    let value: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(code, status, "{value}");
    if !code.is_success() {
        assert!(value["detail"].is_null());
        assert!(!value.to_string().contains("sensitive"));
    }
    value
}

#[tokio::test]
async fn only_registered_targets_and_no_ownership_claim() {
    let temp = tempfile::tempdir().unwrap();
    let root = genome_core::paths::canonical(temp.path()).unwrap();
    let allowed = root.join("sensitive 输出");
    fs::create_dir(&allowed).unwrap();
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
    let r = router(ApiState {
        app: app.clone(),
        auth: AuthMode::Token("synthetic".into()),
        limiter: Default::default(),
    });
    let unrelated = allowed.join(".reads-part-keep");
    fs::create_dir(&unrelated).unwrap();
    fs::write(unrelated.join("result.zip"), "unrelated").unwrap();
    let target = allowed.join("demo.zip");
    let id = record(&app, &target, JobKind::ReadsZip, JobState::Interrupted);
    let initial = genome_service::jobs::get(&app, &id).await.unwrap();
    inspect(&r, &id, StatusCode::UNAUTHORIZED).await;
    let missing = inspect(&r, &id, StatusCode::OK).await;
    assert_eq!(
        missing,
        json!({"directory":allowed,"output_name":"demo.zip","output_status":"absent","index_status":null})
    );
    fs::write(&target, "unverified").unwrap();
    let status = inspect(&r, &id, StatusCode::OK).await;
    assert_eq!(status["output_status"], "present");
    assert_eq!(fs::read(&target).unwrap(), b"unverified");
    assert_eq!(fs::read(unrelated.join("result.zip")).unwrap(), b"unrelated");
    let unchanged = genome_service::jobs::get(&app, &id).await.unwrap();
    assert_eq!(json!(initial), json!(unchanged));

    let cram = allowed.join("a.cram");
    let index = cram.with_extension("cram.crai");
    fs::write(&index, "orphan").unwrap();
    let id = record(&app, &cram, JobKind::ReadsCram, JobState::Cancelled);
    let index_only = inspect(&r, &id, StatusCode::OK).await;
    assert_eq!(
        index_only,
        json!({"directory":allowed,"output_name":"a.cram","output_status":"absent","index_status":"present"})
    );
    fs::create_dir(&cram).unwrap();
    assert_eq!(inspect(&r, &id, StatusCode::OK).await["output_status"], "unknown");
    assert!(cram.is_dir());
    assert_eq!(fs::read(&index).unwrap(), b"orphan");

    let id = record(&app, &target, JobKind::InstrumentZip, JobState::Failed);
    assert_eq!(inspect(&r, &id, StatusCode::OK).await["output_status"], "present");
    let outside = root.join("sensitive.zip");
    fs::write(&outside, "private").unwrap();
    for path in [
        outside.clone(),
        allowed.join("missing").join("sensitive.zip"),
        allowed.join("bad.txt"),
    ] {
        let bad = record(&app, &path, JobKind::ReadsZip, JobState::Failed);
        inspect(&r, &bad, StatusCode::FORBIDDEN).await;
    }
    for (kind, state) in [
        (JobKind::PackVerify, JobState::Failed),
        (JobKind::ReadsZip, JobState::Completed),
    ] {
        let bad = record(&app, &target, kind, state);
        inspect(&r, &bad, StatusCode::CONFLICT).await;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;
        let link = allowed.join("pointer.zip");
        symlink(&outside, &link).unwrap();
        let bad = record(&app, &link, JobKind::ReadsZip, JobState::Failed);
        assert_eq!(inspect(&r, &bad, StatusCode::OK).await["output_status"], "unknown");
        let alias = allowed.join("different");
        symlink(&allowed, &alias).unwrap();
        let bad = record(&app, &alias.join("demo.zip"), JobKind::ReadsZip, JobState::Failed);
        inspect(&r, &bad, StatusCode::FORBIDDEN).await;
    }
    fs::rename(&allowed, root.join("renamed")).unwrap();
    inspect(&r, &id, StatusCode::FORBIDDEN).await;
    app.stop().await;
}
