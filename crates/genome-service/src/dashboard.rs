// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Viper-Boss and GenomeDock contributors

//! Home page aggregate. Every number here is real (zero when empty); no demo
//! values are ever mixed in.

pub mod year;

use crate::App;
use genome_core::model::{FileRecord, Job, JobState, ReferenceRecord};
use genome_core::AppResult;
use serde::Serialize;

#[derive(Debug, Serialize)]
pub struct Dashboard {
    pub file_count: u64,
    pub verified_references: u64,
    pub completed_jobs: u64,
    pub active_jobs: u64,
    /// Bytes of public resources managed by GenomeDock (downloads/references)
    pub managed_bytes: u64,
    /// Registered personal files (not copied; shown separately)
    pub registered_bytes: u64,
    pub volume_total: Option<u64>,
    pub volume_available: Option<u64>,
    pub recent_files: Vec<FileRecord>,
    pub recent_jobs: Vec<Job>,
    pub references: Vec<ReferenceRecord>,
    pub download_bps: u64,
    pub upload_today: u64,
    pub active_downloads: usize,
}

fn dir_size(p: &std::path::Path, depth: usize) -> u64 {
    let Ok(rd) = std::fs::read_dir(p) else { return 0 };
    rd.flatten()
        .map(|e| match e.metadata() {
            Ok(m) if m.is_file() => m.len(),
            Ok(m) if m.is_dir() && depth < 6 => dir_size(&e.path(), depth + 1),
            _ => 0,
        })
        .sum()
}

pub async fn get(app: &App) -> AppResult<Dashboard> {
    let (file_count, verified, completed, active, registered_bytes, recent_jobs) = app
        .db
        .call(|c| {
            Ok((
                genome_storage::files::count(c)?,
                genome_storage::references::count_verified(c)?,
                genome_storage::jobs::count_by_state(c, &[JobState::Completed])?,
                genome_storage::jobs::count_by_state(
                    c,
                    &[
                        JobState::Queued,
                        JobState::Running,
                        JobState::Verifying,
                        JobState::CancelRequested,
                        JobState::Cancelling,
                    ],
                )?,
                genome_storage::files::total_bytes(c)?,
                genome_storage::jobs::list(c, "all", 1, 6)?.0,
            ))
        })
        .await?;
    let recent_files = crate::files::list(
        app,
        genome_storage::files::FileQuery {
            page: 1,
            page_size: 6,
            ..Default::default()
        },
    )
    .await?
    .items;
    let references = crate::references::list(app).await?;
    let public = app.cfg.public_dir.clone();
    let managed_bytes = tokio::task::spawn_blocking(move || dir_size(&public, 0))
        .await
        .unwrap_or(0);
    let space = crate::volume_space(&app.cfg.data_dir);
    let dl = crate::downloads::view(app, "active").await.ok();
    Ok(Dashboard {
        file_count,
        verified_references: verified,
        completed_jobs: completed,
        active_jobs: active,
        managed_bytes,
        registered_bytes,
        volume_total: space.map(|s| s.0),
        volume_available: space.map(|s| s.1),
        recent_files,
        recent_jobs,
        references,
        download_bps: dl.as_ref().map(|d| d.download_bps).unwrap_or(0),
        upload_today: dl.as_ref().map(|d| d.quota.used_bytes).unwrap_or(0),
        active_downloads: dl.as_ref().map(|d| d.active).unwrap_or(0),
    })
}
