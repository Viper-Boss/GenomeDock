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
use std::net::SocketAddr;
use tower::ServiceExt;

async fn app() -> (axum::Router, tempfile::TempDir) {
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
    let a = App::start(cfg).await.unwrap();
    let r = router(ApiState {
        app: a,
        auth: AuthMode::Session,
        limiter: Default::default(),
    })
    .layer(MockConnectInfo(SocketAddr::from(([10, 0, 0, 9], 5555))));
    (r, tmp)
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
    let (r, _tmp) = app().await;
    let creds = r#"{"username":"admin","password":"correct-horse"}"#;

    // health is public
    let (s, b, _) = send(&r, Request::get("/health").body(Body::empty()).unwrap()).await;
    assert_eq!(s, StatusCode::OK);
    assert!(b.contains("\"status\":\"ok\""));

    // protected endpoints need a session
    let (s, _, _) = send(&r, Request::get("/api/v1/dashboard").body(Body::empty()).unwrap()).await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);

    // mutating requests need the CSRF header
    let (s, b, _) = send(&r, post("/api/v1/auth/setup").body(Body::from(creds)).unwrap()).await;
    assert_eq!(s, StatusCode::FORBIDDEN, "{b}");

    // ...and a same-origin Origin when present
    let req = post("/api/v1/auth/setup")
        .header("x-genomedock", "1")
        .header(header::ORIGIN, "http://evil.example")
        .body(Body::from(creds))
        .unwrap();
    assert_eq!(send(&r, req).await.0, StatusCode::FORBIDDEN);

    // first-run setup creates the admin and a session cookie
    let req = post("/api/v1/auth/setup")
        .header("x-genomedock", "1")
        .header(header::ORIGIN, "http://nas:17878")
        .body(Body::from(creds))
        .unwrap();
    let (s, b, cookie) = send(&r, req).await;
    assert_eq!(s, StatusCode::OK, "{b}");
    let cookie = cookie.expect("session cookie");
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
