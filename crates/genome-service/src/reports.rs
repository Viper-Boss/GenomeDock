// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Viper-Boss and GenomeDock contributors

//! Authenticated, bounded reading of single-file HTML tool reports.

use crate::App;
use genome_core::model::JobReportRecord;
use genome_core::{AppError, AppResult, ErrorCode};
use std::path::Path;

const MAX_REPORT_BYTES: u64 = 20 << 20; // 20 MiB

pub async fn list_for_job(app: &App, job_id: &str) -> AppResult<Vec<JobReportRecord>> {
    let jid = job_id.to_string();
    app.db
        .call(move |c| genome_storage::reports::list_for_job(c, &jid))
        .await
}

pub async fn read_content(app: &App, report_id: &str) -> AppResult<(String, Vec<u8>)> {
    let id = report_id.to_string();
    let rec = app
        .db
        .call(move |c| genome_storage::reports::get(c, &id))
        .await?
        .ok_or_else(AppError::not_found)?;
    let path = app.policy.check_existing(Path::new(&rec.path))?;
    let meta = std::fs::metadata(&path)?;
    if !meta.is_file() {
        return Err(AppError::not_found());
    }
    if meta.len() > MAX_REPORT_BYTES {
        return Err(AppError::new(ErrorCode::InvalidInput).with_messages(
            "报告文件超过 20 MiB 预览上限，请直接在本地打开",
            "Report exceeds the 20 MiB preview limit; open it locally instead",
        ));
    }
    use std::io::Read;
    let mut bytes = Vec::new();
    std::fs::File::open(&path)?
        .take(MAX_REPORT_BYTES + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_REPORT_BYTES {
        return Err(AppError::new(ErrorCode::InvalidInput));
    }
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "report.html".into());
    Ok((name, bytes))
}
