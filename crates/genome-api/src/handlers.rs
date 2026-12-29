// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Viper-Boss and GenomeDock contributors

//! Request handlers. They validate/shape input and delegate to the
//! service layer; no business rules live here.

use crate::auth::{self, AuthMode};
use crate::{session_token, ApiError, ApiResult, ApiState};
use axum::extract::rejection::JsonRejection;
use axum::extract::{ConnectInfo, Path, Query, Request, State};
use axum::http::{header, HeaderMap};
use axum::response::sse::{Event as SseEvent, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use axum::Json;
use futures_util::Stream;
use genome_core::{AppError, ErrorCode};
use genome_service::settings::*;
use genome_service::{assistant, dashboard, downloads, files, jobs, references, reports, tools, usage, workflows};
use serde::Deserialize;
use serde_json::{json, Value};
use std::convert::Infallible;
use std::net::SocketAddr;
use tokio_stream::wrappers::BroadcastStream;
use tokio_stream::StreamExt;

type Ci = ConnectInfo<SocketAddr>;

// Serde's default rejection text can echo a private path, sample label, or
// password. Keep the extractor's status and size limit, not the request text.
pub(crate) struct PrivateJson<T>(T);

impl<S: Send + Sync, T: serde::de::DeserializeOwned> axum::extract::FromRequest<S> for PrivateJson<T> {
    type Rejection = Response;

    async fn from_request(req: Request, state: &S) -> Result<Self, Self::Rejection> {
        Json::<T>::from_request(req, state)
            .await
            .map(|Json(data)| Self(data))
            .map_err(|rejection| {
                let error = AppError::invalid("请求格式无效，请检查输入", "Invalid request. Check your input.");
                (rejection.status(), Json(error)).into_response()
            })
    }
}

fn ok() -> Json<Value> {
    Json(json!({"ok": true}))
}

pub async fn health(State(s): State<ApiState>) -> Json<Value> {
    let e = s.app.engines.read().await;
    Json(json!({
        "status": "ok",
        "version": genome_core::VERSION,
        "engines": {"bcftools": e.bcftools.ok, "samtools": e.samtools.ok, "aria2": e.aria2c.ok},
    }))
}

pub async fn about(State(s): State<ApiState>) -> ApiResult<genome_service::About> {
    Ok(Json(s.app.about().await?))
}

pub async fn assistant_providers(State(s): State<ApiState>) -> Json<Value> {
    Json(assistant::providers(&s.app))
}

pub async fn assistant_plan(State(s): State<ApiState>, req: Request) -> Response {
    use axum::extract::FromRequest;
    // No parameters in URLs. Deserialize privately: even extractor diagnostics
    // must never contain credentials, rejected input or unknown field names.
    let invalid = AppError::new(ErrorCode::InvalidInput);
    let json = req
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.split(';').next())
        .is_some_and(|v| v.trim().eq_ignore_ascii_case("application/json"));
    if !json || req.uri().query().is_some() {
        return ApiError(invalid).into_response();
    }
    let bytes = tokio::time::timeout(
        std::time::Duration::from_secs(5),
        axum::body::Bytes::from_request(req, &s),
    )
    .await;
    match bytes {
        Ok(Ok(body)) => assistant::plan(&s.app, &body)
            .await
            .map(Json)
            .map_err(ApiError)
            .into_response(),
        Ok(Err(rejection)) => (rejection.status(), Json(invalid)).into_response(),
        Err(_) => ApiError(invalid).into_response(),
    }
}

// ------------------------------------------------------------------ auth

pub async fn auth_status(State(s): State<ApiState>, req: Request) -> ApiResult<Value> {
    match &s.auth {
        AuthMode::Token(_) => Ok(Json(
            json!({"mode": "desktop", "setup_required": false, "authenticated": true}),
        )),
        AuthMode::Session(_) => {
            let setup_required = !s.app.db.call(|c| genome_storage::auth::admin_exists(c)).await?;
            let authenticated = match session_token(&req) {
                Some(t) => {
                    let h = auth::token_hash(&t);
                    s.app
                        .db
                        .call(move |c| genome_storage::auth::touch_session(c, &h))
                        .await?
                }
                None => false,
            };
            let username = if authenticated {
                s.app.db.call(|c| genome_storage::auth::admin(c)).await?.map(|a| a.0)
            } else {
                None
            };
            Ok(Json(
                json!({"mode": "server", "setup_required": setup_required, "authenticated": authenticated, "username": username}),
            ))
        }
    }
}

#[derive(Deserialize)]
pub struct Credentials {
    username: String,
    password: String,
    #[serde(default)]
    setup_code: String,
}

async fn start_session(s: &ApiState, headers: &HeaderMap) -> Result<Response, ApiError> {
    let token = auth::random_token();
    let h = auth::token_hash(&token);
    let expires = (chrono::Utc::now() + chrono::Duration::days(auth::SESSION_DAYS)).to_rfc3339();
    let ua = headers
        .get(header::USER_AGENT)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.chars().take(200).collect::<String>());
    s.app
        .db
        .call(move |c| genome_storage::auth::create_session(c, &h, &expires, ua.as_deref()))
        .await?;
    let cookie = s.auth.cookie(&token, auth::SESSION_DAYS * 86400);
    Ok(([(header::SET_COOKIE, cookie)], Json(json!({"ok": true}))).into_response())
}

pub async fn auth_setup(
    State(s): State<ApiState>,
    headers: HeaderMap,
    PrivateJson(c): PrivateJson<Credentials>,
) -> Result<Response, ApiError> {
    let AuthMode::Session(policy) = &s.auth else {
        return Err(AppError::new(ErrorCode::Conflict).into());
    };
    if s.app.db.call(|db| genome_storage::auth::admin_exists(db)).await? {
        return Err(AppError::new(ErrorCode::Conflict).into());
    }
    policy.check_code(&c.setup_code)?;
    auth::validate_username(&c.username)?;
    let hash = auth::hash_password(&c.password)?;
    let created = s
        .app
        .db
        .call(move |conn| {
            if genome_storage::auth::admin_exists(conn)? {
                return Ok(false);
            }
            genome_storage::auth::set_admin(conn, &c.username, &hash)?;
            Ok(true)
        })
        .await?;
    if !created {
        return Err(AppError::new(ErrorCode::Conflict)
            .with_messages("管理员账号已存在", "An admin account already exists")
            .into());
    }
    policy.finish_setup();
    start_session(&s, &headers).await
}

pub async fn auth_login(
    State(s): State<ApiState>,
    ci: Ci,
    headers: HeaderMap,
    PrivateJson(c): PrivateJson<Credentials>,
) -> Result<Response, ApiError> {
    let AuthMode::Session(policy) = &s.auth else {
        return Err(AppError::new(ErrorCode::Conflict).into());
    };
    let ip = policy.client_ip(ci.0.ip(), &headers);

    s.limiter.check(ip)?;
    let admin = s.app.db.call(|c| genome_storage::auth::admin(c)).await?;
    let good = admin
        .as_ref()
        .is_some_and(|(u, h)| auth::ct_eq(u, &c.username) && auth::verify_password(&c.password, h));
    if !good {
        s.limiter.fail(ip);
        return Err(AppError::new(ErrorCode::Unauthorized)
            .with_messages("用户名或密码错误", "Wrong username or password")
            .into());
    }
    s.limiter.success(ip);
    start_session(&s, &headers).await
}

pub async fn auth_logout(State(s): State<ApiState>, req: Request) -> Result<Response, ApiError> {
    if let Some(t) = session_token(&req) {
        let h = auth::token_hash(&t);
        s.app
            .db
            .call(move |c| genome_storage::auth::delete_session(c, &h))
            .await?;
    }
    Ok(([(header::SET_COOKIE, s.auth.cookie("", 0))], Json(json!({"ok": true}))).into_response())
}

#[derive(Deserialize)]
pub struct PasswordChange {
    old_password: String,
    new_password: String,
}

pub async fn change_password(
    State(s): State<ApiState>,
    headers: HeaderMap,
    PrivateJson(p): PrivateJson<PasswordChange>,
) -> Result<Response, ApiError> {
    let Some((user, hash)) = s.app.db.call(|c| genome_storage::auth::admin(c)).await? else {
        return Err(AppError::new(ErrorCode::Conflict).into());
    };
    if !auth::verify_password(&p.old_password, &hash) {
        return Err(AppError::new(ErrorCode::Forbidden)
            .with_messages("原密码错误", "Current password is wrong")
            .into());
    }
    let new_hash = auth::hash_password(&p.new_password)?;
    s.app
        .db
        .call(move |c| genome_storage::auth::set_admin(c, &user, &new_hash))
        .await?;
    start_session(&s, &headers).await
}

pub async fn list_sessions(State(s): State<ApiState>) -> ApiResult<Vec<genome_storage::auth::SessionInfo>> {
    Ok(Json(s.app.db.call(|c| genome_storage::auth::list_sessions(c)).await?))
}

pub async fn revoke_session(State(s): State<ApiState>, Path(prefix): Path<String>) -> ApiResult<Value> {
    let n = s
        .app
        .db
        .call(move |c| genome_storage::auth::delete_sessions_with_prefix(c, &prefix))
        .await?;
    Ok(Json(json!({"revoked": n})))
}

// ----------------------------------------------------------------- files

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LibraryCheck {}

pub async fn library_check(
    State(s): State<ApiState>,
    PrivateJson(_): PrivateJson<LibraryCheck>,
) -> ApiResult<genome_service::library::Overview> {
    Ok(Json(genome_service::library::check(&s.app).await?))
}

pub async fn dashboard(State(s): State<ApiState>) -> ApiResult<dashboard::Dashboard> {
    let mut snapshot = dashboard::get(&s.app).await?;
    snapshot.recent_jobs.iter_mut().for_each(jobs::public_job);
    Ok(Json(snapshot))
}

#[derive(Deserialize)]
pub struct FileListQuery {
    search: Option<String>,
    format: Option<String>,
    reference: Option<String>,
    sort: Option<String>,
    page: Option<u32>,
    page_size: Option<u32>,
}

// Keep GET compatible for older clients. The UI sends names in the body
// so that request URIs in browser and reverse-proxy logs contain no search.
pub async fn search_files(
    s: State<ApiState>,
    PrivateJson(q): PrivateJson<FileListQuery>,
) -> ApiResult<files::FilePage> {
    list_files(s, Query(q)).await
}

pub async fn list_files(State(s): State<ApiState>, Query(q): Query<FileListQuery>) -> ApiResult<files::FilePage> {
    if q.search.as_ref().is_some_and(|v| v.len() > 4096 || v.contains('\0')) {
        return Err(AppError::invalid("请检查搜索词", "Check the search text").into());
    }
    let q = genome_storage::files::FileQuery {
        search: q.search,
        format: q.format,
        reference: q.reference,
        sort: q.sort,
        page: q.page.unwrap_or(1),
        page_size: q.page_size.unwrap_or(50),
    };
    Ok(Json(files::list(&s.app, q).await?))
}

#[derive(Deserialize)]
pub struct RegisterReq {
    paths: Vec<String>,
}

pub async fn register_files(State(s): State<ApiState>, PrivateJson(r): PrivateJson<RegisterReq>) -> ApiResult<Value> {
    if r.paths.len() > 500 {
        return Err(AppError::invalid("一次最多登记 500 个文件", "At most 500 files per request").into());
    }
    let mut registered = Vec::new();
    let mut errors = Vec::new();
    for p in r.paths {
        match files::register(&s.app, &p, true).await {
            Ok(f) => registered.push(f),
            Err(e) => {
                errors.push(json!({"path": genome_core::paths::redact_path(std::path::Path::new(&p)), "error": e}))
            }
        }
    }
    Ok(Json(json!({"registered": registered, "errors": errors})))
}

pub async fn file_detail(State(s): State<ApiState>, Path(id): Path<String>) -> ApiResult<files::FileDetail> {
    Ok(Json(files::detail(&s.app, &id).await?))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FileHistoryQuery {
    role: Option<String>,
    page: Option<u32>,
}

pub async fn file_history(
    State(s): State<ApiState>,
    Path(id): Path<String>,
    q: Result<Query<FileHistoryQuery>, axum::extract::rejection::QueryRejection>,
) -> ApiResult<genome_storage::jobs::history::Page> {
    let Query(q) = q.map_err(|_| AppError::new(ErrorCode::InvalidInput))?;
    Ok(Json(
        jobs::file_history(&s.app, id, q.role.as_deref().unwrap_or("all"), q.page.unwrap_or(1)).await?,
    ))
}

pub async fn check_file(State(s): State<ApiState>, Path(id): Path<String>) -> ApiResult<genome_core::model::Job> {
    Ok(job_response(
        jobs::create(
            &s.app,
            jobs::CreateJobRequest {
                kind: genome_core::model::JobKind::Quickcheck,
                file_id: Some(id),
                ..Default::default()
            },
        )
        .await?,
    ))
}

pub async fn remove_file(State(s): State<ApiState>, Path(id): Path<String>) -> ApiResult<Value> {
    files::remove(&s.app, &id).await?;
    Ok(Json(
        json!({"ok": true, "note_zh": "仅从 GenomeDock 移除，原始文件不会删除", "note_en": "Removed from GenomeDock only; the original file was not deleted"}),
    ))
}

pub async fn coverage_options(State(s): State<ApiState>) -> ApiResult<Value> {
    Ok(Json(genome_service::genome::coverage::options(&s.app).await?))
}

pub async fn coverage_contigs(State(s): State<ApiState>, Path(id): Path<String>) -> ApiResult<Value> {
    Ok(Json(genome_service::genome::coverage::contigs(&s.app, &id).await?))
}

pub async fn coverage_gaps(
    State(s): State<ApiState>,
    Path(id): Path<String>,
    PrivateJson(req): PrivateJson<genome_service::genome::coverage::Region>,
) -> Result<Response, ApiError> {
    let data = genome_service::genome::coverage::inspect(&s.app, &id, req).await?;
    Ok(([(header::CACHE_CONTROL, "private, no-store")], Json(data)).into_response())
}

pub async fn year_review(
    State(s): State<ApiState>,
    PrivateJson(req): PrivateJson<dashboard::year::Request>,
) -> Result<Response, ApiError> {
    let data = dashboard::year::get(&s.app, req).await?;
    Ok(([(header::CACHE_CONTROL, "private, no-store")], Json(data)).into_response())
}

pub async fn genome_window(
    State(s): State<ApiState>,
    Path(id): Path<String>,
    PrivateJson(req): PrivateJson<genome_service::genome::Window>,
) -> Result<Response, ApiError> {
    let data = genome_service::genome::window(&s.app, &id, req).await?;
    Ok(([(header::CACHE_CONTROL, "private, no-store")], Json(data)).into_response())
}

pub async fn query_vcf(
    State(s): State<ApiState>,
    Path(id): Path<String>,
    PrivateJson(request): PrivateJson<genome_service::vcf::QueryRequest>,
) -> ApiResult<genome_service::vcf::QueryResult> {
    Ok(Json(genome_service::vcf::query(&s.app, &id, request).await?))
}

pub async fn match_file(
    State(s): State<ApiState>,
    Path(id): Path<String>,
) -> ApiResult<Vec<genome_core::model::FileReferenceMatch>> {
    Ok(Json(references::auto_match(&s.app, &id).await?))
}

#[derive(Deserialize)]
pub struct BindReq {
    reference_id: Option<String>,
}

pub async fn bind_reference(
    State(s): State<ApiState>,
    Path(id): Path<String>,
    PrivateJson(b): PrivateJson<BindReq>,
) -> ApiResult<Value> {
    references::bind(&s.app, &id, b.reference_id.as_deref()).await?;
    Ok(ok())
}

#[derive(Deserialize)]
pub struct BrowseQuery {
    path: Option<String>,
}

pub async fn browse_private(
    s: State<ApiState>,
    PrivateJson(q): PrivateJson<BrowseQuery>,
) -> ApiResult<files::DirListing> {
    browse(s, Query(q)).await
}

pub async fn browse(State(s): State<ApiState>, Query(q): Query<BrowseQuery>) -> ApiResult<files::DirListing> {
    Ok(Json(files::browse(&s.app, q.path.as_deref()).await?))
}

#[derive(Deserialize)]
pub struct DiscoverReq {
    path: String,
    max_depth: Option<usize>,
}

pub async fn discover(
    State(s): State<ApiState>,
    PrivateJson(d): PrivateJson<DiscoverReq>,
) -> ApiResult<Vec<files::DirEntry>> {
    Ok(Json(
        files::discover(&s.app, &d.path, d.max_depth.unwrap_or(3).min(8)).await?,
    ))
}

// ------------------------------------------------------------ references

pub async fn list_references(State(s): State<ApiState>) -> ApiResult<Vec<genome_core::model::ReferenceRecord>> {
    Ok(Json(references::list(&s.app).await?))
}

#[derive(Deserialize)]
pub struct CatalogQuery {
    live: Option<bool>,
}

pub async fn catalog(
    State(s): State<ApiState>,
    Query(q): Query<CatalogQuery>,
) -> ApiResult<Vec<references::CatalogEntry>> {
    Ok(Json(references::catalog(&s.app, q.live.unwrap_or(false)).await?))
}

pub async fn chain_list(State(s): State<ApiState>) -> ApiResult<Vec<Value>> {
    Ok(Json(genome_service::chains::list(&s.app)))
}
pub async fn chain_install(State(s): State<ApiState>, Path(id): Path<String>) -> ApiResult<Value> {
    Ok(Json(genome_service::chains::install(&s.app, &id).await?))
}
pub async fn gencode(State(s): State<ApiState>, Path(rid): Path<String>) -> ApiResult<Value> {
    Ok(Json(genome_service::genes::gencode::offer(&s.app, &rid).await?))
}
pub async fn frequencies(
    State(s): State<ApiState>,
    PrivateJson(q): PrivateJson<genome_service::genome::frequencies::Request>,
) -> Result<Response, ApiError> {
    let data = genome_service::genome::frequencies::handle(&s.app, q).await?;
    Ok(([(header::CACHE_CONTROL, "private, no-store")], Json(data)).into_response())
}
pub async fn height_models(
    State(s): State<ApiState>,
    PrivateJson(q): PrivateJson<genome_service::genome::height_models::Request>,
) -> Result<Response, ApiError> {
    let data = genome_service::genome::height_models::handle(&s.app, q).await?;
    Ok(([(header::CACHE_CONTROL, "private, no-store")], Json(data)).into_response())
}
pub async fn recombination(
    State(s): State<ApiState>,
    PrivateJson(q): PrivateJson<genome_service::genome::recombination::Request>,
) -> Result<Response, ApiError> {
    let data = genome_service::genome::recombination::handle(&s.app, q).await?;
    Ok(([(header::CACHE_CONTROL, "private, no-store")], Json(data)).into_response())
}
pub async fn profiles(
    State(s): State<ApiState>,
    PrivateJson(q): PrivateJson<genome_service::genome::personal::Request>,
) -> Result<Response, ApiError> {
    let data = genome_service::genome::personal::handle(&s.app, q).await?;
    Ok(([(header::CACHE_CONTROL, "private, no-store")], Json(data)).into_response())
}
pub async fn kinship(
    State(s): State<ApiState>,
    PrivateJson(q): PrivateJson<genome_service::genome::kinship::Request>,
) -> Result<Response, ApiError> {
    let data = genome_service::genome::kinship::compare(&s.app, q).await?;
    Ok(([(header::CACHE_CONTROL, "private, no-store")], Json(data)).into_response())
}
use genome_service::genome::kinship::chip;

fn chip_reply(result: genome_core::AppResult<Value>) -> Response {
    let mut response = match result {
        Ok(data) => Json(data).into_response(),
        Err(mut e) => {
            e.detail = None;
            e.job_id = None;
            ApiError::from(e).into_response()
        }
    };
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        axum::http::HeaderValue::from_static("private, no-store"),
    );
    response
}

pub async fn chip_preview(State(s): State<ApiState>, PrivateJson(q): PrivateJson<chip::Preview>) -> Response {
    chip_reply(chip::preview(&s.app, q).await)
}
pub async fn chip_compare(State(s): State<ApiState>, PrivateJson(q): PrivateJson<chip::Pair>) -> Response {
    chip_reply(chip::compare(&s.app, q).await)
}
pub async fn chip_control(State(s): State<ApiState>, PrivateJson(q): PrivateJson<chip::Control>) -> Response {
    chip_reply(chip::control(&s.app, q).await)
}
pub async fn chip_markers(State(s): State<ApiState>, PrivateJson(q): PrivateJson<chip::Markers>) -> Response {
    chip_reply(chip::markers(&s.app, q).await)
}

pub async fn gene_detail(
    State(s): State<ApiState>,
    PrivateJson(q): PrivateJson<genome_service::genome::explore::Gene>,
) -> Result<Response, ApiError> {
    let data = genome_service::genome::explore::gene_detail(&s.app, q).await?;
    Ok(([(header::CACHE_CONTROL, "private, no-store")], Json(data)).into_response())
}
pub async fn gene_variants(
    State(s): State<ApiState>,
    PrivateJson(q): PrivateJson<genome_service::genome::explore::Personal>,
) -> Result<Response, ApiError> {
    let data = genome_service::genome::explore::gene_variants(&s.app, q).await?;
    Ok(([(header::CACHE_CONTROL, "private, no-store")], Json(data)).into_response())
}
pub async fn density(
    State(s): State<ApiState>,
    PrivateJson(q): PrivateJson<genome_service::genome::explore::Density>,
) -> Result<Response, ApiError> {
    let data = genome_service::genome::explore::density(&s.app, q).await?;
    Ok(([(header::CACHE_CONTROL, "private, no-store")], Json(data)).into_response())
}
pub async fn tiles(
    State(s): State<ApiState>,
    PrivateJson(q): PrivateJson<genome_service::genome::explore::Tiles>,
) -> Result<Response, ApiError> {
    let data = genome_service::genome::explore::tiles(&s.app, q).await?;
    Ok(([(header::CACHE_CONTROL, "private, no-store")], Json(data)).into_response())
}
pub async fn gene_list(State(s): State<ApiState>) -> ApiResult<Vec<Value>> {
    Ok(Json(genome_service::genes::list(&s.app).await?))
}
pub async fn gene_remove(State(s): State<ApiState>, Path(id): Path<String>) -> ApiResult<Value> {
    genome_service::genes::remove(&s.app, &id)?;
    Ok(Json(json!({"removed":true})))
}
pub async fn gene_search(
    State(s): State<ApiState>,
    PrivateJson(req): PrivateJson<genome_service::genes::Search>,
) -> Result<Response, ApiError> {
    let data = genome_service::genes::search(&s.app, req).await?;
    Ok(([(header::CACHE_CONTROL, "private, no-store")], Json(data)).into_response())
}
pub async fn clinvar_list(State(s): State<ApiState>) -> ApiResult<Vec<Value>> {
    Ok(Json(genome_service::clinvar::list(&s.app).await?))
}
pub async fn clinvar_query(
    State(s): State<ApiState>,
    PrivateJson(q): PrivateJson<genome_service::clinvar::Lookup>,
) -> Result<Response, ApiError> {
    let data = genome_service::clinvar::lookup(&s.app, q).await?;
    Ok(([(header::CACHE_CONTROL, "private, no-store")], Json(data)).into_response())
}
pub async fn clinvar_region(
    State(s): State<ApiState>,
    PrivateJson(q): PrivateJson<genome_service::clinvar::Region>,
) -> Result<Response, ApiError> {
    let data = genome_service::clinvar::region(&s.app, q).await?;
    Ok(([(header::CACHE_CONTROL, "private, no-store")], Json(data)).into_response())
}
pub async fn clinvar_delete(State(s): State<ApiState>, Path(sha): Path<String>) -> ApiResult<Value> {
    genome_service::clinvar::remove(&s.app, &sha)?;
    Ok(ok())
}

pub async fn reference_versions(
    State(s): State<ApiState>,
    Path(id): Path<String>,
) -> ApiResult<Vec<genome_core::dictionary::Evidence>> {
    let rows = references::contigs(&s.app, &id).await?;
    let seqs: Vec<_> = rows
        .into_iter()
        .map(|r| genome_core::header::SequenceLine {
            name: r.name,
            length: r.length,
            md5: Some(r.md5),
            ..Default::default()
        })
        .collect();
    Ok(Json(genome_core::dictionary::identify(&seqs)))
}

pub async fn reference_contigs(
    State(s): State<ApiState>,
    Path(id): Path<String>,
) -> ApiResult<Vec<genome_core::fasta::ContigDigest>> {
    Ok(Json(references::contigs(&s.app, &id).await?))
}

#[derive(Deserialize)]
pub struct ImportReq {
    path: String,
    name: Option<String>,
}

pub async fn import_reference(State(s): State<ApiState>, PrivateJson(r): PrivateJson<ImportReq>) -> ApiResult<Value> {
    let (reference, mut job) = references::import(
        &s.app,
        references::ImportSource {
            path: r.path.into(),
            name: r.name.filter(|n| !n.trim().is_empty()),
            check_policy: true,
            ..Default::default()
        },
    )
    .await
    .map_err(|e| AppError::new(e.code))?;
    jobs::public_job(&mut job);
    Ok(Json(json!({"reference": reference, "job": job})))
}

#[derive(Deserialize)]
pub struct DownloadRefReq {
    resource_id: String,
    #[serde(default)]
    force_http: bool,
    #[serde(default)]
    allow_reference_bt: bool,
    client_request_id: Option<String>,
}

pub async fn download_reference(
    State(s): State<ApiState>,
    PrivateJson(r): PrivateJson<DownloadRefReq>,
) -> ApiResult<genome_core::model::DownloadRecord> {
    Ok(Json(
        downloads::add(
            &s.app,
            downloads::AddRequest {
                resource_id: Some(r.resource_id),
                force_http: r.force_http,
                allow_reference_bt: r.allow_reference_bt,
                client_request_id: r.client_request_id,
                ..Default::default()
            },
        )
        .await?,
    ))
}

#[derive(Deserialize)]
pub struct MatchReq {
    file_id: String,
    reference_id: String,
}

pub async fn match_reference(
    State(s): State<ApiState>,
    PrivateJson(m): PrivateJson<MatchReq>,
) -> ApiResult<genome_core::reference::MatchReport> {
    Ok(Json(references::match_one(&s.app, &m.file_id, &m.reference_id).await?))
}

pub async fn delete_reference(State(s): State<ApiState>, Path(id): Path<String>) -> ApiResult<Value> {
    references::delete(&s.app, &id).await?;
    Ok(Json(
        json!({"ok": true, "note_zh": "仅删除参考库登记，FASTA 文件保留在磁盘上", "note_en": "Registration removed; the FASTA file stays on disk"}),
    ))
}

// ------------------------------------------------------------------- jobs

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InstrumentPreview {
    directory: String,
}

pub async fn preview_instrument(
    State(s): State<ApiState>,
    PrivateJson(r): PrivateJson<InstrumentPreview>,
) -> ApiResult<Value> {
    Ok(Json(jobs::preview_instrument(&s.app, r.directory).await?))
}

fn job_response(mut job: genome_core::model::Job) -> Json<genome_core::model::Job> {
    jobs::public_job(&mut job);
    Json(job)
}

pub async fn archive_path(State(s): State<ApiState>, Path(id): Path<String>) -> ApiResult<Value> {
    Ok(Json(json!({"path":jobs::archive_path(&s.app,&id).await?})))
}

pub async fn archive_inspection(State(s): State<ApiState>, Path(id): Path<String>) -> ApiResult<Value> {
    Ok(Json(jobs::archive_inspection(&s.app, &id).await?))
}

pub async fn archive_space(
    State(s): State<ApiState>,
    PrivateJson(request): PrivateJson<jobs::ArchiveSpaceRequest>,
) -> ApiResult<jobs::ArchiveSpace> {
    Ok(Json(jobs::archive_space(&s.app, request).await?))
}

pub async fn create_job(
    State(s): State<ApiState>,
    PrivateJson(r): PrivateJson<jobs::CreateJobRequest>,
) -> ApiResult<genome_core::model::Job> {
    let import = r.kind == genome_core::model::JobKind::ReferenceImport;
    let job = jobs::create(&s.app, r)
        .await
        .map_err(|e| if import { AppError::new(e.code) } else { e })?;
    Ok(job_response(job))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JobLookup {
    client_request_id: String,
}

pub async fn lookup_job(
    State(s): State<ApiState>,
    PrivateJson(q): PrivateJson<JobLookup>,
) -> ApiResult<genome_core::model::Job> {
    Ok(job_response(
        jobs::lookup_reads_zip(&s.app, &q.client_request_id).await?,
    ))
}

#[derive(Deserialize)]
pub struct JobListQuery {
    group: Option<String>,
    page: Option<u32>,
    page_size: Option<u32>,
}

pub async fn list_jobs(State(s): State<ApiState>, Query(q): Query<JobListQuery>) -> ApiResult<Value> {
    let (mut items, total) = jobs::list(
        &s.app,
        q.group.as_deref().unwrap_or("all"),
        q.page.unwrap_or(1),
        q.page_size.unwrap_or(50),
    )
    .await?;
    items.iter_mut().for_each(jobs::public_job);
    Ok(Json(json!({"items": items, "total": total})))
}

pub async fn get_job(State(s): State<ApiState>, Path(id): Path<String>) -> ApiResult<genome_core::model::Job> {
    Ok(job_response(jobs::get(&s.app, &id).await?))
}

pub async fn job_events(
    State(s): State<ApiState>,
    Path(id): Path<String>,
) -> ApiResult<Vec<genome_core::model::JobEvent>> {
    let mut events = jobs::events(&s.app, &id).await?;
    use genome_core::model::JobKind;
    if !events.is_empty()
        && matches!(
            jobs::get(&s.app, &id).await?.kind,
            JobKind::ReferenceImport | JobKind::Sha256 | JobKind::Quickcheck
        )
    {
        for event in &mut events {
            event.detail = None;
        }
    }
    Ok(Json(events))
}

pub async fn cancel_job(State(s): State<ApiState>, Path(id): Path<String>) -> ApiResult<genome_core::model::Job> {
    Ok(job_response(jobs::cancel(&s.app, &id).await?))
}

pub async fn discard_checkpoint(State(s): State<ApiState>, Path(id): Path<String>) -> ApiResult<Value> {
    jobs::discard(&s.app, &id).await?;
    Ok(Json(json!({"ok":true})))
}

pub async fn retry_job(State(s): State<ApiState>, Path(id): Path<String>) -> ApiResult<genome_core::model::Job> {
    match jobs::retry(&s.app, &id).await {
        Ok(job) => Ok(job_response(job)),
        Err(e) => {
            // A failed retry can expose the stored source via a path-policy error.
            let original = jobs::get(&s.app, &id).await?;
            if original.kind == genome_core::model::JobKind::ReferenceImport {
                return Err(AppError::new(e.code).into());
            }
            Err(e.into())
        }
    }
}

// -------------------------------------------------------------- downloads

#[derive(Deserialize)]
pub struct GroupQuery {
    group: Option<String>,
}

pub async fn list_downloads(
    State(s): State<ApiState>,
    Query(q): Query<GroupQuery>,
) -> ApiResult<downloads::DownloadsView> {
    Ok(Json(
        downloads::view(&s.app, q.group.as_deref().unwrap_or("all")).await?,
    ))
}

pub async fn add_download(
    State(s): State<ApiState>,
    PrivateJson(r): PrivateJson<downloads::AddRequest>,
) -> ApiResult<genome_core::model::DownloadRecord> {
    Ok(Json(downloads::add(&s.app, r).await?))
}

pub async fn pause_download(
    State(s): State<ApiState>,
    Path(id): Path<String>,
) -> ApiResult<genome_core::model::DownloadRecord> {
    Ok(Json(downloads::pause(&s.app, &id).await?))
}

pub async fn resume_download(
    State(s): State<ApiState>,
    Path(id): Path<String>,
) -> ApiResult<genome_core::model::DownloadRecord> {
    Ok(Json(downloads::resume(&s.app, &id).await?))
}

#[derive(Deserialize)]
pub struct RemoveQuery {
    delete_files: Option<bool>,
}

pub async fn remove_download(
    State(s): State<ApiState>,
    Path(id): Path<String>,
    Query(q): Query<RemoveQuery>,
) -> ApiResult<Value> {
    downloads::remove(&s.app, &id, q.delete_files.unwrap_or(false)).await?;
    Ok(ok())
}

pub async fn quota_today(State(s): State<ApiState>) -> ApiResult<genome_download::quota::QuotaStatus> {
    Ok(Json(downloads::quota_today(&s.app).await?))
}

#[derive(Deserialize)]
pub struct ThunderReq {
    url: String,
}

pub async fn thunder_link(State(s): State<ApiState>, PrivateJson(t): PrivateJson<ThunderReq>) -> ApiResult<Value> {
    let _permit = s.app.online().await?;
    genome_download::url_guard::classify(&t.url)
        .map_err(|e| AppError::invalid("链接格式不受支持", "Unsupported link").with_detail(e))?;
    Ok(Json(json!({"link": downloads::thunder_link(t.url.trim())})))
}

// --------------------------------------------------------------- settings

pub async fn get_settings_general(State(s): State<ApiState>) -> ApiResult<GeneralSettings> {
    Ok(Json(s.app.get_setting::<GeneralSettings>(KEY_GENERAL).await?))
}

pub async fn get_settings_performance(State(s): State<ApiState>) -> ApiResult<PerformanceSettings> {
    Ok(Json(s.app.get_setting::<PerformanceSettings>(KEY_PERFORMANCE).await?))
}

pub async fn get_settings_downloads(State(s): State<ApiState>) -> ApiResult<DownloadSettings> {
    Ok(Json(s.app.get_setting::<DownloadSettings>(KEY_DOWNLOADS).await?))
}

pub async fn get_settings_storage(State(s): State<ApiState>) -> ApiResult<StorageSettings> {
    Ok(Json(s.app.get_setting::<StorageSettings>(KEY_STORAGE).await?))
}

fn json_body<T>(payload: Result<Json<T>, JsonRejection>) -> Result<T, ApiError> {
    payload
        .map(|Json(v)| v)
        .map_err(|_| ApiError(AppError::invalid("设置格式无效", "Invalid settings")))
}

pub async fn put_settings_general(
    State(s): State<ApiState>,
    payload: Result<Json<GeneralSettings>, JsonRejection>,
) -> ApiResult<Value> {
    let g = json_body(payload)?;
    if !matches!(g.language.as_str(), "zh-CN" | "en") || !matches!(g.theme.as_str(), "light" | "dark" | "system") {
        return Err(AppError::invalid("语言或主题无效", "Invalid language or theme").into());
    }
    s.app.put_setting(KEY_GENERAL, g).await?;
    Ok(ok())
}

pub async fn put_settings_performance(
    State(s): State<ApiState>,
    payload: Result<Json<PerformanceSettings>, JsonRejection>,
) -> ApiResult<Value> {
    let p = json_body(payload)?;
    if !(1..=16).contains(&p.cpu_jobs) || !(1..=16).contains(&p.io_jobs) || p.threads > 256 {
        return Err(AppError::invalid("性能设置超出范围", "Performance settings out of range").into());
    }
    s.app.jobs.update_limits(p.cpu_jobs, p.io_jobs);
    s.app.put_setting(KEY_PERFORMANCE, p).await?;
    Ok(ok())
}

pub async fn put_settings_downloads(
    State(s): State<ApiState>,
    payload: Result<Json<DownloadSettings>, JsonRejection>,
) -> ApiResult<Value> {
    let d = json_body(payload)?;
    if d.max_concurrent == 0 || d.max_concurrent > 16 || d.seed_ratio < 0.0 {
        return Err(AppError::invalid("下载设置超出范围", "Download settings out of range").into());
    }
    downloads::apply_settings(&s.app, &d).await?;
    Ok(ok())
}

pub async fn put_settings_storage(
    State(s): State<ApiState>,
    payload: Result<Json<StorageSettings>, JsonRejection>,
) -> ApiResult<Value> {
    let st = json_body(payload)?;
    if !st.output_dir.trim().is_empty() {
        let p = s
            .app
            .policy
            .check_existing(std::path::Path::new(st.output_dir.trim()))?;
        if !p.is_dir() {
            return Err(AppError::invalid("输出目录不是文件夹", "Output directory is not a folder").into());
        }
    }
    if !st.temp_dir.trim().is_empty() {
        let p = s.app.policy.check_existing(std::path::Path::new(st.temp_dir.trim()))?;
        if !p.is_dir() {
            return Err(AppError::invalid("临时目录不是文件夹", "Temporary directory is not a folder").into());
        }
    }
    if !st.public_dir.trim().is_empty() {
        if s.app.cfg.mode != genome_service::config::Mode::Desktop {
            return Err(AppError::invalid(
                "服务端模式下公共资源目录由启动参数配置",
                "In server mode, the public resources directory is set by startup options",
            )
            .into());
        }
        let p = std::path::Path::new(st.public_dir.trim());
        if !p.is_absolute() {
            return Err(AppError::invalid(
                "公共资源目录必须是绝对路径",
                "Public resources directory must be an absolute path",
            )
            .into());
        }
        if p.exists() && !p.is_dir() {
            return Err(
                AppError::invalid("公共资源目录不是文件夹", "Public resources directory is not a folder").into(),
            );
        }
        if !p.exists() {
            std::fs::create_dir_all(p).map_err(AppError::from)?;
        }
    }
    s.app.put_setting(KEY_STORAGE, st).await?;
    Ok(ok())
}

pub async fn engines(State(s): State<ApiState>) -> ApiResult<genome_service::EngineSet> {
    Ok(Json(s.app.engines.read().await.clone()))
}

pub async fn reprobe(State(s): State<ApiState>) -> ApiResult<genome_service::EngineSet> {
    Ok(Json(s.app.reprobe_engines().await?))
}

pub async fn monitor(State(s): State<ApiState>) -> ApiResult<Value> {
    Ok(Json(
        json!({"active": s.app.jobs.running() > 0, "samples": s.app.monitor.history()}),
    ))
}

// ------------------------------------------------------------- usage stats

#[derive(Deserialize)]
pub struct OfflineChoice {
    enabled: bool,
}
pub async fn offline_set(
    State(s): State<ApiState>,
    PrivateJson(choice): PrivateJson<OfflineChoice>,
) -> ApiResult<usage::UsageStatus> {
    let app = s.app.clone();
    Ok(Json(
        tokio::spawn(async move { app.set_offline(choice.enabled).await })
            .await
            .map_err(AppError::internal)??,
    ))
}

pub async fn usage_status(State(s): State<ApiState>) -> ApiResult<usage::UsageStatus> {
    Ok(Json(usage::status(&s.app).await?))
}

#[derive(Deserialize)]
pub struct UsageSet {
    enabled: Option<bool>,
    rpc_nodes: Option<Vec<String>>,
}

pub async fn usage_set(
    State(s): State<ApiState>,
    PrivateJson(u): PrivateJson<UsageSet>,
) -> ApiResult<usage::UsageStatus> {
    if let Some(nodes) = u.rpc_nodes {
        usage::set_nodes(&s.app, &nodes).await?;
    }
    if let Some(enabled) = u.enabled {
        usage::set_enabled(&s.app, enabled).await?;
    }
    Ok(Json(usage::status(&s.app).await?))
}

pub async fn usage_refresh(State(s): State<ApiState>) -> ApiResult<usage::UsageStatus> {
    Ok(Json(usage::refresh(&s.app).await?))
}

pub async fn usage_discover(State(s): State<ApiState>) -> ApiResult<usage::UsageStatus> {
    usage::discover(&s.app, true).await?;
    Ok(Json(usage::refresh(&s.app).await?))
}

// -------------------------------------------------------------- onboarding

pub async fn onboarding(State(s): State<ApiState>) -> ApiResult<Value> {
    let o: OnboardingState = s.app.get_setting(KEY_ONBOARDING).await?;
    let u = usage::status(&s.app).await?;
    let space = genome_service::volume_space(&s.app.cfg.data_dir);
    Ok(Json(json!({
        "completed": o.completed,
        "mode": s.app.cfg.mode,
        "data_dir": s.app.cfg.data_dir,
        "public_dir": s.app.cfg.public_dir,
        "allowed_roots": s.app.cfg.allowed_roots,
        "volume_total": space.map(|x| x.0),
        "volume_available": space.map(|x| x.1),
        "engines": *s.app.engines.read().await,
        "nkn_address": u.address,
        "usage_stats_enabled": u.enabled,
    })))
}

#[derive(Deserialize)]
pub struct OnboardingDone {
    usage_stats_enabled: bool,
    language: Option<String>,
    theme: Option<String>,
}

pub async fn onboarding_complete(
    State(s): State<ApiState>,
    PrivateJson(d): PrivateJson<OnboardingDone>,
) -> ApiResult<Value> {
    let mut g: GeneralSettings = s.app.get_setting(KEY_GENERAL).await?;
    if let Some(l) = d.language.filter(|l| matches!(l.as_str(), "zh-CN" | "en")) {
        g.language = l;
    }
    if let Some(t) = d.theme.filter(|t| matches!(t.as_str(), "light" | "dark" | "system")) {
        g.theme = t;
    }
    s.app.put_setting(KEY_GENERAL, g).await?;
    // Mark onboarding done first: the first NKN check-in waits for it.
    s.app
        .put_setting(
            KEY_ONBOARDING,
            OnboardingState {
                completed: true,
                completed_at: Some(genome_service::now()),
            },
        )
        .await?;
    usage::set_enabled(&s.app, d.usage_stats_enabled).await?;
    Ok(ok())
}

// ------------------------------------------------------------------- SSE

// Validate each NAS session again before sending an event. An idle stream
// also closes promptly after logout, expiry or revocation in another tab.
// No session identifier is sent to the browser. The regular reconnect must
// pass the HTTP guard again. Desktop bearer sessions have no cookie row.
fn event_stream(
    rx: BroadcastStream<genome_service::events::Event>,
    session: Option<(genome_storage::Db, String)>,
    idle: std::time::Duration,
) -> impl Stream<Item = Result<SseEvent, Infallible>> {
    futures_util::stream::unfold((rx, session), move |(mut rx, session)| async move {
        loop {
            let next = if session.is_some() {
                tokio::time::timeout(idle, rx.next()).await.ok()
            } else {
                Some(rx.next().await)
            };
            if let Some((db, h)) = &session {
                let h = h.clone();
                if !db
                    .call(move |c| genome_storage::auth::session_active(c, &h))
                    .await
                    .unwrap_or(false)
                {
                    return None;
                }
            }
            let Some(item) = next else { continue };
            // A lagged client needs an authoritative snapshot. End the
            // stream and let its normal reconnect trigger a refresh.
            let mut e = item?.ok()?;
            if let genome_service::events::Event::JobUpdated(job) = &mut e {
                jobs::public_job(job);
            }
            if let Ok(event) = SseEvent::default().event(e.name()).json_data(&e) {
                return Some((Ok(event), (rx, session)));
            }
        }
    })
}

pub async fn events(State(s): State<ApiState>, req: Request) -> Result<Response, ApiError> {
    let session = match &s.auth {
        AuthMode::Token(_) => None,
        AuthMode::Session(_) => {
            let token = session_token(&req).ok_or_else(|| AppError::new(ErrorCode::Unauthorized))?;
            Some((s.app.db.clone(), auth::token_hash(&token)))
        }
    };
    let stream = event_stream(
        BroadcastStream::new(s.app.subscribe()),
        session,
        std::time::Duration::from_secs(10),
    );
    Ok(Sse::new(stream).keep_alive(KeepAlive::default()).into_response())
}

// ------------------------------------------------------------ tools & store

pub async fn tools_catalog(State(s): State<ApiState>) -> ApiResult<tools::ToolCatalogView> {
    Ok(Json(tools::catalog(&s.app).await))
}

pub async fn install_tool(State(s): State<ApiState>, Path(id): Path<String>) -> ApiResult<genome_core::model::Job> {
    Ok(Json(tools::install(&s.app, &id).await?))
}

pub async fn uninstall_tool(State(s): State<ApiState>, Path(id): Path<String>) -> ApiResult<Value> {
    tools::uninstall(&s.app, &id).await?;
    Ok(ok())
}

pub async fn run_tool(
    State(s): State<ApiState>,
    Path(id): Path<String>,
    PrivateJson(req): PrivateJson<tools::RunToolRequest>,
) -> ApiResult<genome_core::model::Job> {
    Ok(Json(tools::run(&s.app, &id, req).await?))
}

// ---------------------------------------------------------------- workflows

pub async fn genome_preview(
    State(s): State<ApiState>,
    PrivateJson(req): PrivateJson<workflows::StartWorkflowRequest>,
) -> ApiResult<Value> {
    Ok(Json(genome_service::genome::preview(&s.app, &req).await?))
}

pub async fn workflow_templates() -> ApiResult<Vec<workflows::WorkflowTemplate>> {
    Ok(Json(workflows::templates()))
}

pub async fn list_workflows(State(s): State<ApiState>) -> ApiResult<Vec<genome_core::model::WorkflowRecord>> {
    Ok(Json(workflows::list(&s.app).await?))
}

pub async fn start_workflow(
    State(s): State<ApiState>,
    PrivateJson(req): PrivateJson<workflows::StartWorkflowRequest>,
) -> ApiResult<genome_core::model::WorkflowRecord> {
    Ok(Json(workflows::start(&s.app, req).await?))
}

pub async fn get_workflow(
    State(s): State<ApiState>,
    Path(id): Path<String>,
) -> ApiResult<genome_core::model::WorkflowRecord> {
    Ok(Json(workflows::get(&s.app, &id).await?))
}

pub async fn cancel_workflow(
    State(s): State<ApiState>,
    Path(id): Path<String>,
) -> ApiResult<genome_core::model::WorkflowRecord> {
    Ok(Json(workflows::cancel(&s.app, &id).await?))
}

pub async fn resume_workflow(
    State(s): State<ApiState>,
    Path(id): Path<String>,
) -> ApiResult<genome_core::model::WorkflowRecord> {
    Ok(Json(workflows::resume(&s.app, &id).await?))
}

// ------------------------------------------------------------- HTML reports

pub async fn job_reports(
    State(s): State<ApiState>,
    Path(id): Path<String>,
) -> ApiResult<Vec<genome_core::model::JobReportRecord>> {
    Ok(Json(reports::list_for_job(&s.app, &id).await?))
}

pub async fn report_content(State(s): State<ApiState>, Path(id): Path<String>) -> Result<Response, ApiError> {
    let (_name, bytes) = reports::read_content(&s.app, &id).await?;
    Ok((
        [
            (header::CONTENT_TYPE, "text/plain; charset=utf-8"),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
            (header::CACHE_CONTROL, "no-store"),
            (
                header::CONTENT_SECURITY_POLICY,
                "sandbox; default-src 'none'; frame-ancestors 'none'",
            ),
        ],
        bytes,
    )
        .into_response())
}

#[cfg(test)]
mod event_tests {
    use super::*;
    use genome_service::events::Event;
    use genome_storage::auth::{create_session, delete_session};
    use std::time::Duration;

    #[tokio::test]
    async fn session_revocation_stops_queued_events_and_idle_streams() {
        let db = genome_storage::Db::open_in_memory().unwrap();
        db.with(|c| create_session(c, "synthetic", "2999-01-01T00:00:00Z", None))
            .unwrap();
        let (tx, _) = tokio::sync::broadcast::channel(8);
        let subscribe = || {
            Box::pin(event_stream(
                BroadcastStream::new(tx.subscribe()),
                Some((db.clone(), "synthetic".into())),
                Duration::from_millis(10),
            ))
        };
        let mut lagged = subscribe();
        for _ in 0..12 {
            tx.send(Event::FilesChanged).unwrap();
        }
        assert!(lagged.next().await.is_none());
        let mut active = subscribe();
        let mut desktop = Box::pin(event_stream(
            BroadcastStream::new(tx.subscribe()),
            None,
            Duration::from_secs(1),
        ));
        tx.send(Event::FilesChanged).unwrap();
        assert!(active.next().await.is_some());
        assert!(desktop.next().await.is_some());
        tx.send(Event::ReferencesChanged).unwrap();
        let mut idle = subscribe();
        db.with(|c| delete_session(c, "synthetic")).unwrap();
        assert!(tokio::time::timeout(Duration::from_secs(2), active.next())
            .await
            .unwrap()
            .is_none());
        assert!(tokio::time::timeout(Duration::from_secs(2), idle.next())
            .await
            .unwrap()
            .is_none());
        assert!(desktop.next().await.is_some());
    }
}
