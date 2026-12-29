// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Viper-Boss and GenomeDock contributors

//! Job rows and their event log. Every state change goes through
//! [`transition`], which enforces the state machine and records an event.

pub mod history;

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
        input_redacted: if JobKind::parse(&kind).is_some_and(JobKind::is_pack_task) {
            None
        } else {
            input.as_deref().map(|p| redact_path(Path::new(p)))
        },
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
pub fn insert(conn: &mut Connection, n: &NewJob) -> AppResult<(Job, bool)> {
    insert_job(conn, n, false)
}

/// Persist a validated request and its full event history atomically. Other
/// connections must never see a cancellable row with no queue owner.
pub fn enqueue(conn: &mut Connection, n: &NewJob) -> AppResult<(Job, bool)> {
    insert_job(conn, n, true)
}

// Runs inside the same immediate transaction as the insert. A second tab
// has its own request ID, so idempotency alone cannot reserve a large output.
// Use canonical parents (resolved during planning) and compare names without
// probing the filesystem or blocking on NAS I/O while the write lock is held.
fn reserve_archive_output(tx: &Connection, n: &NewJob) -> AppResult<()> {
    let Some(dest) = n.output_path.as_deref() else {
        return Ok(());
    };
    if dest.is_empty() {
        return Ok(());
    }
    let mut query = tx
        .prepare(
            "SELECT type, output_path FROM jobs
          WHERE state IN ('created','validating','waiting_reference','waiting_space',
                          'queued','running','verifying','cancel_requested','cancelling')
          AND output_path IS NOT NULL",
        )
        .map_err(db_err)?;
    let mut active = query.query([]).map_err(db_err)?;
    while let Some(row) = active.next().map_err(db_err)? {
        let kind: String = row.get(0).map_err(db_err)?;
        if !n.kind.is_archive_job() && !JobKind::parse(&kind).is_some_and(JobKind::is_archive_job) {
            continue;
        }
        let existing: String = row.get(1).map_err(db_err)?;
        #[cfg(windows)]
        let same = existing.to_lowercase() == dest.to_lowercase();
        #[cfg(not(windows))]
        let same = existing == dest;
        if same {
            return Err(AppError::new(ErrorCode::InUse).with_messages(
                "已有任务正在处理同一输出，请查看任务中心或更换文件名",
                "Another task is using this output. Check Jobs or choose another file name.",
            ));
        }
    }
    Ok(())
}

fn insert_job(conn: &mut Connection, n: &NewJob, queue: bool) -> AppResult<(Job, bool)> {
    let tx = conn
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .map_err(db_err)?;
    if let Some(crid) = &n.client_request_id {
        if let Some(existing) = by_request_id(&tx, crid)? {
            // The UNIQUE key spans all job kinds. Check both directions under
            // the same write lock. Compare the submitted values, not mutable
            // planner defaults such as the current effective thread count.
            let bound = |kind| matches!(kind, JobKind::ReadsZip | JobKind::Sha256 | JobKind::Quickcheck);
            if (bound(existing.kind) || bound(n.kind))
                && (existing.kind != n.kind
                    || existing.params["request"] != n.params["request"]
                    || existing.params["source_version"] != n.params["source_version"]
                    || existing.input_file_id != n.input_file_id
                    || existing.output_path != n.output_path
                    || input_path(&tx, &existing.id)? != n.input_path)
            {
                return Err(AppError::new(ErrorCode::Conflict));
            }
            return Ok((existing, false));
        }
    }
    reserve_archive_output(&tx, n)?;
    crate::files::check_inputs(&tx, n.input_file_id.as_deref(), &n.params)?;
    if let Some(id) = n.params["checkpoint_id"].as_str() {
        // A retry can be planned before discard and reach the queue after it.
        // Never resurrect a detached ID or run two owners of the same pieces.
        let group = checkpoint_group(&tx, id)?;
        let prior = n.params["request"]["checkpoint_id"].as_str();
        if (prior.is_some() && (prior != Some(id) || group.is_empty()))
            || (prior.is_none() && !group.is_empty())
            || group.iter().any(|j| {
                !j.state.is_terminal()
                    || j.params["discard_pending"] == true
                    || !owns_checkpoint(j, n.kind, &n.input_file_id, &n.params)
            })
        {
            return Err(AppError::new(ErrorCode::Conflict).with_messages(
                "断点正在使用或已清除，请刷新任务状态",
                "Checkpoints are busy or have been cleared. Refresh the task.",
            ));
        }
    }
    let id = new_id();
    let t = now();
    tx.execute(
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
    add_event(&tx, &id, None, Some(JobState::Created), "job_created", None)?;
    let job = if queue {
        transition(&tx, &id, JobState::Validating, "validated", None)?;
        transition(&tx, &id, JobState::Queued, "queued", None)?
    } else {
        get(&tx, &id)?.ok_or_else(AppError::not_found)?
    };
    tx.commit().map_err(db_err)?;
    Ok((job, true))
}

pub fn get(conn: &Connection, id: &str) -> AppResult<Option<Job>> {
    conn.query_row(&format!("SELECT {COLS} FROM jobs WHERE id = ?1"), [id], row_to_job)
        .optional()
        .map_err(db_err)
}

pub fn by_request_id(conn: &Connection, key: &str) -> AppResult<Option<Job>> {
    conn.query_row(
        &format!("SELECT {COLS} FROM jobs WHERE client_request_id = ?1"),
        [key],
        row_to_job,
    )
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

/// `group`: all | running | waiting | completed | failed | archive
pub fn list(conn: &Connection, group: &str, page: u32, page_size: u32) -> AppResult<(Vec<Job>, u64)> {
    let filter = match group {
        "archive" => "type IN ('instrument_zip','reads_zip','reads_cram','pack_verify')",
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
            "SELECT {COLS} FROM jobs WHERE {filter} ORDER BY created_at DESC, rowid DESC LIMIT {page_size} OFFSET {offset}"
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

fn owns_checkpoint(job: &Job, kind: JobKind, input: &Option<String>, params: &serde_json::Value) -> bool {
    matches!(kind, JobKind::CramToBam | JobKind::BamToCram | JobKind::Realign)
        && input.is_some()
        && job.kind == kind
        && job.input_file_id == *input
        && job.params["reference_id"] == params["reference_id"]
        && job.params["target_reference_id"] == params["target_reference_id"]
}

fn checkpoint_group(conn: &Connection, id: &str) -> AppResult<Vec<Job>> {
    let mut q = conn
        .prepare(&format!(
            "SELECT {COLS} FROM jobs WHERE json_extract(params_json,'$.checkpoint_id')=?1"
        ))
        .map_err(db_err)?;
    let jobs = q.query_map([id], row_to_job).map_err(db_err)?;
    jobs.collect::<rusqlite::Result<Vec<_>>>().map_err(db_err)
}

/// Invalidate retry handles without replacing previous results (including
/// segment counts). Future retries still opt into recovery but get a new ID.
fn detach_checkpoint(conn: &Connection, id: &str) -> AppResult<()> {
    conn.execute(
        "UPDATE jobs SET params_json=json_remove(
           json_set(params_json, '$.request.reference_id',json_extract(params_json,'$.reference_id')),
           '$.checkpoint_id','$.request.checkpoint_id','$.discard_pending'),
           result_json=CASE WHEN json_type(result_json,'$.checkpoint')='object'
                       THEN json_set(result_json,'$.checkpoint.cleaned',json('true')) ELSE result_json END
         WHERE json_extract(params_json,'$.checkpoint_id')=?1",
        [id],
    )
    .map_err(db_err)?;
    Ok(())
}

/// Reserve all owners before attempting the OS checkpoint lock. A pending
/// cleanup can be resumed after restart or a failed disk operation.
pub fn begin_discard(conn: &mut Connection, job_id: &str, id: &str) -> AppResult<()> {
    let tx = conn
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .map_err(db_err)?;
    let group = checkpoint_group(&tx, id)?;
    let job = group.iter().find(|j| j.id == job_id).ok_or_else(AppError::not_found)?;
    let busy = || {
        AppError::new(ErrorCode::Conflict).with_messages(
            "断点正在使用或关联已变化，请先检查重试任务和工作流",
            "Checkpoints are busy or their links changed. Check retries and workflows first.",
        )
    };
    if group
        .iter()
        .any(|j| !j.state.is_terminal() || !owns_checkpoint(j, job.kind, &job.input_file_id, &job.params))
    {
        return Err(busy());
    }
    let used: bool = tx
        .query_row(
            "SELECT EXISTS (SELECT 1 FROM workflow_steps s JOIN workflows w ON w.id=s.workflow_id
          JOIN jobs j ON j.id=s.job_id WHERE w.state IN ('pending','running')
          AND json_extract(j.params_json,'$.checkpoint_id')=?1)",
            [id],
            |r| r.get(0),
        )
        .map_err(db_err)?;
    if used {
        return Err(busy());
    }
    tx.execute(
        "UPDATE jobs SET params_json=json_set(params_json,'$.discard_pending',json('true'))
                WHERE json_extract(params_json,'$.checkpoint_id')=?1",
        [id],
    )
    .map_err(db_err)?;
    tx.commit().map_err(db_err)
}

pub fn finish_discard(conn: &mut Connection, id: &str) -> AppResult<Vec<Job>> {
    let tx = conn
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .map_err(db_err)?;
    let group = checkpoint_group(&tx, id)?;
    if group.is_empty()
        || group
            .iter()
            .any(|j| !j.state.is_terminal() || j.params["discard_pending"] != true)
    {
        return Err(AppError::new(ErrorCode::Conflict));
    }
    detach_checkpoint(&tx, id)?;
    let updated = group
        .iter()
        .map(|j| get(&tx, &j.id)?.ok_or_else(AppError::not_found))
        .collect::<AppResult<_>>()?;
    tx.commit().map_err(db_err)?;
    Ok(updated)
}

/// A check result must never become the baseline for a file if cancellation
/// won the race, the original registration changed, or the terminal event
/// cannot be recorded. Compare and publish under the same SQLite write lock.
pub fn complete_check(conn: &mut Connection, id: &str, result: &serde_json::Value) -> AppResult<Job> {
    use genome_core::model::QuickcheckStatus;

    let tx = conn
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .map_err(db_err)?;
    let job = get(&tx, id)?.ok_or_else(AppError::not_found)?;
    let conflict = || AppError::new(ErrorCode::Conflict);
    if !matches!(job.kind, JobKind::Sha256 | JobKind::Quickcheck) {
        return Err(conflict());
    }
    if matches!(job.state, JobState::CancelRequested | JobState::Cancelling) {
        let cancelled = transition(&tx, id, JobState::Cancelled, "cancelled", None)?;
        tx.commit().map_err(db_err)?;
        return Ok(cancelled);
    }
    if job.state != JobState::Running {
        return Err(conflict());
    }
    let fid = job.input_file_id.as_deref().ok_or_else(conflict)?;
    let record = crate::files::get(&tx, fid)?.ok_or_else(AppError::not_found)?;
    if input_path(&tx, id)?.as_deref() != Some(record.path.as_str())
        || job.params["file_id"].as_str() != Some(fid)
        || job.params["source_bytes"].as_u64() != Some(record.byte_size)
        || job.params.get("source_mtime") != Some(&serde_json::json!(record.mtime))
    {
        return Err(conflict());
    }
    match job.kind {
        JobKind::Sha256 => {
            let digest = result["sha256"]
                .as_str()
                .filter(|d| d.len() == 64 && d.bytes().all(|b| b.is_ascii_hexdigit()))
                .ok_or_else(conflict)?;
            if record.sha256.is_some_and(|prior| !prior.eq_ignore_ascii_case(digest)) {
                return Err(conflict());
            }
            crate::files::set_sha256(&tx, fid, digest)?;
        }
        JobKind::Quickcheck => {
            let status = if result["passed"].as_bool().ok_or_else(conflict)? {
                QuickcheckStatus::Passed
            } else {
                QuickcheckStatus::Failed
            };
            crate::files::set_quickcheck(&tx, fid, status)?;
        }
        _ => return Err(conflict()),
    }
    write_result(&tx, id, result)?;
    update_progress(&tx, id, Some("done"), ProgressKind::Exact, Some(1.0), None)?;
    let done = transition(&tx, id, JobState::Completed, "completed", None)?;
    tx.commit().map_err(db_err)?;
    Ok(done)
}

fn write_result(conn: &Connection, id: &str, result: &serde_json::Value) -> AppResult<()> {
    conn.execute(
        "UPDATE jobs SET result_json = ?2 WHERE id = ?1",
        params![id, to_json(result)],
    )
    .map_err(db_err)?;
    Ok(())
}

pub fn set_result(conn: &mut Connection, id: &str, result: &serde_json::Value) -> AppResult<()> {
    let tx = conn
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .map_err(db_err)?;
    write_result(&tx, id, result)?;
    if result["checkpoint"]["cleaned"] == true {
        let job = get(&tx, id)?.ok_or_else(AppError::not_found)?;
        if let Some(checkpoint) = job.params["checkpoint_id"].as_str() {
            // A pre-upgrade database may still have another active retry.
            if checkpoint_group(&tx, checkpoint)?.iter().all(|j| {
                (j.id == id || j.state.is_terminal()) && owns_checkpoint(j, job.kind, &job.input_file_id, &job.params)
            }) {
                detach_checkpoint(&tx, checkpoint)?;
            }
        }
    }
    tx.commit().map_err(db_err)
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
    // Never use the paginated UI list here: changing states between pages
    // skips rows. Keep the snapshot small even for jobs with large reports.
    let tx = conn.unchecked_transaction().map_err(db_err)?;
    let pending = {
        let mut stmt = tx
            .prepare(
                "SELECT j.id, j.state, cancelled.job_id IS NOT NULL, j.type
             FROM jobs j LEFT JOIN (
               SELECT DISTINCT s.job_id FROM workflow_steps s JOIN workflows w ON w.id=s.workflow_id
               WHERE w.state='cancelled' AND s.job_id IS NOT NULL
             ) cancelled ON cancelled.job_id=j.id
             WHERE j.state IN ('created','validating','queued','waiting_reference','waiting_space',
                               'running','verifying','cancel_requested','cancelling')
             ORDER BY j.created_at, j.rowid",
            )
            .map_err(db_err)?;
        let rows = stmt
            .query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, bool>(2)?,
                    r.get::<_, String>(3)?,
                ))
            })
            .map_err(db_err)?;
        rows.collect::<rusqlite::Result<Vec<_>>>().map_err(db_err)?
    };
    let mut requeue = Vec::new();
    for (id, state, cancelled, kind) in pending {
        let mut state = JobState::parse(&state).ok_or_else(|| AppError::internal("invalid job state"))?;
        // A crash may happen after cancelling the workflow but before its
        // child receives the cancellation. Never restart that child.
        if cancelled && state.can_transition(JobState::CancelRequested) {
            state = transition(&tx, &id, JobState::CancelRequested, "workflow_cancelled", None)?.state;
        }
        match state {
            JobState::Created
            | JobState::Validating
            | JobState::Queued
            | JobState::WaitingReference
            | JobState::WaitingSpace => {
                if matches!(kind.as_str(), "sha256" | "quickcheck") {
                    let job = get(&tx, &id)?.ok_or_else(AppError::not_found)?;
                    if job.params["source_version"].as_str().is_none()
                        || job.params["source_bytes"].as_u64().is_none()
                        || job.params.get("source_mtime").is_none()
                    {
                        set_error(&tx,&id,ErrorCode::JobInterrupted.as_str(),
                            "旧版检查未记录原文件版本，请核对文件后重试。 / Earlier check has no file snapshot. Review the input and retry.")?;
                        transition(&tx, &id, JobState::Interrupted, "check_requires_snapshot", None)?;
                        continue;
                    }
                }
                requeue.push(id);
            }
            JobState::CancelRequested | JobState::Cancelling => {
                transition(&tx, &id, JobState::Cancelled, "cancelled_on_restart", None)?;
            }
            _ => {
                set_error(
                    &tx,
                    &id,
                    ErrorCode::JobInterrupted.as_str(),
                    "程序重启时任务仍在运行 / job was running when the program stopped",
                )?;
                transition(&tx, &id, JobState::Interrupted, "interrupted_on_restart", None)?;
            }
        }
    }
    tx.commit().map_err(db_err)?;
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

    const CHECKPOINT: &str = "0123456789abcdef0123456789abcdef";

    #[test]
    fn file_checks_commit_with_the_event_and_never_after_cancellation() {
        use genome_core::model::QuickcheckStatus;
        for kind in [JobKind::Sha256, JobKind::Quickcheck] {
            Db::open_in_memory().unwrap().with(|c| {
                let path="/data/x/s.cram";
                let file=crate::files::insert(c,&crate::files::tests::sample(path))?;
                let job=|| {
                    let mut n=nj(None);
                    n.kind=kind;
                    n.output_path=None;
                    n.input_file_id=Some(file.id.clone());
                    n.params=serde_json::json!({"file_id":file.id,"source_bytes":file.byte_size,"source_mtime":file.mtime});
                    n
                };
                let submit=|db:&mut Connection| -> AppResult<String>{
                    let id=enqueue(db,&job())?.0.id;
                    transition(db,&id,JobState::Running,"started",None)?;
                    Ok(id)
                };
                let digest="ba".repeat(32);
                let result=if kind==JobKind::Sha256 {serde_json::json!({"sha256":digest})} else {serde_json::json!({"passed":false})};
                let untouched=|db:&Connection| ->AppResult<()> {
                    let current=crate::files::get(db,&file.id)?.unwrap();
                    assert_eq!(current.sha256,None);
                    assert_eq!(current.quickcheck_status,QuickcheckStatus::NotRun);
                    Ok(())
                };
                let id=submit(c)?;
                transition(c,&id,JobState::CancelRequested,"cancel_requested",None)?;
                let cancelled=complete_check(c,&id,&result)?;
                assert_eq!(cancelled.state,JobState::Cancelled);
                assert_eq!(cancelled.result,None);
                untouched(c)?;
                let id=submit(c)?;
                assert!(complete_check(c,&id,&serde_json::json!({})).is_err());
                c.execute_batch("CREATE TEMP TRIGGER reject_done BEFORE INSERT ON job_events
                     WHEN NEW.message_code='completed' BEGIN SELECT RAISE(ABORT,'simulated failure'); END;").unwrap();
                assert!(complete_check(c,&id,&result).is_err());
                assert_eq!(get(c,&id)?.unwrap().state,JobState::Running);
                assert!(get(c,&id)?.unwrap().result.is_none());
                untouched(c)?;
                c.execute_batch("DROP TRIGGER reject_done").unwrap();
                let completed=complete_check(c,&id,&result)?;
                assert_eq!(completed.state,JobState::Completed);
                assert_eq!(completed.result,Some(result.clone()));
                assert!(complete_check(c,&id,&result).is_err());
                let updated=crate::files::get(c,&file.id)?.unwrap();
                if kind==JobKind::Sha256 {assert_eq!(updated.sha256,Some(digest));}
                else {assert_eq!(updated.quickcheck_status,QuickcheckStatus::Failed);}
                Ok(())
            }).unwrap();
        }
    }

    #[test]
    fn check_request_keys_cannot_alias_another_source_or_operation() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("checks.db")).unwrap();
        db.with(|c| {
            for (kind, key) in [(JobKind::Quickcheck, "q"), (JobKind::Sha256, "s")] {
                let mut n = nj(Some(key));
                n.kind = kind;
                n.output_path = None;
                n.params = serde_json::json!({"source_version":"abc"});
                let (accepted, created) = enqueue(c, &n)?;
                assert!(created);
                let (same, created) = enqueue(c, &n)?;
                assert!(!created);
                assert_eq!(accepted.id, same.id);
                for change in 0..4 {
                    let mut other = n.clone();
                    match change {
                        0 => other.kind = JobKind::Stats,
                        1 => other.input_path = Some("/data/elsewhere".into()),
                        2 => other.input_file_id = Some("new-registration".into()),
                        _ => other.params["source_version"] = "def".into(),
                    }
                    assert_eq!(enqueue(c, &other).unwrap_err().code, ErrorCode::Conflict);
                }
            }
            Ok(())
        })
        .unwrap();
    }

    fn failed_with_retry(c: &mut Connection) -> AppResult<(String, NewJob)> {
        let file = crate::files::insert(c, &crate::files::tests::sample("/data/x/s.cram"))?;
        let reference = crate::references::insert(
            c,
            &crate::references::NewReference {
                name: "source".into(),
                fasta_path: "/ref/source.fa".into(),
                ..Default::default()
            },
        )?;
        let mut n = nj(None);
        n.input_file_id = Some(file.id.clone());
        n.params = serde_json::json!({
            "checkpoint_id":CHECKPOINT,"file_id":file.id,"reference_id":reference.id,
            "request":{"resumable":true}
        });
        let (first, _) = insert(c, &n)?;
        transition(c, &first.id, JobState::Failed, "f", None)?;
        n.params["request"]["checkpoint_id"] = serde_json::json!(CHECKPOINT);
        Ok((first.id, n))
    }

    #[test]
    fn concurrent_discard_and_retry_cannot_both_start() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("race.db");
        let a = Db::open(&path).unwrap();
        let b = Db::open(&path).unwrap();
        let (first, retry) = a.with(failed_with_retry).unwrap();
        let gate = std::sync::Barrier::new(2);
        let (discard, queued) = std::thread::scope(|scope| {
            let t = scope.spawn(|| {
                gate.wait();
                a.with(|c| begin_discard(c, &first, CHECKPOINT))
            });
            gate.wait();
            let job = b.with(|c| insert(c, &retry));
            (t.join().unwrap(), job)
        });
        match (discard, queued) {
            (Ok(()), Err(e)) | (Err(e), Ok((_, true))) => assert_eq!(e.code, ErrorCode::Conflict),
            other => panic!("expected exactly one owner, got {other:?}"),
        }
    }

    #[test]
    fn interrupted_discard_is_recoverable_and_invalidates_stale_retries() {
        use crate::workflows;
        use genome_core::model::WorkflowState;
        Db::open_in_memory()
            .unwrap()
            .with(|c| {
                let (first, retry) = failed_with_retry(c)?;
                let mut wrong = retry.clone();
                wrong.kind = JobKind::BamToCram;
                assert_eq!(insert(c, &wrong).unwrap_err().code, ErrorCode::Conflict);
                let (second, _) = insert(c, &retry)?;
                transition(c, &second.id, JobState::Queued, "q", None)?;
                assert_eq!(insert(c, &retry).unwrap_err().code, ErrorCode::Conflict);
                assert_eq!(
                    begin_discard(c, &first, CHECKPOINT).unwrap_err().code,
                    ErrorCode::Conflict
                );
                let wf = workflows::insert(
                    c,
                    &workflows::NewWorkflow {
                        template_id: "genome_qc".into(),
                        title: "QC".into(),
                        input_file_id: retry.input_file_id.clone(),
                        output_dir: None,
                        cleanup_intermediates: false,
                        steps: vec![workflows::NewWorkflowStep {
                            tool_id: "convert".into(),
                            label: "convert".into(),
                            params: serde_json::json!({}),
                        }],
                    },
                )?;
                workflows::set_state(c, &wf.id, WorkflowState::Running, None)?;
                workflows::update_step(c, wf.steps[0].id, WorkflowState::Running, Some(&second.id), None, None)?;
                transition(c, &second.id, JobState::Running, "r", None)?;
                set_result(
                    c,
                    &second.id,
                    &serde_json::json!({"checkpoint":{"cleaned":false,"reused":2},"records":123}),
                )?;
                transition(c, &second.id, JobState::Completed, "done", None)?;
                assert_eq!(
                    begin_discard(c, &first, CHECKPOINT).unwrap_err().code,
                    ErrorCode::Conflict
                );
                workflows::set_state(c, &wf.id, WorkflowState::Completed, None)?;
                assert!(finish_discard(c, CHECKPOINT).is_err());
                begin_discard(c, &first, CHECKPOINT)?;
                assert_eq!(insert(c, &retry).unwrap_err().code, ErrorCode::Conflict);
                begin_discard(c, &second.id, CHECKPOINT)?;
                let updated = finish_discard(c, CHECKPOINT)?;
                assert_eq!(updated.len(), 2);
                for j in updated {
                    assert!(j.params.get("checkpoint_id").is_none() && j.params.get("discard_pending").is_none());
                    assert!(j.params["request"].get("checkpoint_id").is_none());
                    assert_eq!(j.params["request"]["reference_id"], retry.params["reference_id"]);
                    assert_eq!(j.params["request"]["resumable"], true);
                    if j.id == first {
                        assert!(j.result.is_none());
                    } else {
                        assert_eq!(
                            j.result.unwrap(),
                            serde_json::json!({"checkpoint":{"cleaned":true,"reused":2},"records":123})
                        );
                    }
                }
                assert_eq!(insert(c, &retry).unwrap_err().code, ErrorCode::Conflict);
                Ok(())
            })
            .unwrap();
    }

    #[test]
    fn successful_publish_removes_all_shared_checkpoint_handles() {
        Db::open_in_memory()
            .unwrap()
            .with(|c| {
                let (first, retry) = failed_with_retry(c)?;
                let (second, _) = insert(c, &retry)?;
                transition(c, &second.id, JobState::Queued, "q", None)?;
                transition(c, &second.id, JobState::Running, "r", None)?;
                let result = serde_json::json!({"checkpoint":{"cleaned":true,"reused":2},"records":123});
                set_result(c, &second.id, &result)?;
                let done = transition(c, &second.id, JobState::Completed, "done", None)?;
                assert_eq!(done.result, Some(result));
                assert!(done.params.get("checkpoint_id").is_none());
                let old = get(c, &first)?.unwrap();
                assert!(old.params.get("checkpoint_id").is_none() && old.result.is_none());
                assert_eq!(insert(c, &retry).unwrap_err().code, ErrorCode::Conflict);
                Ok(())
            })
            .unwrap();
    }

    #[test]
    fn active_jobs_hold_secondary_inputs_and_both_references() {
        use crate::{files, references};
        let db = Db::open_in_memory().unwrap();
        db.with(|c| {
            let input = files::insert(c, &files::tests::sample("/data/x/input.cram"))?;
            let other = files::insert(c, &files::tests::sample("/data/x/other.cram"))?;
            let mut refs = vec![];
            for name in ["source", "target"] {
                refs.push(
                    references::insert(
                        c,
                        &references::NewReference {
                            name: name.into(),
                            fasta_path: format!("/ref/{name}.fa"),
                            ..Default::default()
                        },
                    )?
                    .id,
                );
            }
            let mut pair = nj(None);
            pair.kind = JobKind::ToolRun;
            pair.input_file_id = Some(input.id.clone());
            pair.params = serde_json::json!({"file_id":input.id, "second_file_id":other.id});
            let (a, _) = insert(c, &pair)?;
            let mut realign = nj(None);
            realign.kind = JobKind::Realign;
            realign.input_file_id = Some(input.id.clone());
            realign.params = serde_json::json!({"reference_id":refs[0], "target_reference_id":refs[1]});
            let (b, _) = insert(c, &realign)?;
            let mut gtf = nj(None);
            gtf.kind = JobKind::GeneImport;
            gtf.params = serde_json::json!({"request":{"gene_import":{"reference_id":refs[1]}}});
            let (g, _) = insert(c, &gtf)?;
            for id in [&a.id, &b.id, &g.id] {
                transition(c, id, JobState::Queued, "q", None)?;
            }
            transition(c, &a.id, JobState::Running, "r", None)?;
            transition(c, &a.id, JobState::CancelRequested, "c", None)?;
            for (err, count) in [
                (files::delete_registration(c, &input.id).unwrap_err(), 2),
                (files::delete_registration(c, &other.id).unwrap_err(), 1),
                (references::delete(c, &refs[0]).unwrap_err(), 1),
                (references::delete(c, &refs[1]).unwrap_err(), 2),
            ] {
                assert_eq!(err.code, ErrorCode::InUse);
                assert_eq!(err.detail, Some(format!("profiles=0;files=0;jobs={count};workflows=0")));
            }
            transition(c, &a.id, JobState::Cancelled, "c", None)?;
            transition(c, &b.id, JobState::Interrupted, "i", None)?;
            transition(c, &g.id, JobState::Failed, "f", None)?;
            assert!(files::delete_registration(c, &other.id)?);
            references::delete(c, &refs[1])?;
            for request in [pair, realign, gtf] {
                assert_eq!(insert(c, &request).unwrap_err().code, ErrorCode::NotFound);
            }
            assert!(files::delete_registration(c, &input.id)?);
            references::delete(c, &refs[0])?;
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn workflow_protects_the_output_between_job_and_step_completion() {
        use crate::{files, workflows};
        use genome_core::model::WorkflowState;
        let db = Db::open_in_memory().unwrap();
        db.with(|c| {
            let input = files::insert(c, &files::tests::sample("/data/x/s.cram"))?;
            let wf = workflows::insert(
                c,
                &workflows::NewWorkflow {
                    template_id: "genome_qc".into(),
                    title: "QC".into(),
                    input_file_id: Some(input.id.clone()),
                    output_dir: None,
                    cleanup_intermediates: false,
                    steps: vec![workflows::NewWorkflowStep {
                        tool_id: "realign".into(),
                        label: "realign".into(),
                        params: serde_json::json!({}),
                    }],
                },
            )?;
            let mut n = nj(None);
            n.kind = JobKind::Realign;
            n.input_file_id = Some(input.id);
            let (job, _) = insert(c, &n)?;
            workflows::set_state(c, &wf.id, WorkflowState::Running, None)?;
            workflows::update_step(c, wf.steps[0].id, WorkflowState::Running, Some(&job.id), None, None)?;
            transition(c, &job.id, JobState::Queued, "q", None)?;
            transition(c, &job.id, JobState::Running, "r", None)?;
            let output = files::insert(c, &files::tests::sample("/data/x/s.bam"))?;
            assert_eq!(
                files::delete_registration(c, &output.id).unwrap_err().code,
                ErrorCode::InUse
            );
            set_result(c, &job.id, &serde_json::json!({"output_file_id":output.id}))?;
            transition(c, &job.id, JobState::Completed, "done", None)?;
            let err = files::delete_registration(c, &output.id).unwrap_err();
            assert_eq!(err.detail.as_deref(), Some("profiles=0;files=0;jobs=0;workflows=1"));
            workflows::set_state(c, &wf.id, WorkflowState::Completed, None)?;
            assert!(files::delete_registration(c, &output.id)?);
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn concurrent_enqueue_and_removal_never_orphan_a_job() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("race.db");
        let a = Db::open(&path).unwrap();
        let b = Db::open(&path).unwrap();
        let id = a
            .with(|c| crate::files::insert(c, &crate::files::tests::sample("/data/x/s.cram")))
            .unwrap()
            .id;
        let mut n = nj(None);
        n.input_file_id = Some(id.clone());
        let gate = std::sync::Barrier::new(2);
        let (removed, enqueued) = std::thread::scope(|scope| {
            let t = scope.spawn(|| {
                gate.wait();
                a.with(|c| crate::files::delete_registration(c, &id))
            });
            gate.wait();
            let job = b.with(|c| insert(c, &n));
            (t.join().unwrap(), job)
        });
        match removed {
            Ok(true) => assert_eq!(enqueued.unwrap_err().code, ErrorCode::NotFound),
            Err(e) => {
                assert_eq!(e.code, ErrorCode::InUse);
                assert!(enqueued.unwrap().1);
            }
            Ok(false) => panic!("registration was present before both writes"),
        }
    }

    #[test]
    fn enqueue_rolls_back_on_event_failure_and_never_requeues_a_duplicate() {
        Db::open_in_memory()
            .unwrap()
            .with(|c| {
                let job = nj(Some("same-submission"));
                c.execute_batch(
                    "CREATE TEMP TRIGGER reject_queue BEFORE INSERT ON job_events
                 WHEN NEW.message_code='queued' BEGIN SELECT RAISE(ABORT, 'simulated failure'); END;",
                )
                .unwrap();
                assert!(enqueue(c, &job).is_err());
                assert_eq!(list(c, "all", 1, 1)?.1, 0);
                assert_eq!(
                    c.query_row("SELECT count(*) FROM job_events", [], |row| row.get::<_, i64>(0))
                        .unwrap(),
                    0
                );
                c.execute_batch("DROP TRIGGER reject_queue").unwrap();
                let (queued, fresh) = enqueue(c, &job)?;
                assert!(fresh);
                assert_eq!(queued.state, JobState::Queued);
                transition(c, &queued.id, JobState::CancelRequested, "cancel_requested", None)?;
                let (same, fresh) = enqueue(c, &job)?;
                assert!(!fresh);
                assert_eq!(same.id, queued.id);
                assert_eq!(same.state, JobState::CancelRequested);
                let history = events(c, &queued.id)?;
                assert_eq!(
                    history.iter().map(|e| e.message_code.as_str()).collect::<Vec<_>>(),
                    ["job_created", "validated", "queued", "cancel_requested"]
                );
                Ok(())
            })
            .unwrap();
    }

    #[test]
    fn concurrent_reads_zip_requests_cannot_claim_the_same_key_for_different_rows() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("receipts.db");
        let a = Db::open(&path).unwrap();
        let b = Db::open(&path).unwrap();
        let mut first = nj(Some("mr1ny2bo-46abcxyz-12"));
        first.kind = JobKind::ReadsZip;
        first.output_path = Some("/data/output.zip".into());
        first.params = serde_json::json!({"request":{"second_file_id":"first"}});
        let mut second = first.clone();
        second.params["request"]["second_file_id"] = "other".into();
        let gate = std::sync::Barrier::new(2);
        let (left, right) = std::thread::scope(|scope| {
            let t = scope.spawn(|| {
                gate.wait();
                a.with(|c| enqueue(c, &first))
            });
            gate.wait();
            let job = b.with(|c| enqueue(c, &second));
            (t.join().unwrap(), job)
        });
        let (active, duplicate, accepted) = match (left, right) {
            (Ok((j, true)), Err(e)) => (j, e, first),
            (Err(e), Ok((j, true))) => (j, e, second),
            _ => panic!("exactly one request should be accepted"),
        };
        assert_eq!(duplicate.code, ErrorCode::Conflict);
        b.with(|c| {
            let mut repeat = accepted;
            repeat.params["threads"] = 4.into();
            let (same, created) = enqueue(c, &repeat)?;
            assert!(!created);
            assert_eq!(same.id, active.id);
            assert_eq!(events(c, &same.id)?.len(), 3);
            repeat.output_path = Some("/data/different.zip".into());
            assert_eq!(enqueue(c, &repeat).unwrap_err().code, ErrorCode::Conflict);
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn two_connections_only_start_one_writer_and_a_terminal_job_releases_the_destination() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("archives.db");
        let a = Db::open(&path).unwrap();
        let b = Db::open(&path).unwrap();
        let mut one = nj(Some("window-1"));
        one.kind = JobKind::InstrumentZip;
        one.output_path = Some("/data/x/pack.zip".into());
        let mut two = one.clone();
        two.kind = JobKind::ReadsZip;
        two.client_request_id = Some("window-2".into());
        #[cfg(windows)]
        {
            two.output_path = Some("/data/x/PACK.zip".into());
        }
        let gate = std::sync::Barrier::new(2);
        let (left, right) = std::thread::scope(|scope| {
            let t = scope.spawn(|| {
                gate.wait();
                a.with(|c| enqueue(c, &one))
            });
            gate.wait();
            let job = b.with(|c| enqueue(c, &two));
            (t.join().unwrap(), job)
        });
        let (active, duplicate, first, other) = match (left, right) {
            (Ok((j, true)), Err(e)) => (j, e, &one, &two),
            (Err(e), Ok((j, true))) => (j, e, &two, &one),
            _ => panic!("expected exactly one new archive"),
        };
        assert_eq!(duplicate.code, ErrorCode::InUse);
        assert!(duplicate.detail.is_none());
        a.with(|c| {
            assert_eq!(list(c, "archive", 1, 10)?.1, 1);
            let (repeat, fresh) = enqueue(c, first)?;
            assert!(!fresh);
            assert_eq!(repeat.id, active.id);
            transition(c, &active.id, JobState::CancelRequested, "cancel_requested", None)?;
            assert_eq!(enqueue(c, other).unwrap_err().code, ErrorCode::InUse);
            transition(c, &active.id, JobState::Cancelled, "cancelled", None)?;
            assert!(enqueue(c, other)?.1);
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn cram_archive_reserves_the_destination_against_regular_conversions_in_both_orders() {
        Db::open_in_memory()
            .unwrap()
            .with(|c| {
                let mut cram = nj(None);
                cram.output_path = Some("/data/x/out.cram".into());
                cram.kind = JobKind::ReadsCram;
                let mut regular = cram.clone();
                regular.kind = JobKind::BamToCram;
                let j = enqueue(c, &cram)?.0;
                assert_eq!(enqueue(c, &regular).unwrap_err().code, ErrorCode::InUse);
                transition(c, &j.id, JobState::Failed, "publish_failed", None)?;
                enqueue(c, &regular)?;
                assert_eq!(enqueue(c, &cram).unwrap_err().code, ErrorCode::InUse);
                Ok(())
            })
            .unwrap();
    }

    #[test]
    fn archive_pages_include_checks_and_are_stable_with_tied_timestamps() {
        let db = Db::open_in_memory().unwrap();
        db.with(|c| {
            let mut ids = vec![];
            for i in 0..105 {
                let mut n = nj(None);
                n.kind = [
                    JobKind::ReadsCram,
                    JobKind::ReadsZip,
                    JobKind::InstrumentZip,
                    JobKind::PackVerify,
                ][i % 4];
                n.output_path = (n.kind != JobKind::PackVerify).then(|| format!("/data/x/job-{i}"));
                ids.push(insert(c, &n)?.0.id);
                insert(c, &nj(None))?;
            }
            c.execute("UPDATE jobs SET created_at='2026-01-01T00:00:00Z'", [])
                .map_err(db_err)?;
            let (first, total) = list(c, "archive", 1, 100)?;
            let (rest, total_late) = list(c, "archive", 2, 100)?;
            assert_eq!((total, total_late, first.len(), rest.len()), (105, 105, 100, 5));
            let actual: Vec<_> = first.into_iter().chain(rest).map(|job| job.id).collect();
            ids.reverse();
            assert_eq!(actual, ids);
            assert_eq!(list(c, "all", 1, 100)?.1, 210);
            Ok(())
        })
        .unwrap();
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
    fn restart_interrupts_legacy_checks_without_reviving_cancelled_ones() {
        Db::open_in_memory()
            .unwrap()
            .with(|c| {
                let mut current = Vec::new();
                let mut legacy = Vec::new();
                for kind in [JobKind::Sha256, JobKind::Quickcheck] {
                    let mut job = nj(None);
                    job.kind = kind;
                    job.output_path = None;
                    let cancelled = enqueue(c, &job)?.0;
                    transition(c, &cancelled.id, JobState::CancelRequested, "cancel_requested", None)?;
                    legacy.push(enqueue(c, &job)?.0.id);
                    job.params =
                        serde_json::json!({"source_version":"a".repeat(64),"source_bytes":4,"source_mtime":null});
                    current.push(enqueue(c, &job)?.0.id);
                }
                assert_eq!(recover_after_restart(c)?, current);
                assert_eq!(count_by_state(c, &[JobState::Cancelled])?, 2);
                for id in legacy {
                    let job = get(c, &id)?.unwrap();
                    assert_eq!(job.state, JobState::Interrupted);
                    assert_eq!(job.error_code.as_deref(), Some(ErrorCode::JobInterrupted.as_str()));
                    assert!(job.result.is_none());
                }
                Ok(())
            })
            .unwrap();
    }

    #[test]
    fn restart_recovers_the_full_queue_and_never_revives_a_cancelled_workflow() {
        use crate::workflows;
        use genome_core::model::WorkflowState;
        Db::open_in_memory()
            .unwrap()
            .with(|c| {
                let mut waiting = Vec::new();
                let mut running = Vec::new();
                for index in 0..207 {
                    let (q, _) = enqueue(c, &nj(None))?;
                    waiting.push(q.id);
                    let (j, _) = enqueue(c, &nj(None))?;
                    transition(c, &j.id, JobState::Running, "started", None)?;
                    if index == 0 {
                        transition(c, &j.id, JobState::Verifying, "verifying", None)?;
                    }
                    running.push(j.id);
                }
                let wf = workflows::insert(
                    c,
                    &workflows::NewWorkflow {
                        template_id: "genome_qc".into(),
                        title: "QC".into(),
                        input_file_id: None,
                        output_dir: None,
                        cleanup_intermediates: false,
                        steps: vec![workflows::NewWorkflowStep {
                            tool_id: "stats".into(),
                            label: "stats".into(),
                            params: serde_json::json!({}),
                        }],
                    },
                )?;
                let (child, _) = enqueue(c, &nj(None))?;
                workflows::update_step(c, wf.steps[0].id, WorkflowState::Running, Some(&child.id), None, None)?;
                workflows::set_state(c, &wf.id, WorkflowState::Cancelled, None)?;
                let (stopping, _) = enqueue(c, &nj(None))?;
                transition(c, &stopping.id, JobState::CancelRequested, "stop", None)?;
                transition(c, &stopping.id, JobState::Cancelling, "clean", None)?;
                // A failed recovery must not leave half a queue modified.
                c.execute_batch(
                    "CREATE TEMP TRIGGER reject_stop BEFORE INSERT ON job_events
                 WHEN NEW.message_code='cancelled_on_restart' BEGIN SELECT RAISE(ABORT,'simulated'); END;",
                )
                .unwrap();
                assert!(recover_after_restart(c).is_err());
                let original = get(c, &running[0])?.unwrap();
                assert_eq!(original.state, JobState::Verifying);
                assert!(original.error_code.is_none());
                c.execute_batch("DROP TRIGGER reject_stop").unwrap();
                for _ in 0..2 {
                    let mut recovered = recover_after_restart(c)?;
                    waiting.sort();
                    recovered.sort();
                    assert_eq!(recovered, waiting);
                    assert_eq!(count_by_state(c, &[JobState::Interrupted])?, running.len() as u64);
                    for id in [&child.id, &stopping.id] {
                        assert_eq!(get(c, id)?.unwrap().state, JobState::Cancelled);
                        assert_eq!(
                            events(c, id)?
                                .iter()
                                .filter(|e| e.message_code == "cancelled_on_restart")
                                .count(),
                            1
                        );
                    }
                }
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
