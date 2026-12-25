// SPDX-License-Identifier: AGPL-3.0-only
//! Bounded, authenticated VCF previews. Full scans/exports use the job queue.

use crate::App;
use genome_core::format::FileFormat;
use genome_core::paths::redact_path;
use genome_core::{AppError, AppResult, ErrorCode};
use genome_tools::bcftools::{parse_row, VcfOptions, VcfRow};
use genome_tools::runner::{hide_console, ProcessTreeGuard};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;
use tokio::io::AsyncReadExt;
use tokio::sync::Semaphore;

static PREVIEW_SLOTS: Semaphore = Semaphore::const_new(2);
const MAX_PREVIEW_BYTES: usize = 4 << 20;

pub fn validate_options(options: &VcfOptions) -> AppResult<()> {
    options
        .validate()
        .map_err(|detail| AppError::invalid("VCF 查询条件无效", "Invalid VCF query options").with_detail(detail))
}

pub async fn engine(app: &App) -> AppResult<PathBuf> {
    let engines = app.engines.read().await;
    if !engines.bcftools.ok {
        return Err(AppError::new(ErrorCode::EngineNotFound).with_detail("bcftools"));
    }
    Ok(engines.bcftools.path.clone())
}

#[derive(Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct QueryRequest {
    pub options: VcfOptions,
    pub limit: usize,
}

impl Default for QueryRequest {
    fn default() -> Self {
        Self {
            options: VcfOptions::default(),
            limit: 100,
        }
    }
}

#[derive(Debug, Serialize)]
pub struct QueryResult {
    pub rows: Vec<VcfRow>,
    pub has_more: bool,
    pub limit: usize,
    pub indexed: bool,
    pub tool_version: Option<String>,
}

enum PreviewErr {
    SizeLimit,
    BadOutput,
    Io(std::io::Error),
}

pub async fn query(app: &App, id: &str, request: QueryRequest) -> AppResult<QueryResult> {
    validate_options(&request.options)?;
    if !(1..=200).contains(&request.limit) {
        return Err(AppError::invalid("预览数量必须为 1–200", "Preview limit must be 1–200"));
    }
    let _slot = PREVIEW_SLOTS.try_acquire().map_err(|_| {
        AppError::new(ErrorCode::Conflict).with_messages("查询繁忙，请稍后重试", "Preview is busy; try again shortly")
    })?;
    let f = crate::files::get(app, id).await?;
    if !matches!(f.format, FileFormat::Vcf | FileFormat::VcfGz) {
        return Err(AppError::new(ErrorCode::FormatUnsupported));
    }
    let input = app.policy.check_existing(Path::new(&f.path))?;
    let indexed =
        f.format == FileFormat::VcfGz && f.bgzf && crate::files::find_index(&input, FileFormat::VcfGz).is_some();
    let engine = engine(app).await?;
    let template = request.options.query(&engine, &input, indexed);
    let mut command = tokio::process::Command::new(&template.program);
    command
        .args(&template.args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    #[cfg(unix)]
    command.process_group(0);
    hide_console(&mut command);
    let guard = ProcessTreeGuard::new();
    let mut child = command.spawn().map_err(|_| AppError::new(ErrorCode::EngineFailed))?;
    if let Some(pid) = child.id() {
        guard.assign(pid);
    }
    let mut stdout = child
        .stdout
        .take()
        .ok_or_else(|| AppError::internal("preview stdout"))?;
    let mut stderr = child
        .stderr
        .take()
        .ok_or_else(|| AppError::internal("preview stderr"))?;
    let input_full = input.to_string_lossy().to_string();
    let input_redacted = redact_path(&input);
    // Drain stderr while keeping a small bounded diagnostic, never sequence output.
    let diagnostic = tokio::spawn(async move {
        let mut saved = Vec::new();
        let mut chunk = [0u8; 4096];
        while let Ok(n) = stderr.read(&mut chunk).await {
            if n == 0 {
                break;
            }
            let remaining = (16usize << 10).saturating_sub(saved.len());
            saved.extend_from_slice(&chunk[..n.min(remaining)]);
        }
        String::from_utf8_lossy(&saved)
            .replace(&input_full, &input_redacted)
            .to_string()
    });
    let read = async {
        let mut chunk = [0u8; 8192];
        let mut pending = Vec::new();
        let mut rows = Vec::new();
        let mut total = 0usize;
        let mut has_more = false;
        'read: loop {
            let n = stdout.read(&mut chunk).await.map_err(PreviewErr::Io)?;
            if n == 0 {
                break;
            }
            total += n;
            if total > MAX_PREVIEW_BYTES {
                return Err(PreviewErr::SizeLimit);
            }
            pending.extend_from_slice(&chunk[..n]);
            while let Some(end) = pending.iter().position(|b| *b == b'\n') {
                let line = String::from_utf8_lossy(&pending[..end]);
                let row = parse_row(line.trim_end_matches('\r')).ok_or(PreviewErr::BadOutput)?;
                pending.drain(..=end);
                if rows.len() == request.limit {
                    has_more = true;
                    guard.terminate();
                    let _ = child.kill().await;
                    break 'read;
                }
                rows.push(row);
            }
        }
        let status = child.wait().await.map_err(PreviewErr::Io)?;
        Ok::<_, PreviewErr>((rows, has_more, status.success()))
    };
    let result = tokio::select! {
        result = tokio::time::timeout(Duration::from_secs(30), read) => result,
        _ = app.shutdown.cancelled() => {
            guard.terminate();
            let _ = child.kill().await;
            diagnostic.abort();
            return Err(AppError::new(ErrorCode::EngineFailed));
        }
    };
    if !matches!(result, Ok(Ok(_))) {
        guard.terminate();
        let _ = child.kill().await;
    }
    let stderr_text = diagnostic.await.unwrap_or_default();
    let (rows, has_more, success) = match result {
        Ok(Ok(v)) => v,
        Err(_) => {
            return Err(AppError::new(ErrorCode::EngineFailed).with_messages(
                "VCF 预览超时（超过 30 秒），请缩小坐标范围或先创建索引后重试",
                "VCF preview timed out after 30s; narrow the region or create an index and retry",
            ))
        }
        Ok(Err(PreviewErr::SizeLimit)) => {
            return Err(AppError::new(ErrorCode::EngineFailed).with_messages(
                "VCF 预览结果超过 4 MiB 上限，请缩小坐标范围或添加筛选条件后重试",
                "VCF preview exceeded the 4 MiB limit; narrow the region or add filters and retry",
            ))
        }
        Ok(Err(PreviewErr::BadOutput)) => {
            return Err(AppError::new(ErrorCode::EngineFailed).with_messages(
                "BCFtools 输出格式异常，无法解析预览结果",
                "BCFtools returned unexpected output while building the preview",
            ))
        }
        Ok(Err(PreviewErr::Io(e))) => {
            return Err(AppError::new(ErrorCode::EngineFailed)
                .with_messages("读取 BCFtools 预览输出失败", "Failed to read BCFtools preview output")
                .with_detail(e.to_string()))
        }
    };
    if !success && !has_more {
        let mut err = AppError::new(ErrorCode::EngineFailed).with_messages(
            "BCFtools 无法读取 VCF，请检查文件格式和内容",
            "BCFtools could not read the VCF; check its format and contents",
        );
        let detail: String = stderr_text.lines().take(5).collect::<Vec<_>>().join(" | ");
        if !detail.is_empty() {
            err = err.with_detail(detail);
        }
        return Err(err);
    }
    Ok(QueryResult {
        rows,
        has_more,
        limit: request.limit,
        indexed,
        tool_version: app.engines.read().await.bcftools.version.clone(),
    })
}
