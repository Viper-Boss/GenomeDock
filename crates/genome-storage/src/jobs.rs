// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Viper-Boss and GenomeDock contributors

//! Job rows and their event log. Every state change goes through
//! [`transition`], which enforces the state machine and records an event.

use crate::{db_err, json_col, new_id, now, to_json};
use genome_core::model::{Job, JobEvent, JobKind, JobState, ProgressKind};
use genome_core::paths::redact_path;
use genome_core::{AppError, AppResult, ErrorCode};
use rusqlite::{params, Connection, OptionalExtension, Row};
use std::path::Path;

#[derive(Debug, Clone)]
pub struct NewJob {
    pub kind: JobKind,
    pub title: String,
    pub input_file_id: Option<String>,
    pub input_path: Option<String>,
    pub output_path: Option<String>,
    pub params: serde_json::Value,
    pub progress_kind: ProgressKind,
    pub client_request_id: Option<String>,
}

const COLS: &str = "id, type, title, input_file_id, input_path, output_path, state, stage,
    progress_kind, progress_value, bytes_written, created_at, started_at, finished_at,
    error_code, error_message, params_json, tool_versions_json, command_summary, result_json";

fn row_to_job(r: &Row) -> rusqlite::Result<Job> {
    let kind: String = r.get(1)?;
    let input: Option<String> = r.get(4)?;
    let output: Option<String> = r.get(5)?;
    let state: String = r.get(6)?;
    let pk: String = r.get(8)?;
    Ok(Job {
        id: r.get(0)?,
        kind: JobKind::parse(&kind).unwrap_or(JobKind::Quickcheck),
        title: r.get(2)?,
        input_file_id: r.get(3)?,
        input_redacted: input.as_deref().map(|p| redact_path(Path::new(p))),
        output_redacted: output.as_deref().map(|p| redact_path(Path::new(p))),
        output_path: output,
        state: JobState::parse(&state).unwrap_or(JobState::Failed),
        stage: r.get(7)?,
        progress_kind: ProgressKind::parse(&pk).unwrap_or(ProgressKind::Unsupported),
        progress_value: r.get(9)?,
        bytes_written: r.get::<_, Option<i64>>(10)?.map(|v| v as u64),
        created_at: r.get(11)?,
        started_at: r.get(12)?,
        finished_at: r.get(13)?,
        error_code: r.get(14)?,
        error_message: r.get(15)?,
        params: json_col(r.get(16)?).unwrap_or(serde_json::Value::Null),
        tool_versions: json_col(r.get(17)?).unwrap_or(serde_json::Value::Null),
        command_summary: r.get(18)?,
        result: json_col(r.get(19)?),
    })
}

/// Insert a job in `created` state. If `client_request_id` was already used,
/// the existing job is returned instead (duplicate click protection).
pub fn insert(conn: &Connection, n: &NewJob) -> AppResult<(Job, bool)> {
    if let Some(crid) = &n.client_request_id {
        if let Some(existing) = conn
            .query_row(
                &format!("SELECT {COLS} FROM jobs WHERE client_request_id = ?1"),
                [crid],
                row_to_job,
            )
            .optional()
            .map_err(db_err)?
        {
            return Ok((existing, false));
        }
    }
    let id = new_id();
    let t = now();
    conn.execute(
        "INSERT INTO jobs (id, type, title, input_file_id, input_path, output_path, state,
            progress_kind, created_at, params_json, client_request_id)
         VALUES (?1,?2,?3,?4,?5,?6,'created',?7,?8,?9,?10)",
        params![
            id,
            n.kind.as_str(),
            n.title,
            n.input_file_id,
            n.input_path,
            n.output_path,
            n.progress_kind.as_str(),
            t,
            to_json(&n.params),
            n.client_request_id
        ],
    )
    .map_err(db_err)?;
    add_event(conn, &id, None, Some(JobState::Created), "job_created", None)?;
    Ok((get(conn, &id)?.ok_or_else(AppError::not_found)?, true))
}

pub fn get(conn: &Connection, id: &str) -> AppResult<Option<Job>> {
    conn.query_row(&format!("SELECT {COLS} FROM jobs WHERE id = ?1"), [id], row_to_job)
        .optional()
        .map_err(db_err)
}

/// Full input path (for execution only; never serialised to clients).
pub fn input_path(conn: &Connection, id: &str) -> AppResult<Option<String>> {
    conn.query_row("SELECT input_path FROM jobs WHERE id = ?1", [id], |r| r.get(0))
        .optional()
        .map_err(db_err)
        .map(Option::flatten)
}

/// `group`: all | running | waiting | completed | failed
pub fn list(conn: &Connection, group: &str, page: u32, page_size: u32) -> AppResult<(Vec<Job>, u64)> {
    let filter = match group {
        "running" => "state IN ('running','verifying','cancel_requested','cancelling')",
        "waiting" => "state IN ('created','validating','waiting_reference','waiting_space','queued')",
        "completed" => "state = 'completed'",
        "failed" => "state IN ('failed','interrupted','cancelled')",
        _ => "1=1",
    };
    let total: i64 = conn
        .query_row(&format!("SELECT COUNT(*) FROM jobs WHERE {filter}"), [], |r| r.get(0))
        .map_err(db_err)?;
    let page_size = page_size.clamp(1, 200);
    let offset = page.saturating_sub(1) as i64 * page_size as i64;
    let mut stmt = conn
        .prepare(&format!(
            "SELECT {COLS} FROM jobs WHERE {filter} ORDER BY created_at DESC LIMIT {page_size} OFFSET {offset}"
        ))
        .map_err(db_err)?;
    let rows = stmt
        .query_map([], row_to_job)
        .map_err(db_err)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(db_err)?;
    Ok((rows, total as u64))
}

pub fn count_by_state(conn: &Connection, states: &[JobState]) -> AppResult<u64> {
    let list = states
        .iter()
        .map(|s| format!("'{}'", s.as_str()))
        .collect::<Vec<_>>()
        .join(",");
    conn.query_row(&format!("SELECT COUNT(*) FROM jobs WHERE state IN ({list})"), [], |r| {
        r.get::<_, i64>(0)
    })
    .map(|v| v as u64)
    .map_err(db_err)
}

pub fn add_event(
    conn: &Connection,
    job_id: &str,
    old: Option<JobState>,
    new: Option<JobState>,
    code: &str,
    detail: Option<serde_json::Value>,
) -> AppResult<()> {
    conn.execute(
        "INSERT INTO job_events (job_id, time, old_state, new_state, message_code, detail_json)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![
            job_id,
            now(),
            old.map(|s| s.as_str()),
            new.map(|s| s.as_str()),
            code,
            detail.as_ref().map(to_json)
        ],
    )
    .map_err(db_err)?;
    Ok(())
}

/// Change state if allowed by the state machine; records an event.
/// Returns the updated job.
pub fn transition(
    conn: &Connection,
    id: &str,
    to: JobState,
    code: &str,
    detail: Option<serde_json::Value>,
) -> AppResult<Job> {
    let job = get(conn, id)?.ok_or_else(AppError::not_found)?;
    if job.state == to {
        return Ok(job);
    }
    if !job.state.can_transition(to) {
        return Err(
            AppError::new(ErrorCode::Conflict).with_detail(format!("invalid job transition {} -> {}", job.state, to))
        );
    }
    let t = now();
    let started = (to == JobState::Running && job.started_at.is_none()).then(|| t.clone());
    let finished = to.is_terminal().then(|| t.clone());
    conn.execute(
        "UPDATE jobs SET state = ?2,
            started_at = COALESCE(?3, started_at),
            finished_at = COALESCE(?4, finished_at)
         WHERE id = ?1",
        params![id, to.as_str(), started, finished],
    )
    .map_err(db_err)?;
    add_event(conn, id, Some(job.state), Some(to), code, detail)?;
    get(conn, id)?.ok_or_else(AppError::not_found)
}

pub fn update_progress(
    conn: &Connection,
    id: &str,
    stage: Option<&str>,
    kind: ProgressKind,
    value: Option<f64>,
    bytes_written: Option<u64>,
) -> AppResult<()> {
    conn.execute(
        "UPDATE jobs SET stage = COALESCE(?2, stage), progress_kind = ?3, progress_value = ?4,
            bytes_written = COALESCE(?5, bytes_written) WHERE id = ?1",
        params![id, stage, kind.as_str(), value, bytes_written.map(|b| b as i64)],
    )
    .map_err(db_err)?;
    Ok(())
}

pub fn set_error(conn: &Connection, id: &str, code: &str, message: &str) -> AppResult<()> {
    conn.execute(
        "UPDATE jobs SET error_code = ?2, error_message = ?3 WHERE id = ?1",
        params![id, code, message],
    )
    .map_err(db_err)?;
    Ok(())
}

pub fn set_command(conn: &Connection, id: &str, summary: &str, tools: &serde_json::Value) -> AppResult<()> {
    conn.execute(
        "UPDATE jobs SET command_summary = ?2, tool_versions_json = ?3 WHERE id = ?1",
        params![id, summary, to_json(tools)],
    )
    .map_err(db_err)?;
    Ok(())
}

pub fn set_result(conn: &Connection, id: &str, result: &serde_json::Value) -> AppResult<()> {
    conn.execute(
        "UPDATE jobs SET result_json = ?2 WHERE id = ?1",
        params![id, to_json(result)],
    )
    .map_err(db_err)?;
    Ok(())
}

pub fn events(conn: &Connection, job_id: &str) -> AppResult<Vec<JobEvent>> {
    let mut stmt = conn
        .prepare(
            "SELECT id, job_id, time, old_state, new_state, message_code, detail_json
             FROM job_events WHERE job_id = ?1 ORDER BY id",
        )
        .map_err(db_err)?;
    let rows = stmt
        .query_map([job_id], |r| {
            Ok(JobEvent {
                id: r.get(0)?,
                job_id: r.get(1)?,
                time: r.get(2)?,
                old_state: r.get(3)?,
                new_state: r.get(4)?,
                message_code: r.get(5)?,
                detail: json_col(r.get(6)?),
            })
        })
        .map_err(db_err)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(db_err)?;
    Ok(rows)
}

/// On start-up: jobs that were executing when the program stopped become
/// `interrupted`; jobs that never started are returned so they can be
/// re-queued.
pub fn recover_after_restart(conn: &Connection) -> AppResult<Vec<String>> {
    let (mut pending, _) = list(conn, "running", 1, 200)?;
    pending.extend(list(conn, "waiting", 1, 200)?.0);
    let mut requeue = Vec::new();
    for j in pending.into_iter().filter(|j| !j.state.is_terminal()) {
        match j.state {
            JobState::Created
            | JobState::Validating
            | JobState::Queued
            | JobState::WaitingReference
            | JobState::WaitingSpace => requeue.push(j.id),
            JobState::CancelRequested | JobState::Cancelling => {
                transition(conn, &j.id, JobState::Cancelled, "cancelled_on_restart", None)?;
            }
            _ => {
                set_error(
                    conn,
                    &j.id,
                    ErrorCode::JobInterrupted.as_str(),
                    "程序重启时任务仍在运行 / job was running when the program stopped",
                )?;
                transition(conn, &j.id, JobState::Interrupted, "interrupted_on_restart", None)?;
            }
        }
    }
    Ok(requeue)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Db;

    fn nj(crid: Option<&str>) -> NewJob {
        NewJob {
            kind: JobKind::CramToBam,
            title: "t".into(),
            input_file_id: None,
            input_path: Some("/data/x/s.cram".into()),
            output_path: Some("/data/x/s.bam".into()),
            params: serde_json::json!({"threads": 2}),
            progress_kind: ProgressKind::Estimated,
            client_request_id: crid.map(Into::into),
        }
    }

    #[test]
    fn lifecycle_and_events() {
        let db = Db::open_in_memory().unwrap();
        db.with(|c| {
            let (j, created) = insert(c, &nj(Some("req-1")))?;
            assert!(created);
            let (j2, created2) = insert(c, &nj(Some("req-1")))?;
            assert!(!created2);
            assert_eq!(j.id, j2.id);
            assert_eq!(j.input_redacted.as_deref(), Some("…/x/s.cram"));
            transition(c, &j.id, JobState::Queued, "queued", None)?;
            let err = transition(c, &j.id, JobState::Completed, "x", None).unwrap_err();
            assert_eq!(err.code, ErrorCode::Conflict);
            let r = transition(c, &j.id, JobState::Running, "started", None)?;
            assert!(r.started_at.is_some());
            update_progress(
                c,
                &j.id,
                Some("converting"),
                ProgressKind::Estimated,
                Some(0.5),
                Some(10),
            )?;
            let done = transition(c, &j.id, JobState::Completed, "done", None)?;
            assert!(done.finished_at.is_some());
            assert_eq!(done.progress_value, Some(0.5));
            assert_eq!(events(c, &j.id)?.len(), 4);
            assert_eq!(count_by_state(c, &[JobState::Completed])?, 1);
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn restart_recovery() {
        let db = Db::open_in_memory().unwrap();
        db.with(|c| {
            let (a, _) = insert(c, &nj(None))?;
            transition(c, &a.id, JobState::Queued, "q", None)?;
            transition(c, &a.id, JobState::Running, "r", None)?;
            let (b, _) = insert(c, &nj(None))?;
            transition(c, &b.id, JobState::Queued, "q", None)?;
            let requeue = recover_after_restart(c)?;
            assert_eq!(requeue, vec![b.id.clone()]);
            let a2 = get(c, &a.id)?.unwrap();
            assert_eq!(a2.state, JobState::Interrupted);
            assert_eq!(a2.error_code.as_deref(), Some("JOB_INTERRUPTED"));
            Ok(())
        })
        .unwrap();
    }
}
