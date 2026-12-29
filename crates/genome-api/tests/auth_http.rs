// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Viper-Boss and GenomeDock contributors

//! HTTP-level checks of authentication and CSRF protection (server mode).

use axum::body::{to_bytes, Body};
use axum::extract::connect_info::MockConnectInfo;
use axum::http::{header, Request, StatusCode};
use genome_api::auth::AuthMode;
use genome_api::{router, ApiState};
use genome_service::config::{AppConfig, Mode};
use genome_service::App;
use serde_json::{json, Value};
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;
use tower::ServiceExt;

async fn app() -> (axum::Router, tempfile::TempDir, Arc<App>) {
    test_app(false).await
}

async fn test_app(offline: bool) -> (axum::Router, tempfile::TempDir, Arc<App>) {
    let tmp = tempfile::tempdir().unwrap();
    let cfg = AppConfig {
        mode: Mode::Server,
        data_dir: tmp.path().join("data"),
        public_dir: tmp.path().join("public"),
        engine_dirs: vec![],
        allowed_roots: vec![],
        allow_private_downloads: false,
        platform_label: "test".into(),
        usage_optout_markers: vec![],
    };
    if offline {
        cfg.ensure_dirs().unwrap();
        genome_storage::Db::open(&cfg.db_path())
            .unwrap()
            .with(|db| genome_storage::settings::set(db, "offline", &true))
            .unwrap();
    }
    let a = App::start(cfg).await.unwrap();
    let r = router(ApiState {
        app: a.clone(),
        auth: AuthMode::Session(Arc::new(
            genome_api::auth::ServerPolicy::new(&a.cfg.data_dir, true, false, None).unwrap(),
        )),
        limiter: Default::default(),
    })
    .layer(MockConnectInfo(SocketAddr::from(([10, 0, 0, 9], 5555))));
    (r, tmp, a)
}

fn setup_body(tmp: &tempfile::TempDir) -> Body {
    let code = std::fs::read_to_string(tmp.path().join("data/.service/setup-code")).unwrap();
    Body::from(json!({"username":"admin","password":"correct-horse","setup_code":code.trim()}).to_string())
}

fn post(path: &str) -> axum::http::request::Builder {
    Request::post(path)
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::HOST, "nas:17878")
}

async fn send(r: &axum::Router, req: Request<Body>) -> (StatusCode, String, Option<String>) {
    let res = r.clone().oneshot(req).await.unwrap();
    let status = res.status();
    let cookie = res
        .headers()
        .get(header::SET_COOKIE)
        .map(|v| v.to_str().unwrap().to_string());
    let body = String::from_utf8(to_bytes(res.into_body(), 1 << 20).await.unwrap().to_vec()).unwrap();
    (status, body, cookie)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn auth_and_csrf() {
    let (r, _tmp, _) = app().await;
    let creds = r#"{"username":"admin","password":"correct-horse"}"#;

    // health is public
    let (s, b, _) = send(&r, Request::get("/health").body(Body::empty()).unwrap()).await;
    assert_eq!(s, StatusCode::OK);
    assert!(b.contains("\"status\":\"ok\""));

    // protected endpoints need a session
    let (s, _, _) = send(&r, Request::get("/api/v1/dashboard").body(Body::empty()).unwrap()).await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);

    // mutating requests need the CSRF header
    let (s, b, _) = send(&r, post("/api/v1/auth/setup").body(setup_body(&_tmp)).unwrap()).await;
    assert_eq!(s, StatusCode::FORBIDDEN, "{b}");

    // ...and a same-origin Origin when present
    let req = post("/api/v1/auth/setup")
        .header("x-genomedock", "1")
        .header(header::ORIGIN, "http://evil.example")
        .body(setup_body(&_tmp))
        .unwrap();
    assert_eq!(send(&r, req).await.0, StatusCode::FORBIDDEN);

    for payload in [
        creds,
        r#"{"username":"admin","password":"correct-horse","setup_code":"wrong"}"#,
    ] {
        let req = post("/api/v1/auth/setup")
            .header("x-genomedock", "1")
            .body(Body::from(payload))
            .unwrap();
        let (status, _, cookie) = send(&r, req).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert!(cookie.is_none());
    }
    let res = r
        .clone()
        .oneshot(Request::get("/").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert!(res.headers()[header::CONTENT_SECURITY_POLICY]
        .to_str()
        .unwrap()
        .contains("script-src 'self'"));

    // first-run setup creates the admin and a session cookie
    let req = post("/api/v1/auth/setup")
        .header("x-genomedock", "1")
        .header(header::ORIGIN, "http://nas:17878")
        .body(setup_body(&_tmp))
        .unwrap();
    let (s, b, cookie) = send(&r, req).await;
    assert_eq!(s, StatusCode::OK, "{b}");
    let cookie = cookie.expect("session cookie");
    assert!(!_tmp.path().join("data/.service/setup-code").exists());
    assert!(cookie.contains("HttpOnly") && cookie.contains("SameSite=Strict"));
    let session = cookie.split(';').next().unwrap().to_string();

    // setup cannot be repeated
    let req = post("/api/v1/auth/setup")
        .header("x-genomedock", "1")
        .body(Body::from(creds))
        .unwrap();
    assert_eq!(send(&r, req).await.0, StatusCode::CONFLICT);

    // A mistyped current password must not look like session expiry to
    // the web client. The protected request below also checks the cookie.
    let req = post("/api/v1/account/password")
        .header("x-genomedock", "1")
        .header(header::COOKIE, &session)
        .body(Body::from(
            r#"{"old_password":"mistyped","new_password":"not applied"}"#,
        ))
        .unwrap();
    assert_eq!(send(&r, req).await.0, StatusCode::FORBIDDEN);

    // the session works
    let req = Request::get("/api/v1/dashboard")
        .header(header::COOKIE, &session)
        .body(Body::empty())
        .unwrap();
    let (s, b, _) = send(&r, req).await;
    assert_eq!(s, StatusCode::OK, "{b}");
    assert!(b.contains("\"file_count\":0"));

    // Searches and folder listing have fixed private URLs, and are still
    // guarded by the same session, CSRF and path policy as the rest of the API.
    for (path, body) in [
        (
            "/api/v1/files/search",
            r#"{"search":"mock_A% + &","page_size":9,"page":2}"#,
        ),
        ("/api/v1/fs/browse", "{}"),
        ("/api/v1/library/check", "{}"),
    ] {
        let make = || post(path).header("x-genomedock", "1").body(Body::from(body)).unwrap();
        let denied = r.clone().oneshot(make()).await.unwrap();
        assert_eq!(denied.status(), StatusCode::UNAUTHORIZED);
        assert_eq!(denied.headers()[header::CACHE_CONTROL], "private, no-store");
        let req = post(path)
            .header(header::COOKIE, &session)
            .body(Body::from(body))
            .unwrap();
        assert_eq!(send(&r, req).await.0, StatusCode::FORBIDDEN);
        let mut req = make();
        req.headers_mut().insert(header::COOKIE, session.parse().unwrap());
        let res = r.clone().oneshot(req).await.unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        assert_eq!(res.headers()[header::CACHE_CONTROL], "private, no-store");
        let result: serde_json::Value =
            serde_json::from_slice(&to_bytes(res.into_body(), 1 << 20).await.unwrap()).unwrap();
        if path.ends_with("search") {
            assert_eq!(result["page_size"], 9);
            assert_eq!(result["page"], 2);
            assert!(!result.to_string().contains("mock_A"));
        }
    }
    for (path, body) in [
        ("/api/v1/fs/browse", serde_json::json!({"path":_tmp.path()})),
        ("/api/v1/library/check", serde_json::json!({"path":_tmp.path()})),
        ("/api/v1/files/search", serde_json::json!({"search":"X".repeat(4097)})),
    ] {
        let req = post(path)
            .header("x-genomedock", "1")
            .header(header::COOKIE, &session)
            .body(Body::from(body.to_string()))
            .unwrap();
        let res = r.clone().oneshot(req).await.unwrap();
        assert!(res.status().is_client_error());
        assert_eq!(res.headers()[header::CACHE_CONTROL], "private, no-store");
    }

    // wrong passwords are rate limited per IP
    let bad = r#"{"username":"admin","password":"nope-nope"}"#;
    for _ in 0..5 {
        let req = post("/api/v1/auth/login")
            .header("x-genomedock", "1")
            .body(Body::from(bad))
            .unwrap();
        assert_eq!(send(&r, req).await.0, StatusCode::UNAUTHORIZED);
    }
    let req = post("/api/v1/auth/login")
        .header("x-genomedock", "1")
        .body(Body::from(creds))
        .unwrap();
    assert_eq!(send(&r, req).await.0, StatusCode::TOO_MANY_REQUESTS);

    // path outside the authorised roots is refused
    let body = r#"{"paths":["/etc/passwd"]}"#;
    let req = post("/api/v1/files/register")
        .header("x-genomedock", "1")
        .header(header::COOKIE, &session)
        .body(Body::from(body))
        .unwrap();
    let (s, b, _) = send(&r, req).await;
    assert_eq!(s, StatusCode::OK);
    assert!(b.contains("PATH_FORBIDDEN"), "{b}");

    // logout invalidates the session
    let req = post("/api/v1/auth/logout")
        .header("x-genomedock", "1")
        .header(header::COOKIE, &session)
        .body(Body::empty())
        .unwrap();
    assert_eq!(send(&r, req).await.0, StatusCode::OK);
    let req = Request::get("/api/v1/dashboard")
        .header(header::COOKIE, &session)
        .body(Body::empty())
        .unwrap();
    assert_eq!(send(&r, req).await.0, StatusCode::UNAUTHORIZED);
}

fn check_reference_job(job: &Value, rid: &str) {
    assert_eq!(job["kind"], "reference_import");
    assert_eq!(job["title"], "导入参考基因组 / Import reference");
    assert_eq!(job["params"], json!({"reference_id": rid}));
    assert!(!job.to_string().contains("private-canary"));
    for field in ["output_path", "input_redacted", "output_redacted", "command_summary"] {
        assert!(job[field].is_null());
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn reference_import_snapshots_and_events_are_private_but_retry_still_works() {
    use futures_util::StreamExt;
    let (r, tmp, service) = app().await;
    let req = post("/api/v1/auth/setup")
        .header("x-genomedock", "1")
        .body(setup_body(&tmp))
        .unwrap();
    let session = send(&r, req).await.2.unwrap();
    let cookie = session.split(';').next().unwrap();
    let get = |url: &str| {
        Request::get(url)
            .header(header::COOKIE, cookie)
            .body(Body::empty())
            .unwrap()
    };
    let submit = |url: &str, params: Value| {
        post(url)
            .header("x-genomedock", "1")
            .header(header::COOKIE, cookie)
            .body(Body::from(params.to_string()))
            .unwrap()
    };
    let read = async |req| {
        let (status, body, _) = send(&r, req).await;
        assert_eq!(status, StatusCode::OK);
        serde_json::from_str::<Value>(&body).unwrap()
    };
    let denied = tmp.path().join("private-canary-denied.fa");
    let fasta = b">chr1\nACGTACGT\n";
    std::fs::write(&denied, fasta).unwrap();
    let req = submit("/api/v1/references/import", json!({"path": denied}));
    let (status, body, _) = send(&r, req).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert!(body.contains("PATH_FORBIDDEN"));
    assert!(!body.contains("private-canary"));

    let dir = tmp.path().join("public/private-canary-folder");
    std::fs::create_dir(&dir).unwrap();
    let path = dir.join("private-canary-source.fa");
    let index = dir.join("private-canary-source.fa.fai");
    std::fs::write(&path, fasta).unwrap();
    // Force an index mismatch even on systems without installed tools.
    std::fs::write(&index, b"chr1\t9\t6\t8\t9\n").unwrap();
    let stream = r.clone().oneshot(get("/api/v1/events")).await.unwrap();
    assert_eq!(stream.status(), StatusCode::OK);
    let mut frames = stream.into_body().into_data_stream();
    let reply = read(submit(
        "/api/v1/references/import",
        json!({"path": path, "name": "private-canary-display"}),
    ))
    .await;
    // The explicitly requested reference record keeps its management fields.
    let rid = reply["reference"]["id"].as_str().unwrap();
    assert_eq!(reply["reference"]["name"], "private-canary-display");
    check_reference_job(&reply["job"], rid);
    let id = reply["job"]["id"].as_str().unwrap();
    let url = format!("/api/v1/jobs/{id}");
    tokio::time::timeout(Duration::from_secs(20), async {
        while let Some(frame) = frames.next().await {
            let bytes = frame.unwrap();
            let text = std::str::from_utf8(&bytes).unwrap();
            if !text.contains("job_updated") {
                continue;
            }
            assert!(!text.contains("private-canary"));
            let data = text.lines().find_map(|s| s.strip_prefix("data:")).unwrap();
            let event: Value = serde_json::from_str(data).unwrap();
            check_reference_job(&event["data"], rid);
            if event["data"]["state"] == "failed" {
                return;
            }
        }
        panic!("missing reference failure event");
    })
    .await
    .unwrap();
    drop(frames);
    service
        .db
        .with(|db| {
            let stored = genome_storage::jobs::get(db, id)?.unwrap();
            assert!(stored.params["source_path"]
                .as_str()
                .unwrap()
                .contains("private-canary"));
            genome_storage::jobs::add_event(db, id, None, None, "stage:faidx", Some(json!({"legacy_path":path})))
        })
        .unwrap();
    check_reference_job(&read(get(&url)).await, rid);
    check_reference_job(&read(get("/api/v1/jobs")).await["items"][0], rid);
    check_reference_job(&read(get("/api/v1/dashboard")).await["recent_jobs"][0], rid);
    let events = read(get(&format!("{url}/events"))).await;
    assert!(!events.as_array().unwrap().is_empty());
    assert!(!events.to_string().contains("private-canary"));
    std::fs::write(&index, b"chr1\t8\t6\t8\t9\n").unwrap();
    let retry = read(submit(&format!("{url}/retry"), json!({}))).await;
    check_reference_job(&retry, rid);
    let retry_id = retry["id"].as_str().unwrap();
    assert_ne!(id, retry_id);
    tokio::time::timeout(Duration::from_secs(20), async {
        let retry_url = format!("/api/v1/jobs/{retry_id}");
        loop {
            let current = read(get(&retry_url)).await;
            check_reference_job(&current, rid);
            assert_ne!(current["state"], "failed");
            if current["state"] == "completed" {
                assert_eq!(current["result"]["total_length"], 8);
                return;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn assistant_requires_session_csrf_and_online_permission_even_for_local_models() {
    const LIST: &str = "/api/v1/assistant/providers";
    const PLAN: &str = "/api/v1/assistant/plan";
    const PRIVATE: &str = "synthetic-credential";
    let (r, _tmp, service) = test_app(true).await;
    let get = |path: &str| Request::get(path).body(Body::empty()).unwrap();
    assert_eq!(send(&r, get(LIST)).await.0, StatusCode::UNAUTHORIZED);
    let raw = json!({"provider":"openai","model":"gpt-5.4-mini","api_key":PRIVATE,"signals":["sha256","run_qc"]});
    let submit = |request: axum::http::request::Builder| request.body(Body::from(raw.to_string())).unwrap();
    assert_eq!(
        send(&r, submit(post(PLAN).header("x-genomedock", "1"))).await.0,
        StatusCode::UNAUTHORIZED
    );
    let setup = post("/api/v1/auth/setup")
        .header("x-genomedock", "1")
        .body(setup_body(&_tmp))
        .unwrap();
    let cookie = send(&r, setup).await.2.unwrap();
    let session = cookie.split(';').next().unwrap();
    let req = Request::get(LIST)
        .header(header::COOKIE, session)
        .body(Body::empty())
        .unwrap();
    let res = r.clone().oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(res.headers()[header::CACHE_CONTROL], "private, no-store");
    let info: Value = serde_json::from_slice(&to_bytes(res.into_body(), 4096).await.unwrap()).unwrap();
    assert_eq!(info["offline"], true);
    assert_eq!(info["providers"].as_array().unwrap().len(), 3);
    assert_eq!(info["custom_available"], true);
    let get_plan = Request::get(PLAN)
        .header(header::COOKIE, session)
        .body(Body::empty())
        .unwrap();
    assert_eq!(send(&r, get_plan).await.0, StatusCode::METHOD_NOT_ALLOWED);
    let authenticated = || post(PLAN).header(header::COOKIE, session);
    assert_eq!(send(&r, submit(authenticated())).await.0, StatusCode::FORBIDDEN);
    let valid = || authenticated().header("x-genomedock", "1");
    let cross = submit(valid().header(header::ORIGIN, "https://invalid.example"));
    assert!(send(&r, cross).await.1.contains("cross-origin"));
    for p in info["providers"].as_array().unwrap() {
        let mut data = json!({"provider":p["id"],"model":p["models"][0],"signals":["quickcheck"]});
        if p["requires_key"] == true {
            data["api_key"] = json!(PRIVATE);
        }
        let request = valid().body(Body::from(data.to_string())).unwrap();
        let (status, error, _) = send(&r, request).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert!(error.contains("offline"));
        assert!(!error.contains(PRIVATE));
    }
    let mut custom = json!({"provider":"custom","model":"demo/version:1","base_url":"https://api.example.org/v1",
        "api_key":PRIVATE,"signals":["help"]});
    let build_custom = |body: &Value| valid().body(Body::from(body.to_string())).unwrap();
    let (status, error, _) = send(&r, build_custom(&custom)).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert!(error.contains("offline"));
    assert!(!error.contains(PRIVATE) && !error.contains("api.example.org"));
    custom["base_url"] = json!("https://127.0.0.1/v1");
    for (request, expected) in [
        (build_custom(&custom), StatusCode::UNPROCESSABLE_ENTITY),
        (
            valid()
                .body(Body::from(format!(r#"{{"{PRIVATE}":"rejected"}}"#)))
                .unwrap(),
            StatusCode::UNPROCESSABLE_ENTITY,
        ),
        (
            valid().body(Body::from(PRIVATE.repeat(256))).unwrap(),
            StatusCode::PAYLOAD_TOO_LARGE,
        ),
        (
            submit(
                post(&format!("{PLAN}?key={PRIVATE}"))
                    .header(header::COOKIE, session)
                    .header("x-genomedock", "1"),
            ),
            StatusCode::UNPROCESSABLE_ENTITY,
        ),
        (
            submit(
                Request::post(PLAN)
                    .header(header::COOKIE, session)
                    .header("x-genomedock", "1"),
            ),
            StatusCode::UNPROCESSABLE_ENTITY,
        ),
    ] {
        let (status, error, _) = send(&r, request).await;
        assert_eq!(status, expected);
        assert!(!error.contains(PRIVATE));
        assert_eq!(serde_json::from_str::<Value>(&error).unwrap()["code"], "INVALID_INPUT");
    }
    service.stop().await;
}

#[tokio::test]
async fn manual_reprobe_conflicts_and_cancelled_request_leaves_no_partial_cache() {
    let (r, _tmp, app) = test_app(true).await;
    let setup = post("/api/v1/auth/setup")
        .header("x-genomedock", "1")
        .body(setup_body(&_tmp))
        .unwrap();
    let cookie = send(&r, setup).await.2.unwrap();
    let request = || {
        post("/api/v1/engines/reprobe")
            .header("x-genomedock", "1")
            .header(header::COOKIE, cookie.split(';').next().unwrap())
            .body(Body::empty())
            .unwrap()
    };
    let mut events = app.subscribe();
    app.engines.write().await.samtools.name = "unchanged".into();
    app.backends.write().await.native = false;
    // Hold the last cache open to deterministically cancel the first request
    // during publication, independent of installed executables and probe time.
    let last = app.dynamic_engines.read().await;
    {
        let mut first = Box::pin(send(&r, request()));
        tokio::select! {
            _ = &mut first => panic!("probe finished with a cache locked"),
            _ = tokio::time::sleep(Duration::from_secs(60)) => panic!("probe did not reach publication"),
            _ = async {
                while app.engines.try_read().is_ok() {
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
            } => {}
        }
        let (status, response, _) = tokio::time::timeout(Duration::from_secs(2), send(&r, request()))
            .await
            .expect("a concurrent manual probe must not queue");
        assert_eq!(status, StatusCode::CONFLICT);
        let error: Value = serde_json::from_str(&response).unwrap();
        assert_eq!(error["code"], "IN_USE");
        assert!(error["message_zh"].as_str().unwrap().contains("稍后"));
        assert!(error["message_en"].as_str().unwrap().contains("Try again"));
        assert!(error.get("detail").is_none());
    }
    drop(last);
    assert_eq!(app.engines.try_read().unwrap().samtools.name, "unchanged");
    assert!(!app.backends.try_read().unwrap().native);
    assert!(!std::iter::from_fn(|| events.try_recv().ok())
        .any(|e| matches!(e, genome_service::events::Event::EnginesChanged)));
    let (status, response, _) = send(&r, request()).await;
    assert_eq!(status, StatusCode::OK);
    let result: Value = serde_json::from_str(&response).unwrap();
    assert_eq!(result["samtools"]["name"], "samtools");
    assert!(app.backends.read().await.native);
    assert!(app.offline());
    app.stop().await;
}

#[tokio::test]
async fn delivery_checks_expose_only_public_results_in_snapshots_and_events() {
    use futures_util::StreamExt;
    use genome_core::model::{JobKind, JobState, ProgressKind};
    use genome_service::events::Event;
    use genome_storage::jobs as store;

    const PRIVATE: &str = "private-canary/legacy.sam";
    let (r, tmp, service) = test_app(true).await;
    // This fixture only exercises the HTTP boundary. No external program is needed.
    service.engines.write().await.samtools.ok = false;
    let path = tmp.path().join("public").join(PRIVATE);
    std::fs::create_dir(path.parent().unwrap()).unwrap();
    std::fs::write(&path, b"@HD\tVN:1.6\n@SQ\tSN:fixture\tLN:10\n").unwrap();
    let file = genome_service::files::register(&service, path.to_str().unwrap(), true)
        .await
        .unwrap();
    let setup = post("/api/v1/auth/setup")
        .header("x-genomedock", "1")
        .body(setup_body(&tmp))
        .unwrap();
    let session = send(&r, setup).await.2.unwrap();
    let cookie = session.split(';').next().unwrap();
    let get = |url: &str| {
        Request::get(url)
            .header(header::COOKIE, cookie)
            .body(Body::empty())
            .unwrap()
    };
    let read = async |req| {
        let (status, body, _) = send(&r, req).await;
        assert_eq!(status, StatusCode::OK);
        serde_json::from_str::<Value>(&body).unwrap()
    };
    let assert_private = |job: &Value, kind: JobKind| {
        assert_eq!(job["kind"], kind.as_str());
        assert_eq!(job["title"], genome_service::jobs::kind_title(kind));
        assert_eq!(job["input_file_id"], file.id);
        assert!(!job.to_string().contains("private-canary"));
        assert!(!job.to_string().contains("legacy.sam"));
        for field in [
            "output_path",
            "input_redacted",
            "output_redacted",
            "command_summary",
            "tool_versions",
        ] {
            assert!(job[field].is_null(), "{field} should be private");
        }
    };
    for (kind, key) in [
        (JobKind::Sha256, "mr1ny2bo-46abcxyz-1"),
        (JobKind::Quickcheck, "mr1ny2bo-46abcxyz-2"),
    ] {
        let request = json!({"kind":kind.as_str(), "file_id":file.id, "client_request_id":key});
        let create = post("/api/v1/jobs")
            .header("x-genomedock", "1")
            .header(header::COOKIE, cookie)
            .body(Body::from(request.to_string()))
            .unwrap();
        let submitted = read(create).await;
        assert_private(&submitted, kind);
        assert_eq!(submitted["params"], json!({"request":request}));
        let url = format!("/api/v1/jobs/{}", submitted["id"].as_str().unwrap());
        tokio::time::timeout(Duration::from_secs(15), async {
            loop {
                let current = read(get(&url)).await;
                assert_private(&current, kind);
                if matches!(current["state"].as_str(), Some("completed" | "failed")) {
                    assert_eq!(
                        current["state"],
                        if kind == JobKind::Sha256 { "completed" } else { "failed" }
                    );
                    break;
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .unwrap();
    }

    // Seed old records directly: private fields existed in historical titles,
    // retry parameters, event details, reports and diagnostics, even on success.
    let stream = r.clone().oneshot(get("/api/v1/events")).await.unwrap();
    assert_eq!(stream.status(), StatusCode::OK);
    let mut frames = stream.into_body().into_data_stream();
    let digest = "ab".repeat(32);
    for kind in [JobKind::Sha256, JobKind::Quickcheck] {
        let mut legacy = store::NewJob {
            kind,
            title: PRIVATE.into(),
            input_file_id: Some(file.id.clone()),
            input_path: Some(PRIVATE.into()),
            output_path: Some(PRIVATE.into()),
            params: json!({"request":{"kind":PRIVATE,"file_id":PRIVATE,"client_request_id":PRIVATE},
                           "source_version":PRIVATE,"extra":PRIVATE}),
            progress_kind: ProgressKind::Unsupported,
            client_request_id: None,
        };
        let result = if kind == JobKind::Sha256 {
            json!({"sha256":digest,"note_zh":PRIVATE,"note_en":PRIVATE,"extra":PRIVATE})
        } else {
            json!({"passed":false,"exit_code":4,"note_zh":PRIVATE,"note_en":PRIVATE,"extra":PRIVATE})
        };
        let stored = service
            .db
            .with(|db| {
                let id = store::enqueue(db, &legacy)?.0.id;
                store::transition(db, &id, JobState::Running, "started", None)?;
                store::update_progress(db, &id, Some(PRIVATE), ProgressKind::Unsupported, None, None)?;
                store::set_command(db, &id, PRIVATE, &json!({"engine":PRIVATE}))?;
                store::set_result(db, &id, &result)?;
                store::transition(db, &id, JobState::Completed, "completed", Some(json!({"path":PRIVATE})))
            })
            .unwrap();
        assert_eq!(stored.result.as_ref(), Some(&result));
        let url = format!("/api/v1/jobs/{}", stored.id);
        let detail = read(get(&url)).await;
        assert_private(&detail, kind);
        assert!(detail["stage"].is_null());
        let visible = &detail["result"];
        for note in ["note_zh", "note_en"] {
            assert!(visible[note].as_str().is_some_and(|s| !s.is_empty()));
        }
        if kind == JobKind::Sha256 {
            assert_eq!(visible["sha256"], digest);
            assert_eq!(visible.as_object().unwrap().len(), 3);
        } else {
            assert_eq!(visible["passed"], false);
            assert_eq!(visible["exit_code"], 4);
            assert_eq!(visible.as_object().unwrap().len(), 4);
        }
        let events = read(get(&format!("{url}/events"))).await;
        let history = events.as_array().unwrap();
        assert!(history.iter().any(|e| e["message_code"] == "completed"));
        assert!(history.iter().all(|e| e["detail"].is_null()));
        assert!(!events.to_string().contains("private-canary"));
        for (endpoint, field) in [("/api/v1/jobs", "items"), ("/api/v1/dashboard", "recent_jobs")] {
            let page = read(get(endpoint)).await;
            let jobs = page[field].as_array().unwrap();
            assert_eq!(jobs.iter().find(|j| j["id"] == stored.id), Some(&detail));
        }
        service.emit(Event::JobUpdated(stored.clone()));
        tokio::time::timeout(Duration::from_secs(10), async {
            while let Some(frame) = frames.next().await {
                let bytes = frame.unwrap();
                let text = std::str::from_utf8(&bytes).unwrap();
                if !text.contains("job_updated") {
                    continue;
                }
                let data = text.lines().find_map(|s| s.strip_prefix("data:")).unwrap();
                let event: Value = serde_json::from_str(data).unwrap();
                if event["data"]["id"] == stored.id {
                    assert_eq!(event["data"], detail);
                    return;
                }
            }
            panic!("missing check event");
        })
        .await
        .unwrap();

        // Corrupt historical values must not become usable results. Failed
        // records may also retain a result written before an older crash.
        legacy.output_path = None;
        let failed = service
            .db
            .with(|db| {
                let malformed = json!({"sha256":PRIVATE,"passed":PRIVATE,"exit_code":PRIVATE});
                store::set_result(db, &stored.id, &malformed)?;
                let id = store::enqueue(db, &legacy)?.0.id;
                store::set_error(db, &id, PRIVATE, PRIVATE)?;
                store::set_result(db, &id, &result)?;
                store::transition(db, &id, JobState::Failed, "failed", None)
            })
            .unwrap();
        for job in [
            read(get(&url)).await,
            read(get(&format!("/api/v1/jobs/{}", failed.id))).await,
        ] {
            assert_private(&job, kind);
            assert!(job["result"].is_null());
        }
    }
    drop(frames);
    service.stop().await;
}

#[tokio::test]
async fn reads_zip_lookup_is_private_authenticated_post_only_and_read_only() {
    const LOOKUP: &str = "/api/v1/jobs/lookup";
    const KEY: &str = "mr1ny2bo-46abcxyz-12";
    const OTHER: &str = "mr1ny2bo-46abcxyz-13";
    let (r, tmp, service) = app().await;
    service.set_offline(true).await.unwrap();
    let setup = post("/api/v1/auth/setup")
        .header("x-genomedock", "1")
        .body(setup_body(&tmp))
        .unwrap();
    let cookie = send(&r, setup).await.2.unwrap();
    let cookie = cookie.split(';').next().unwrap();
    let query = || Body::from(json!({"client_request_id":KEY}).to_string());
    let unauth = post(LOOKUP).header("x-genomedock", "1").body(query()).unwrap();
    assert_eq!(send(&r, unauth).await.0, StatusCode::UNAUTHORIZED);
    let csrf = post(LOOKUP).header(header::COOKIE, cookie).body(query()).unwrap();
    assert_eq!(send(&r, csrf).await.0, StatusCode::FORBIDDEN);
    let get = Request::get(LOOKUP)
        .header(header::COOKIE, cookie)
        .body(Body::empty())
        .unwrap();
    assert_eq!(send(&r, get).await.0, StatusCode::METHOD_NOT_ALLOWED);
    let submit = |url: &str, body: Value| {
        post(url)
            .header("x-genomedock", "1")
            .header(header::COOKIE, cookie)
            .body(Body::from(body.to_string()))
            .unwrap()
    };
    for value in [
        json!({}),
        json!({"client_request_id":""}),
        json!({"client_request_id":"  "}),
        json!({"client_request_id":"private-canary/../1"}),
        json!({"client_request_id":"mr1ny2bo-46abcxyz-0"}),
        json!({"client_request_id":"mr1ny2bo-46abcxyz-12-extra"}),
        json!({"client_request_id":"x".repeat(1024)}),
        json!({"client_request_id":KEY,"path":"private-canary"}),
    ] {
        let (status, body, _) = send(&r, submit(LOOKUP, value)).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert!(!body.contains("private-canary"));
        assert_eq!(serde_json::from_str::<Value>(&body).unwrap()["code"], "INVALID_INPUT");
    }
    let folder = tmp.path().join("public/private-canary");
    std::fs::create_dir(&folder).unwrap();
    let input = folder.join("private-canary.fastq");
    std::fs::write(&input, b"@a\nACGTACGT\n+\nIIIIIIII\n").unwrap();
    let file = genome_service::files::register(&service, input.to_str().unwrap(), true)
        .await
        .unwrap();
    let mut old_id = Value::Null;
    for (key, kind) in [(OTHER, "sha256"), (KEY, "reads_zip")] {
        let mut data = json!({"kind":kind,"file_id":file.id,"client_request_id":key});
        if key == KEY {
            data["output_name"] = json!("private-canary.zip");
            data["output_dir"] = json!(folder);
        }
        let (status, body, _) = send(&r, submit("/api/v1/jobs", data)).await;
        assert_eq!(status, StatusCode::OK);
        old_id = serde_json::from_str::<Value>(&body).unwrap()["id"].clone();
    }
    for key in [OTHER, "mr1ny2bo-46abcxyz-14"] {
        let (status, body, _) = send(&r, submit(LOOKUP, json!({"client_request_id":key}))).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert!(!body.contains("private-canary"));
    }
    let response = r
        .oneshot(submit(LOOKUP, json!({"client_request_id":KEY})))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()[header::CACHE_CONTROL], "private, no-store");
    let content = to_bytes(response.into_body(), 1 << 20).await.unwrap();
    let job = serde_json::from_slice::<Value>(&content).unwrap();
    assert_eq!(job["id"], old_id);
    assert_eq!(job["kind"], "reads_zip");
    assert_eq!(job["params"]["file_id"], file.id);
    assert!(job["params"].get("request").is_none());
    assert!(!job.to_string().contains("private-canary"));
    assert!(!job.to_string().contains(KEY));
    assert_eq!(genome_service::jobs::list(&service, "all", 1, 10).await.unwrap().1, 2);
    service.stop().await;
}

#[tokio::test]
async fn rejected_json_preserves_status_without_echoing_private_values() {
    let (r, _tmp, _service) = app().await;
    let setup = post("/api/v1/auth/setup")
        .header("x-genomedock", "1")
        .body(setup_body(&_tmp))
        .unwrap();
    let cookie = send(&r, setup).await.2.unwrap();
    let cookie = cookie.split(';').next().unwrap();
    const PRIVATE: &str = "private-canary-591";
    let assert_private = async |req, expected| {
        let (status, body, _) = send(&r, req).await;
        assert_eq!(status, expected);
        assert!(!body.contains(PRIVATE));
        let error = serde_json::from_str::<Value>(&body).unwrap();
        assert_eq!(error["code"], "INVALID_INPUT");
        assert!(error["detail"].is_null());
    };
    let authenticated = |url: &str| post(url).header("x-genomedock", "1").header(header::COOKIE, cookie);
    for (path, body) in [
        ("auth/login", json!({"username":"a", "password":[PRIVATE]})),
        ("files/search", json!({"page":PRIVATE})),
        ("files/register", json!({"paths":PRIVATE})),
        ("fs/browse", json!({"path":[PRIVATE]})),
        ("jobs", json!({"kind":PRIVATE})),
        (
            "jobs",
            json!({"kind":"pack_verify","verification":{"source_job_id":"old", (PRIVATE):"oops"}}),
        ),
        ("references/import", json!({"path":[PRIVATE]})),
        ("instrument/preview", json!({"directory":"ignored", (PRIVATE):0})),
    ] {
        let req = authenticated(&format!("/api/v1/{path}"))
            .body(Body::from(body.to_string()))
            .unwrap();
        assert_private(req, StatusCode::UNPROCESSABLE_ENTITY).await;
    }
    let jobs = "/api/v1/jobs";
    let req = authenticated(jobs)
        .body(Body::from(format!(r#"{{"{PRIVATE}":"#)))
        .unwrap();
    assert_private(req, StatusCode::BAD_REQUEST).await;
    let mut req = authenticated(jobs).body(Body::from(PRIVATE)).unwrap();
    req.headers_mut().remove(header::CONTENT_TYPE);
    assert_private(req, StatusCode::UNSUPPORTED_MEDIA_TYPE).await;
}
