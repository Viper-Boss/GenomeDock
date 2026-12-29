// SPDX-License-Identifier: AGPL-3.0-only
//! Synthetic registrations and job records only. No engines or remote sources.
use axum::body::{to_bytes, Body};
use axum::http::{header, Request, StatusCode};
use genome_api::{auth::AuthMode, router, ApiState};
use genome_core::model::{JobKind, JobState, ProgressKind};
use genome_service::{
    config::{AppConfig, Mode},
    files, App,
};
use genome_storage::jobs::{self, NewJob};
use serde_json::{json, Value};
use std::fs;
use tower::ServiceExt;

const PRIVATE: &str = "private-synthetic";
const DIGEST: &str = "1234567890abcdef1234567890abcdef1234567890abcdef1234567890abcdef";

fn record(app: &App, kind: JobKind, input: &str, params: Value, result: Value, state: JobState) -> String {
    app.db
        .with(|c| {
            let (job, _) = jobs::insert(
                c,
                &NewJob {
                    kind,
                    title: PRIVATE.into(),
                    input_file_id: Some(input.into()),
                    input_path: Some(PRIVATE.into()),
                    output_path: Some(PRIVATE.into()),
                    params,
                    progress_kind: ProgressKind::Unsupported,
                    client_request_id: None,
                },
            )?;
            jobs::set_command(c, &job.id, PRIVATE, &json!({"samtools":{"version":PRIVATE}}))?;
            jobs::set_result(c, &job.id, &result)?;
            jobs::transition(c, &job.id, JobState::Queued, "queued", None)?;
            jobs::transition(c, &job.id, JobState::Running, "running", None)?;
            if state == JobState::Failed {
                jobs::set_error(c, &job.id, "CONFLICT", PRIVATE)?;
            }
            jobs::transition(c, &job.id, state, PRIVATE, None)?;
            Ok(job.id)
        })
        .unwrap()
}

async fn query(router: &axum::Router, id: &str, query: &str, status: StatusCode) -> Value {
    let mut req = Request::get(format!("/api/v1/files/{id}/jobs{query}"));
    if status != StatusCode::UNAUTHORIZED {
        req = req.header(header::AUTHORIZATION, "Bearer test-only");
    }
    let res = router.clone().oneshot(req.body(Body::empty()).unwrap()).await.unwrap();
    assert_eq!(res.headers()[header::CACHE_CONTROL], "private, no-store");
    let code = res.status();
    let body = to_bytes(res.into_body(), 8192).await.unwrap();
    let text = String::from_utf8(body.to_vec()).unwrap();
    assert!(!text.contains(PRIVATE) && !text.contains(DIGEST));
    assert_eq!(code, status, "{text}");
    serde_json::from_str(&text).unwrap()
}

#[tokio::test]
async fn file_job_history_is_exact_bounded_and_read_only() {
    let temp = tempfile::tempdir().unwrap();
    let root = genome_core::paths::canonical(temp.path()).unwrap();
    let allowed = root.join("allowed");
    let dir = allowed.join("copy");
    fs::create_dir_all(&dir).unwrap();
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
        auth: AuthMode::Token("test-only".into()),
        limiter: Default::default(),
    });
    let a = allowed.join("private-synthetic.fastq");
    let b = dir.join("private-synthetic.fastq");
    let outside = root.join("private-synthetic.fastq");
    let original = b"@private-synthetic\nACGT\n+\nIIII\n";
    for f in [&a, &b, &outside] {
        fs::write(f, original).unwrap();
    }
    let id = files::register(&app, a.to_str().unwrap(), true).await.unwrap().id;
    let other = files::register(&app, b.to_str().unwrap(), true).await.unwrap().id;
    let denied = files::register(&app, outside.to_str().unwrap(), false)
        .await
        .unwrap()
        .id;
    query(&api, &id, "", StatusCode::UNAUTHORIZED).await;
    query(&api, &denied, "", StatusCode::FORBIDDEN).await;
    query(&api, PRIVATE, "", StatusCode::NOT_FOUND).await;
    for bad in [
        "?page=0",
        "?role=private-synthetic",
        "?page=private-synthetic",
        "?extra=yes",
    ] {
        query(&api, &id, bad, StatusCode::UNPROCESSABLE_ENTITY).await;
    }
    let ok = StatusCode::OK;
    let empty = query(&api, &id, "", ok).await;
    assert_eq!(empty, json!({"items":[],"total":0,"page":1,"page_size":6}));

    use JobKind::*;
    use JobState::{Completed, Failed};
    let first = record(&app, Sha256, &id, json!({}), json!({"sha256":DIGEST}), Completed);
    for _ in 0..21 {
        // Never link by name, path, user parameters, result snippets or an
        // unrecognised secondary-input field, even when IDs happen to match.
        record(
            &app,
            Sha256,
            &other,
            json!({"second_file_id":id,"request":{"file_id":id}}),
            json!({"output_file_id":id,"sha256":DIGEST}),
            Completed,
        );
    }
    assert_eq!(query(&api, &id, "", ok).await["items"][0]["id"], first);
    record(&app, ReadsZip, &other, json!({"second_file_id":id}), json!({}), Failed);
    record(
        &app,
        Quickcheck,
        &id,
        json!({}),
        json!({"passed":false,"exit_code":1}),
        Completed,
    );
    record(
        &app,
        Quickcheck,
        &id,
        json!({}),
        json!({"passed":true,"exit_code":1}),
        Completed,
    );
    record(&app, ToolRun, &id, json!({"tool_id":PRIVATE}), json!({}), Completed);
    record(&app, ReadsCram, &other, json!({}), json!({"output_file_id":id}), Failed);
    record(&app, VcfFilter, &other, json!({}), json!({"file_id":id}), Completed);
    record(
        &app,
        VcfLiftover,
        &other,
        json!({}),
        json!({"rejected_file_id":id}),
        Completed,
    );
    let plugin = record(
        &app,
        ToolRun,
        &other,
        json!({"tool_id":"fastp_qc"}),
        json!({"output_file_id":PRIVATE,"output_file_ids":[PRIVATE,id,id]}),
        Completed,
    );
    // Tie all timestamps to exercise deterministic pagination.
    app.db
        .with(|c| {
            c.execute("UPDATE jobs SET created_at='2026-01-01T00:00:00.000Z'", [])
                .unwrap();
            Ok(())
        })
        .unwrap();
    let all = query(&api, &id, "", ok).await;
    assert_eq!(all["total"], 8);
    assert_eq!(all["items"].as_array().unwrap().len(), 6);
    assert_eq!(all["items"][0]["id"], plugin);
    let older = query(&api, &id, "?role=all&page=2", ok).await;
    assert_eq!(older["items"][0]["role"], "second");
    assert_eq!(older["items"][0]["state"], "failed");
    assert_eq!(older["items"][1]["id"], first);
    assert_eq!(older["items"].as_array().unwrap().len(), 2);
    let past_end = query(&api, &id, "?page=4294967295", ok).await;
    assert_eq!(past_end["items"], json!([]));
    assert_eq!(past_end["total"], 8);
    let sources = query(&api, &id, "?role=output", ok).await;
    assert_eq!(sources["total"], 3);
    assert_eq!(sources["items"][0]["plugin"], "fastp");
    assert_eq!(sources["items"][1]["role"], "rejected");
    assert_eq!(sources["items"][2]["kind"], "vcf_filter");
    let inputs = query(&api, &id, "?role=input", ok).await;
    assert_eq!(inputs["total"], 5);
    assert!(inputs["items"][0]["plugin"].is_null());
    assert!(inputs["items"][1]["quickcheck_passed"].is_null());
    assert_eq!(inputs["items"][2]["quickcheck_passed"], false);
    assert_eq!(inputs["items"][4]["role"], "input");
    assert!(!all.to_string().contains(&other));

    // Offline sources still have a history, but a new registration of the
    // same file never inherits old links.
    assert_eq!(fs::read(&a).unwrap(), original);
    assert_eq!(fs::read(&b).unwrap(), original);
    fs::rename(&a, allowed.join("offline")).unwrap();
    assert_eq!(query(&api, &id, "", ok).await, all);
    files::remove(&app, &id).await.unwrap();
    query(&api, &id, "", StatusCode::NOT_FOUND).await;
    fs::rename(allowed.join("offline"), &a).unwrap();
    let fresh = files::register(&app, a.to_str().unwrap(), true).await.unwrap().id;
    assert_ne!(fresh, id);
    assert_eq!(query(&api, &fresh, "", ok).await["total"], 0);
    app.stop().await;
}
