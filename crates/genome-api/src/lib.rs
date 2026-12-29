// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Viper-Boss and GenomeDock contributors

//! HTTP API (`/api/v1`), server-sent events and the embedded web UI.
//! The same router serves the desktop app (loopback + token) and the NAS
//! build (LAN + admin session).

pub mod auth;
mod handlers;

use crate::auth::{AuthMode, LoginLimiter, CSRF_HEADER, SESSION_COOKIE};
use axum::extract::{Request, State};
use axum::http::{header, HeaderValue, Method, StatusCode, Uri};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post, put};
use axum::{Json, Router};
use genome_core::{AppError, ErrorCode};
use genome_service::App;
use rust_embed::RustEmbed;
use std::net::SocketAddr;
use std::sync::Arc;
use tower_http::cors::{AllowOrigin, CorsLayer};

#[derive(Clone)]
pub struct ApiState {
    pub app: Arc<App>,
    pub auth: AuthMode,
    pub limiter: Arc<LoginLimiter>,
}

pub struct ApiError(pub AppError);

impl From<AppError> for ApiError {
    fn from(e: AppError) -> Self {
        ApiError(e)
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let status = StatusCode::from_u16(self.0.code.http_status()).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
        if status.is_server_error() {
            tracing::warn!(code = %self.0.code, detail = ?self.0.detail, "request failed");
        }
        (status, Json(self.0)).into_response()
    }
}

pub type ApiResult<T> = Result<Json<T>, ApiError>;

#[derive(RustEmbed)]
#[folder = "../../apps/web/dist/"]
#[allow_missing = true]
#[exclude = ".gitkeep"]
struct WebAssets;

async fn static_files(uri: Uri) -> Response {
    let path = uri.path().trim_start_matches('/');
    let path = if path.is_empty() { "index.html" } else { path };
    if let Some(f) = WebAssets::get(path) {
        let mime = mime_guess::from_path(path).first_or_octet_stream();
        let cache = if path.starts_with("assets/") {
            "public, max-age=31536000, immutable"
        } else {
            "no-cache"
        };
        return (
            [
                (header::CONTENT_TYPE, mime.as_ref().to_string()),
                (header::CACHE_CONTROL, cache.to_string()),
            ],
            f.data.into_owned(),
        )
            .into_response();
    }
    if path.starts_with("api/") {
        return ApiError(AppError::not_found()).into_response();
    }
    // SPA fallback
    match WebAssets::get("index.html") {
        Some(f) => (
            [
                (header::CONTENT_TYPE, "text/html; charset=utf-8".to_string()),
                (header::CACHE_CONTROL, "no-cache".to_string()),
            ],
            f.data.into_owned(),
        )
            .into_response(),
        None => (
            StatusCode::NOT_FOUND,
            "GenomeDock web UI is not built. Run `pnpm -C apps/web build`.",
        )
            .into_response(),
    }
}

fn is_public(path: &str) -> bool {
    path == "/health" || path.starts_with("/api/v1/auth/") || !path.starts_with("/api/")
}

async fn guard(State(s): State<ApiState>, req: Request, next: Next) -> Response {
    let path = req.uri().path().to_string();
    let method = req.method().clone();
    // CSRF: every state-changing API call must carry the custom header and,
    // if the browser sends Origin, it must match the Host.
    if path.starts_with("/api/") && !matches!(method, Method::GET | Method::HEAD | Method::OPTIONS) {
        if req.headers().get(CSRF_HEADER).is_none() {
            return ApiError(AppError::new(ErrorCode::Forbidden).with_detail("missing X-GenomeDock header"))
                .into_response();
        }
        if matches!(s.auth, AuthMode::Session(_)) {
            if let (Some(origin), Some(host)) = (req.headers().get(header::ORIGIN), req.headers().get(header::HOST)) {
                let o = origin.to_str().unwrap_or("");
                let h = host.to_str().unwrap_or("-");
                let same = o
                    .strip_prefix("http://")
                    .or_else(|| o.strip_prefix("https://"))
                    .is_some_and(|rest| rest == h);
                if !same {
                    return ApiError(AppError::new(ErrorCode::Forbidden).with_detail("cross-origin request"))
                        .into_response();
                }
            }
        }
    }
    if is_public(&path) {
        return next.run(req).await;
    }
    let ok = match &s.auth {
        AuthMode::Token(t) => req
            .headers()
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.strip_prefix("Bearer "))
            .is_some_and(|v| auth::ct_eq(v, t)),
        AuthMode::Session(_) => match session_token(&req) {
            Some(tok) => {
                let h = auth::token_hash(&tok);
                s.app
                    .db
                    .call(move |c| genome_storage::auth::touch_session(c, &h))
                    .await
                    .unwrap_or(false)
            }
            None => false,
        },
    };
    if !ok {
        return ApiError(AppError::new(ErrorCode::Unauthorized)).into_response();
    }
    next.run(req).await
}

pub(crate) fn session_token(req: &Request) -> Option<String> {
    req.headers()
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .find_map(|v| auth::cookie_value(v, SESSION_COOKIE).map(String::from))
}

async fn security_headers(req: Request, next: Next) -> Response {
    let api = req.uri().path().starts_with("/api/");
    let mut res = next.run(req).await;
    let h = res.headers_mut();
    // API results and error bodies can include personal data. Static assets
    // retain their own cache policy. This also covers auth failures and SSE.
    if api {
        h.insert(header::CACHE_CONTROL, HeaderValue::from_static("private, no-store"));
    } else {
        h.insert(header::CONTENT_SECURITY_POLICY, HeaderValue::from_static(
            "default-src 'self'; object-src 'none'; base-uri 'none'; frame-ancestors 'none'; form-action 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; font-src 'self' data:; worker-src 'self' blob:; frame-src 'self' blob:; connect-src 'self'"
        ));
    }
    h.insert("x-content-type-options", HeaderValue::from_static("nosniff"));
    h.insert("x-frame-options", HeaderValue::from_static("DENY"));
    h.insert("referrer-policy", HeaderValue::from_static("no-referrer"));
    res
}

pub fn router(state: ApiState) -> Router {
    use handlers as h;
    let api = Router::new()
        .route("/about", get(h::about))
        .route("/auth/status", get(h::auth_status))
        .route("/auth/setup", post(h::auth_setup))
        .route("/auth/login", post(h::auth_login))
        .route("/auth/logout", post(h::auth_logout))
        .route("/account/password", post(h::change_password))
        .route("/account/sessions", get(h::list_sessions))
        .route("/account/sessions/{prefix}", delete(h::revoke_session))
        .route("/dashboard", get(h::dashboard))
        .route("/library/check", post(h::library_check))
        .route("/assistant/providers", get(h::assistant_providers))
        .route(
            "/assistant/plan",
            post(h::assistant_plan).layer(axum::extract::DefaultBodyLimit::max(
                genome_service::assistant::MAX_INPUT,
            )),
        )
        .route("/files", get(h::list_files))
        .route("/files/search", post(h::search_files))
        .route("/files/register", post(h::register_files))
        .route("/files/{id}", get(h::file_detail))
        .route("/files/{id}/jobs", get(h::file_history))
        .route("/files/{id}/window", post(h::genome_window))
        .route("/genome/coverage-options", get(h::coverage_options))
        .route("/files/{id}/coverage-contigs", get(h::coverage_contigs))
        .route("/files/{id}/coverage-gaps", post(h::coverage_gaps))
        .route("/genome/year-review", post(h::year_review))
        .route("/files/{id}/vcf/query", post(h::query_vcf))
        .route("/files/{id}/check", post(h::check_file))
        .route("/files/{id}/registration", delete(h::remove_file))
        .route("/files/{id}/match", post(h::match_file))
        .route("/files/{id}/reference", put(h::bind_reference))
        .route("/fs/browse", get(h::browse).post(h::browse_private))
        .route("/fs/discover", post(h::discover))
        .route("/frequencies", post(h::frequencies))
        .route("/recombination", post(h::recombination))
        .route("/height-models", post(h::height_models))
        .route("/profiles", post(h::profiles))
        .route("/kinship", post(h::kinship))
        .route("/kinship/chip/preview", post(h::chip_preview))
        .route("/kinship/chip/compare", post(h::chip_compare))
        .route("/kinship/chip/control", post(h::chip_control))
        .route("/kinship/chip/markers", post(h::chip_markers))
        .route("/genes", get(h::gene_list))
        .route("/genes/gencode/{rid}", get(h::gencode))
        .route("/genes/detail", post(h::gene_detail))
        .route("/genes/variants", post(h::gene_variants))
        .route("/genes/tiles", post(h::tiles))
        .route("/genes/density", post(h::density))
        .route("/genes/search", post(h::gene_search))
        .route("/genes/{id}", delete(h::gene_remove))
        .route("/clinvar", get(h::clinvar_list))
        .route("/clinvar/region", post(h::clinvar_region))
        .route("/clinvar/query", post(h::clinvar_query))
        .route("/clinvar/{sha}", delete(h::clinvar_delete))
        .route("/references", get(h::list_references))
        .route("/references/chains", get(h::chain_list))
        .route("/references/chains/{id}", post(h::chain_install))
        .route("/references/catalog", get(h::catalog))
        .route("/references/import", post(h::import_reference))
        .route("/references/download", post(h::download_reference))
        .route("/references/match", post(h::match_reference))
        .route("/references/{id}", delete(h::delete_reference))
        .route("/references/{id}/versions", get(h::reference_versions))
        .route("/references/{id}/contigs", get(h::reference_contigs))
        .route("/instrument/preview", post(h::preview_instrument))
        .route(
            "/archive/space",
            post(h::archive_space).layer(axum::extract::DefaultBodyLimit::max(64 * 1024)),
        )
        .route("/jobs", get(h::list_jobs).post(h::create_job))
        .route("/jobs/lookup", post(h::lookup_job))
        .route("/jobs/{id}", get(h::get_job))
        .route("/jobs/{id}/archive-path", post(h::archive_path))
        .route("/jobs/{id}/archive-inspection", post(h::archive_inspection))
        .route("/jobs/{id}/events", get(h::job_events))
        .route("/jobs/{id}/cancel", post(h::cancel_job))
        .route("/jobs/{id}/retry", post(h::retry_job))
        .route("/jobs/{id}/checkpoint", delete(h::discard_checkpoint))
        .route("/jobs/{id}/reports", get(h::job_reports))
        .route("/reports/{id}/content", get(h::report_content))
        .route("/tools/catalog", get(h::tools_catalog))
        .route("/tools/{id}/install", post(h::install_tool).delete(h::uninstall_tool))
        .route("/tools/{id}/run", post(h::run_tool))
        .route("/workflows/genome/preview", post(h::genome_preview))
        .route("/workflows/templates", get(h::workflow_templates))
        .route("/workflows", get(h::list_workflows).post(h::start_workflow))
        .route("/workflows/{id}", get(h::get_workflow))
        .route("/workflows/{id}/cancel", post(h::cancel_workflow))
        .route("/workflows/{id}/resume", post(h::resume_workflow))
        .route("/downloads", get(h::list_downloads).post(h::add_download))
        .route("/downloads/upload-quota/today", get(h::quota_today))
        .route("/downloads/{id}", delete(h::remove_download))
        .route("/downloads/{id}/pause", post(h::pause_download))
        .route("/downloads/{id}/resume", post(h::resume_download))
        .route("/downloads/thunder-link", post(h::thunder_link))
        .route(
            "/settings/general",
            get(h::get_settings_general).put(h::put_settings_general),
        )
        .route(
            "/settings/performance",
            get(h::get_settings_performance).put(h::put_settings_performance),
        )
        .route(
            "/settings/downloads",
            get(h::get_settings_downloads).put(h::put_settings_downloads),
        )
        .route(
            "/settings/storage",
            get(h::get_settings_storage).put(h::put_settings_storage),
        )
        .route("/engines", get(h::engines))
        .route("/engines/reprobe", post(h::reprobe))
        .route("/monitor", get(h::monitor))
        .route("/settings/offline", put(h::offline_set))
        .route("/usage-stats", get(h::usage_status).put(h::usage_set))
        .route("/usage-stats/refresh", post(h::usage_refresh))
        .route("/usage-stats/discover", post(h::usage_discover))
        .route("/onboarding", get(h::onboarding).post(h::onboarding_complete))
        .route("/events", get(h::events));

    let mut r = Router::new()
        .route("/health", get(h::health))
        .nest("/api/v1", api)
        .fallback(static_files)
        .layer(middleware::from_fn_with_state(state.clone(), guard))
        .layer(middleware::from_fn(security_headers))
        .with_state(state.clone());
    if matches!(state.auth, AuthMode::Token(_)) {
        // Desktop: the Tauri webview origin talks to the loopback API.
        let allowed = [
            "tauri://localhost",
            "http://tauri.localhost",
            "https://tauri.localhost",
            "http://localhost:5173",
            "http://127.0.0.1:5173",
        ];
        r = r.layer(
            CorsLayer::new()
                .allow_origin(AllowOrigin::list(allowed.iter().map(|o| HeaderValue::from_static(o))))
                .allow_methods([Method::GET, Method::POST, Method::PUT, Method::DELETE])
                .allow_headers([
                    header::AUTHORIZATION,
                    header::CONTENT_TYPE,
                    header::HeaderName::from_static(CSRF_HEADER),
                ]),
        );
    }
    r
}

/// Serve until `shutdown` resolves.
pub async fn serve(
    listener: tokio::net::TcpListener,
    state: ApiState,
    shutdown: impl std::future::Future<Output = ()> + Send + 'static,
) -> std::io::Result<()> {
    let app = router(state).into_make_service_with_connect_info::<SocketAddr>();
    axum::serve(listener, app).with_graceful_shutdown(shutdown).await
}
