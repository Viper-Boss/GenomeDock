// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Viper-Boss and GenomeDock contributors

//! Persistence for generated single-file HTML tool reports.

use crate::{db_err, new_id, now};
use genome_core::model::JobReportRecord;
use genome_core::paths::redact_path;
use genome_core::AppResult;
use rusqlite::{params, Connection, OptionalExtension, Row};
use std::path::Path;

fn row_to_report(r: &Row) -> rusqlite::Result<JobReportRecord> {
    let path: String = r.get(4)?;
    Ok(JobReportRecord {
        id: r.get(0)?,
        job_id: r.get(1)?,
        tool_id: r.get(2)?,
        title: r.get(3)?,
        path_redacted: redact_path(Path::new(&path)),
        path,
        byte_size: r.get::<_, i64>(5)? as u64,
        created_at: r.get(6)?,
    })
}

pub fn insert(
    conn: &Connection,
    job_id: &str,
    tool_id: &str,
    title: &str,
    path: &str,
    byte_size: u64,
) -> AppResult<JobReportRecord> {
    let id = new_id();
    let t = now();
    conn.execute(
        "INSERT INTO job_reports (id, job_id, tool_id, title, path, byte_size, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![id, job_id, tool_id, title, path, byte_size as i64, t],
    )
    .map_err(db_err)?;
    get(conn, &id)?.ok_or_else(genome_core::AppError::not_found)
}

pub fn get(conn: &Connection, id: &str) -> AppResult<Option<JobReportRecord>> {
    conn.query_row(
        "SELECT id, job_id, tool_id, title, path, byte_size, created_at FROM job_reports WHERE id = ?1",
        [id],
        row_to_report,
    )
    .optional()
    .map_err(db_err)
}

pub fn list_for_job(conn: &Connection, job_id: &str) -> AppResult<Vec<JobReportRecord>> {
    let mut stmt = conn
        .prepare(
            "SELECT id, job_id, tool_id, title, path, byte_size, created_at
             FROM job_reports WHERE job_id = ?1 ORDER BY created_at",
        )
        .map_err(db_err)?;
    let rows = stmt
        .query_map([job_id], row_to_report)
        .map_err(db_err)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(db_err)?;
    Ok(rows)
}
