// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Viper-Boss and GenomeDock contributors

//! On-demand bioinformatics tool store and schema-driven plugin execution.

use crate::events::Event;
use crate::jobs::{self, CreateJobRequest, Ctx, FResult, Fail};
use crate::settings::{StorageSettings, KEY_STORAGE};
use crate::App;
use futures_util::StreamExt;
use genome_core::model::{Job, JobKind, ProgressKind};
use genome_core::paths::redact_path;
use genome_core::{AppError, AppResult, ErrorCode};
use genome_tools::adapter::{AdapterContext, AdapterInput, ToolDescriptor};
use genome_tools::backend::{BackendStatus, ToolTier};
use genome_tools::engine::EngineInfo;
use genome_tools::manifest::{self, ToolPackage};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

#[derive(Debug, Clone, Serialize)]
pub struct RuntimeItem {
    pub package: ToolPackage,
    pub available_for_platform: bool,
    pub size_mb: Option<u32>,
    pub engine: Option<EngineInfo>,
    pub managed_installed: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct ToolCatalogItem {
    pub descriptor: ToolDescriptor,
    pub package: ToolPackage,
    pub available_for_platform: bool,
    pub size_mb: Option<u32>,
    pub engine: Option<EngineInfo>,
    pub managed_installed: bool,
    pub runtime_ready: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct ToolCatalogView {
    pub platform: &'static str,
    pub managed_dir: String,
    pub backends: BackendStatus,
    pub runtimes: Vec<RuntimeItem>,
    pub tools: Vec<ToolCatalogItem>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct RunToolRequest {
    pub file_id: String,
    pub second_file_id: Option<String>,
    pub output_dir: Option<String>,
    pub params: Value,
    pub threads: Option<u32>,
    pub client_request_id: Option<String>,
}

fn is_managed_dir_present(app: &App, pkg_id: &str) -> bool {
    genome_tools::engine::managed_active_dir(&app.cfg.managed_engines_dir(), pkg_id).is_some()
}

pub async fn catalog(app: &App) -> ToolCatalogView {
    let m = manifest::load();
    let backends = app.backends.read().await.clone();
    let dyn_e = app.dynamic_engines.read().await.clone();
    let plat = manifest::current_platform();
    let java_ok = backends.jvm.as_ref().is_some_and(|j| j.ok);
    let uv_ok = backends.python_uv.as_ref().is_some_and(|u| u.ok);

    let mut runtimes = Vec::new();
    for pkg in m.packages.iter().filter(|p| p.kind == "runtime") {
        let art = pkg.artifact_for_platform(plat);
        runtimes.push(RuntimeItem {
            managed_installed: is_managed_dir_present(app, &pkg.id),
            available_for_platform: art.is_some(),
            size_mb: art.map(|a| a.size_mb),
            engine: dyn_e.get(&pkg.id).cloned(),
            package: pkg.clone(),
        });
    }

    let mut tools = Vec::new();
    for desc in app.adapters.descriptors() {
        let Some(pkg) = m.packages.iter().find(|p| p.id == desc.package_id) else {
            continue;
        };
        let art = pkg.artifact_for_platform(plat);
        let runtime_ready = match pkg.requires_runtime.as_deref() {
            Some("jre21") => java_ok,
            Some("uv") => uv_ok,
            _ => true,
        };
        tools.push(ToolCatalogItem {
            descriptor: desc,
            managed_installed: is_managed_dir_present(app, &pkg.id),
            available_for_platform: art.is_some(),
            size_mb: art.map(|a| a.size_mb),
            engine: dyn_e.get(&pkg.id).cloned(),
            runtime_ready,
            package: pkg.clone(),
        });
    }

    ToolCatalogView {
        platform: plat,
        managed_dir: redact_path(&app.cfg.managed_engines_dir()),
        backends,
        runtimes,
        tools,
    }
}

pub async fn install(app: &Arc<App>, pkg_id: &str) -> AppResult<Job> {
    let pkg = manifest::find_package(pkg_id).ok_or_else(AppError::not_found)?;
    if pkg.artifact_for_current_platform().is_none() {
        return Err(AppError::invalid(
            format!(
                "当前平台（{}）暂未提供 {} 的官方一键安装包；可放在 PATH 或通过 GENOMEDOCK_{} 指定路径",
                manifest::current_platform(),
                pkg.name,
                pkg.binary_name.to_ascii_uppercase()
            ),
            format!(
                "No one-click official build of {} is listed for {}; place it on PATH or set GENOMEDOCK_{}",
                pkg.name,
                manifest::current_platform(),
                pkg.binary_name.to_ascii_uppercase()
            ),
        ));
    }
    jobs::create(
        app,
        CreateJobRequest {
            kind: JobKind::ToolInstall,
            tool_id: Some(pkg.id),
            ..Default::default()
        },
    )
    .await
}

pub async fn uninstall(app: &App, pkg_id: &str) -> AppResult<()> {
    let lock = app.tool_lock.write().await;
    let _ = manifest::find_package(pkg_id).ok_or_else(AppError::not_found)?;
    let root = genome_core::paths::canonical(&app.cfg.managed_engines_dir())?;
    let target = root.join(pkg_id);
    if !target.exists() {
        return Ok(());
    }
    let canon = genome_core::paths::canonical(&target)?;
    if canon != target || target.is_symlink() {
        return Err(AppError::new(ErrorCode::PathForbidden));
    }
    std::fs::remove_dir_all(&canon)?;
    app.reprobe_locked(&lock).await;
    Ok(())
}

pub async fn run(app: &Arc<App>, tool_id: &str, req: RunToolRequest) -> AppResult<Job> {
    let adapter = app.adapters.get(tool_id).ok_or_else(AppError::not_found)?;
    let desc = adapter.descriptor();
    let f = crate::files::get(app, &req.file_id).await?;
    if !f.exists {
        return Err(AppError::new(ErrorCode::NotFound)
            .with_messages("输入文件已不存在或无法访问", "The input file no longer exists"));
    }
    let second = match req.second_file_id.as_deref().filter(|s| !s.trim().is_empty()) {
        Some(sid) => {
            let sf = crate::files::get(app, sid).await?;
            if !sf.exists {
                return Err(AppError::new(ErrorCode::NotFound)
                    .with_messages("第二个输入文件已不存在", "The second input file no longer exists"));
            }
            Some(sf)
        }
        None => None,
    };
    if let Some(spec) = &desc.second_input {
        if spec.required && second.is_none() {
            return Err(AppError::invalid(
                "缺少必需的第二个输入文件",
                "Missing required second input file",
            ));
        }
        if let Some(sf) = &second {
            if !spec.formats.iter().any(|x| x == sf.format.as_str()) {
                return Err(AppError::new(ErrorCode::FormatUnsupported).with_detail(sf.format.as_str()));
            }
        }
    }
    let storage: StorageSettings = app.get_setting(KEY_STORAGE).await?;
    let out_dir = req
        .output_dir
        .clone()
        .filter(|d| !d.trim().is_empty())
        .or_else(|| (!storage.output_dir.is_empty()).then(|| storage.output_dir.clone()))
        .unwrap_or_else(|| {
            Path::new(&f.path)
                .parent()
                .map(|p| p.to_string_lossy().to_string())
                .unwrap_or_default()
        });
    let out_dir = app.policy.check_existing(Path::new(&out_dir))?;
    if !out_dir.is_dir() {
        return Err(AppError::invalid(
            "输出目录不是文件夹",
            "Output directory is not a folder",
        ));
    }

    let dyn_e = app.dynamic_engines.read().await;
    let Some(eng) = dyn_e.get(&desc.package_id).filter(|e| e.ok).cloned() else {
        return Err(AppError::new(ErrorCode::EngineNotFound).with_detail(desc.package_id));
    };
    drop(dyn_e);
    if desc.tier == ToolTier::Jvm {
        let b = app.backends.read().await;
        if !b.jvm.as_ref().is_some_and(|j| j.ok) {
            return Err(AppError::new(ErrorCode::EngineNotFound).with_detail("jre21"));
        }
    }

    let params = if req.params.is_null() {
        json!({})
    } else {
        req.params.clone()
    };
    let ai = AdapterInput {
        input_path: PathBuf::from(&f.path),
        input_name: f.display_name.clone(),
        input_format: f.format.as_str().to_string(),
        second_input_path: second.as_ref().map(|s| PathBuf::from(&s.path)),
        second_input_name: second.as_ref().map(|s| s.display_name.clone()),
        output_dir: out_dir.clone(),
        job_short_id: "validate".into(),
        threads: req.threads.unwrap_or(1),
    };
    adapter
        .validate(&ai, &params)
        .map_err(|e| AppError::invalid(format!("工具参数无效：{e}"), format!("Invalid tool parameters: {e}")))?;

    // Check engine exists in case caller raced with uninstall
    let _ = eng;
    jobs::create(
        app,
        CreateJobRequest {
            kind: JobKind::ToolRun,
            file_id: Some(req.file_id),
            second_file_id: req.second_file_id.filter(|s| !s.trim().is_empty()),
            output_dir: Some(out_dir.to_string_lossy().to_string()),
            threads: req.threads,
            tool_id: Some(tool_id.to_string()),
            tool_params: Some(params),
            client_request_id: req.client_request_id,
            ..Default::default()
        },
    )
    .await
}

async fn download_and_install_pkg(ctx: &Ctx, pkg: &ToolPackage) -> FResult<Value> {
    let art = pkg
        .artifact_for_current_platform()
        .ok_or_else(|| AppError::invalid("当前平台无可用安装包", "No artifact for current platform"))?;
    let managed = ctx.app.cfg.managed_engines_dir();
    let pkg_dir = managed.join(&pkg.id);
    std::fs::create_dir_all(&pkg_dir).map_err(AppError::from)?;
    if managed.is_symlink() || pkg_dir.is_symlink() {
        return Err(AppError::new(ErrorCode::PathForbidden).into());
    }
    let stage = pkg_dir.join(format!(".{}.part", ctx.job.id));
    std::fs::create_dir(&stage).map_err(AppError::from)?;
    ctx.track_dir(&stage);
    let archive_part = stage.join("archive");
    let extract_part = stage.join("extracted");
    ctx.stage(&format!("downloading:{}", pkg.id), ProgressKind::Exact, Some(0.0))
        .await;
    let client = reqwest::Client::builder()
        .https_only(true)
        .timeout(Duration::from_secs(600))
        .user_agent(format!("GenomeDock/{}", genome_core::VERSION))
        .build()
        .map_err(|e| AppError::new(ErrorCode::EngineFailed).with_detail(e.to_string()))?;
    let resp =
        tokio::select! {_ = ctx.cancel.cancelled()=>return Err(Fail::Cancelled), r=client.get(&art.url).send()=>r}
            .map_err(|e| AppError::new(ErrorCode::EngineFailed).with_detail(e.to_string()))?
            .error_for_status()
            .map_err(|e| AppError::new(ErrorCode::EngineFailed).with_detail(e.to_string()))?;
    let total = resp.content_length().unwrap_or(0);
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&archive_part)
        .map_err(AppError::from)?;
    let mut sha = sha2::Sha256::new();

    let mut done = 0u64;
    let mut last_report = std::time::Instant::now();
    let mut stream = resp.bytes_stream();
    use sha2::Digest;
    while let Some(chunk) = tokio::select! {_=ctx.cancel.cancelled()=>return Err(Fail::Cancelled),r=stream.next()=>r} {
        ctx.check_cancel()?;
        let bytes = chunk.map_err(|e| AppError::new(ErrorCode::EngineFailed).with_detail(e.to_string()))?;
        if done + bytes.len() as u64 > 512 * 1024 * 1024 {
            return Err(AppError::new(ErrorCode::EngineFailed).into());
        }
        file.write_all(&bytes).map_err(AppError::from)?;
        sha.update(&bytes);

        done += bytes.len() as u64;
        if last_report.elapsed() >= Duration::from_millis(500) {
            last_report = std::time::Instant::now();
            let frac = (total > 0).then(|| (done as f64 / total as f64).min(0.99));
            ctx.update_exact_progress(frac, done).await;
        }
    }
    file.flush().map_err(AppError::from)?;
    file.sync_all().map_err(AppError::from)?;
    drop(file);
    ctx.check_cancel()?;

    let sha_hex = hex::encode(sha.finalize());
    if !art
        .checksum
        .as_ref()
        .is_some_and(|hash| sha_hex.eq_ignore_ascii_case(hash))
    {
        return Err(AppError::new(ErrorCode::ChecksumFailed).into());
    }
    ctx.stage("extracting", ProgressKind::Unsupported, None).await;
    let (ap, fmt, ep, bin) = (
        archive_part.clone(),
        art.archive.clone(),
        extract_part.clone(),
        pkg.binary_name.clone(),
    );
    tokio::task::spawn_blocking(move || genome_tools::archive::extract_archive(&ap, &fmt, &ep, &bin))
        .await
        .map_err(AppError::internal)?
        .map_err(|e| AppError::new(ErrorCode::EngineFailed).with_detail(e))?;
    let _ = std::fs::remove_file(&archive_part);
    ctx.check_cancel()?;

    let name = pkg
        .jar_name
        .clone()
        .unwrap_or_else(|| genome_tools::engine::exe_name(&pkg.binary_name));
    if genome_tools::engine::find_artifact_in_dir(&extract_part, &name).is_none() {
        return Err(AppError::new(ErrorCode::EngineNotFound).into());
    }
    let final_dir = pkg_dir.join(&pkg.version);
    if final_dir.try_exists().map_err(AppError::from)? || final_dir.is_symlink() {
        return Err(AppError::new(ErrorCode::OutputExists).into());
    }
    let ptr_tmp = stage.join("current");
    std::fs::write(&ptr_tmp, &pkg.version).map_err(AppError::from)?;
    std::fs::rename(&extract_part, &final_dir).map_err(AppError::from)?;
    if let Err(e) = std::fs::rename(&ptr_tmp, pkg_dir.join("current")) {
        let _ = std::fs::rename(&final_dir, &extract_part);
        return Err(AppError::from(e).into());
    }
    Ok(json!({
        "package_id": pkg.id,
        "version": pkg.version,
        "bytes": done,
        "sha256": sha_hex,
        "checksum_verified": true,
    }))
}

pub(crate) async fn execute_install(ctx: &Ctx) -> FResult<Value> {
    let pkg_id = ctx
        .param_str("tool_id")
        .ok_or_else(|| AppError::invalid("缺少工具 ID", "missing tool_id"))?;
    let pkg = manifest::find_package(&pkg_id).ok_or_else(AppError::not_found)?;
    let _permit = ctx.app.online().await?;
    let lock = ctx.app.tool_lock.write().await;
    ctx.check_cancel()?;
    pkg.artifact_for_current_platform()
        .ok_or_else(|| AppError::new(ErrorCode::EngineNotFound))?;
    // Automatically install required shared runtime (e.g. JRE 21) first when missing.
    if let Some(rt_id) = pkg.requires_runtime.as_deref() {
        let rt_ok = match rt_id {
            "jre21" => ctx.app.backends.read().await.jvm.as_ref().is_some_and(|j| j.ok),
            "uv" => ctx.app.backends.read().await.python_uv.as_ref().is_some_and(|u| u.ok),
            _ => true,
        };
        if !rt_ok {
            if let Some(rt_pkg) = manifest::find_package(rt_id) {
                download_and_install_pkg(ctx, &rt_pkg).await?;
                ctx.app.reprobe_locked(&lock).await;
            }
        }
    }
    let res = download_and_install_pkg(ctx, &pkg).await?;
    ctx.app.reprobe_locked(&lock).await;
    Ok(res)
}

pub(crate) async fn execute_run(ctx: &Ctx) -> FResult<Value> {
    let app = &ctx.app;
    let _lock = app.tool_lock.read().await;
    ctx.check_cancel()?;
    let tool_id = ctx
        .param_str("tool_id")
        .ok_or_else(|| AppError::invalid("缺少工具 ID", "missing tool_id"))?;
    let adapter = app.adapters.get(&tool_id).ok_or_else(AppError::not_found)?;
    let desc = adapter.descriptor();
    let _external = if desc.package_id == "snpeff" {
        Some(app.online().await?)
    } else {
        None
    };

    let file_id = ctx
        .param_str("file_id")
        .ok_or_else(|| AppError::invalid("缺少输入文件", "missing file_id"))?;
    let f = crate::files::get(app, &file_id).await?;
    let second = match ctx.param_str("second_file_id") {
        Some(sid) => Some(crate::files::get(app, &sid).await?),
        None => None,
    };
    let out_dir = PathBuf::from(
        ctx.param_str("output_dir")
            .ok_or_else(|| AppError::internal("missing output_dir"))?,
    );
    let out_dir = app.policy.check_existing(&out_dir)?;
    let params = ctx.job.params.get("tool_params").cloned().unwrap_or_else(|| json!({}));

    let input_path = app.policy.check_existing(Path::new(&f.path))?;
    let second_input_path = second
        .as_ref()
        .map(|sf| app.policy.check_existing(Path::new(&sf.path)))
        .transpose()?;
    if !desc.input_formats.iter().any(|fmt| fmt == f.format.as_str())
        || second.as_ref().is_some_and(|sf| {
            !desc
                .second_input
                .as_ref()
                .is_some_and(|spec| spec.formats.iter().any(|fmt| fmt == sf.format.as_str()))
        })
        || (second.is_none() && desc.second_input.as_ref().is_some_and(|spec| spec.required))
    {
        return Err(AppError::new(ErrorCode::FormatUnsupported).into());
    }
    let stage = out_dir.join(format!(".{}.part", ctx.job.id));
    std::fs::create_dir(&stage).map_err(AppError::from)?;
    ctx.track_dir(&stage);
    let dyn_e = app.dynamic_engines.read().await;
    let eng = dyn_e
        .get(&desc.package_id)
        .filter(|e| e.ok)
        .cloned()
        .ok_or_else(|| AppError::new(ErrorCode::EngineNotFound).with_detail(desc.package_id.clone()))?;
    drop(dyn_e);
    let b = app.backends.read().await;
    let java_path = b.jvm.as_ref().filter(|j| j.ok).map(|j| j.path.clone());
    let max_jvm_heap_mb = b.recommended_jvm_heap_mb;
    drop(b);

    let short = ctx.job.id.get(..8).unwrap_or(&ctx.job.id).to_string();
    let ai = AdapterInput {
        input_path,
        second_input_path,
        input_name: f.display_name.clone(),
        input_format: f.format.as_str().to_string(),
        second_input_name: second.as_ref().map(|s| s.display_name.clone()),
        output_dir: stage.clone(),
        job_short_id: short,
        threads: ctx.threads(),
    };
    adapter
        .validate(&ai, &params)
        .map_err(|e| AppError::invalid(format!("工具参数无效：{e}"), format!("Invalid tool parameters: {e}")))?;

    let actx = AdapterContext {
        engine_path: eng.path,
        java_path,
        max_jvm_heap_mb,
    };
    let mut plan = adapter
        .build_plan(&actx, &ai, &params)
        .map_err(|e| AppError::new(ErrorCode::EngineFailed).with_detail(e))?;

    for s in &plan.staged_outputs {
        if s.part_path.parent() != Some(stage.as_path()) || s.final_path.parent() != Some(stage.as_path()) {
            return Err(AppError::new(ErrorCode::PathForbidden).into());
        }
        let dst = app
            .policy
            .check_new_file(&out_dir.join(s.final_path.file_name().ok_or_else(AppError::not_found)?))?;
        if dst.exists() || dst.is_symlink() {
            return Err(AppError::new(ErrorCode::OutputExists).into());
        }
    }
    let watch: Vec<PathBuf> = plan.staged_outputs.iter().map(|s| s.part_path.clone()).collect();
    let out = ctx
        .run_tools(
            plan.commands.clone(),
            "running_tool",
            plan.progress_input.clone(),
            watch,
        )
        .await?;
    ctx.check_cancel()?;
    ctx.set_state(genome_core::model::JobState::Verifying, "finalizing")
        .await?;

    let parsed = adapter.parse_output(&out.stdout, &[], &plan);
    if tool_id == "seqkit_stats" && parsed["rows"].as_array().is_none_or(Vec::is_empty) {
        return Err(AppError::new(ErrorCode::EngineFailed).into());
    }
    let mut registered_file_ids = Vec::new();
    let mut report_ids = Vec::new();
    let mut finalized_outputs = Vec::new();
    for s in &mut plan.staged_outputs {
        let meta = s.part_path.symlink_metadata().map_err(AppError::from)?;
        if !meta.is_file() || meta.len() == 0 {
            return Err(AppError::new(ErrorCode::EngineFailed).into());
        }
        s.final_path = app
            .policy
            .check_new_file(&out_dir.join(s.final_path.file_name().ok_or_else(AppError::not_found)?))?;
    }
    ctx.check_cancel()?;
    jobs::publish_batch(
        &plan
            .staged_outputs
            .iter()
            .map(|s| (s.part_path.as_path(), s.final_path.as_path()))
            .collect::<Vec<_>>(),
    )?;
    for s in &plan.staged_outputs {
        finalized_outputs.push(json!({
            "label": s.label,
            "path_redacted": redact_path(&s.final_path),
            "bytes": std::fs::metadata(&s.final_path).map(|m| m.len()).unwrap_or(0),
        }));
        if s.register_file {
            let rec = crate::files::register(app, &s.final_path.to_string_lossy(), false).await?;
            registered_file_ids.push(rec.id);
        }
        if s.is_html_report {
            let size = std::fs::metadata(&s.final_path).map(|m| m.len()).unwrap_or(0);
            let (jid, tid, title, path) = (
                ctx.job.id.clone(),
                tool_id.clone(),
                s.label.clone(),
                s.final_path.to_string_lossy().to_string(),
            );
            let rep = app
                .db
                .call(move |c| genome_storage::reports::insert(c, &jid, &tid, &title, &path, size))
                .await?;
            report_ids.push(rep.id);
        }
    }
    if !registered_file_ids.is_empty() {
        app.emit(Event::FilesChanged);
    }
    Ok(json!({
        "tool_id": tool_id,
        "engine_version": eng.version,
        "outputs": finalized_outputs,
        "output_file_id": registered_file_ids.first().cloned(),
        "output_file_ids": registered_file_ids,
        "report_ids": report_ids,
        "parsed": parsed,
        "note_zh": plan.note_zh,
        "note_en": plan.note_en,
    }))
}
