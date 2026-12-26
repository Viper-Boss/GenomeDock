// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Viper-Boss and GenomeDock contributors

//! Persistence for multi-step bioinformatics workflows.

use crate::{db_err, json_col, new_id, now, to_json};
use genome_core::model::{WorkflowRecord, WorkflowState, WorkflowStepRecord};
use genome_core::AppResult;
use rusqlite::{params, Connection, OptionalExtension, Row};

pub struct NewWorkflow {
    pub template_id: String,
    pub title: String,
    pub input_file_id: Option<String>,
    pub output_dir: Option<String>,
    pub cleanup_intermediates: bool,
    pub steps: Vec<NewWorkflowStep>,
}

pub struct NewWorkflowStep {
    pub tool_id: String,
    pub label: String,
    pub params: serde_json::Value,
}

fn row_to_step(r: &Row) -> rusqlite::Result<WorkflowStepRecord> {
    let st: String = r.get(6)?;
    Ok(WorkflowStepRecord {
        id: r.get(0)?,
        workflow_id: r.get(1)?,
        step_index: r.get::<_, i64>(2)? as u32,
        tool_id: r.get(3)?,
        label: r.get(4)?,
        job_id: r.get(5)?,
        state: WorkflowState::parse(&st).unwrap_or(WorkflowState::Pending),
        output_file_id: r.get(7)?,
        error_message: r.get(8)?,
        params: json_col(r.get(9)?).unwrap_or_else(|| serde_json::json!({})),
    })
}

fn row_to_workflow(r: &Row) -> rusqlite::Result<WorkflowRecord> {
    let st: String = r.get(3)?;
    Ok(WorkflowRecord {
        id: r.get(0)?,
        template_id: r.get(1)?,
        title: r.get(2)?,
        state: WorkflowState::parse(&st).unwrap_or(WorkflowState::Pending),
        input_file_id: r.get(4)?,
        output_dir: r.get(5)?,
        cleanup_intermediates: r.get::<_, i64>(6)? != 0,
        created_at: r.get(7)?,
        finished_at: r.get(8)?,
        error_message: r.get(9)?,
        steps: vec![],
    })
}

pub fn steps_for(conn: &Connection, workflow_id: &str) -> AppResult<Vec<WorkflowStepRecord>> {
    let mut stmt = conn
        .prepare(
            "SELECT id, workflow_id, step_index, tool_id, label, job_id, state, output_file_id, error_message, params_json
             FROM workflow_steps WHERE workflow_id = ?1 ORDER BY step_index",
        )
        .map_err(db_err)?;
    let rows = stmt
        .query_map([workflow_id], row_to_step)
        .map_err(db_err)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(db_err)?;
    Ok(rows)
}

pub fn insert(conn: &mut Connection, nw: &NewWorkflow) -> AppResult<WorkflowRecord> {
    let id = new_id();
    let t = now();
    let tx = conn.transaction().map_err(db_err)?;
    tx.execute(
        "INSERT INTO workflows (id, template_id, title, state, input_file_id, output_dir, cleanup_intermediates, created_at)
         VALUES (?1, ?2, ?3, 'pending', ?4, ?5, ?6, ?7)",
        params![
            id,
            nw.template_id,
            nw.title,
            nw.input_file_id,
            nw.output_dir,
            nw.cleanup_intermediates as i64,
            t
        ],
    )
    .map_err(db_err)?;
    for (i, s) in nw.steps.iter().enumerate() {
        tx.execute(
            "INSERT INTO workflow_steps (workflow_id, step_index, tool_id, label, state, params_json)
             VALUES (?1, ?2, ?3, ?4, 'pending', ?5)",
            params![id, i as i64, s.tool_id, s.label, to_json(&s.params)],
        )
        .map_err(db_err)?;
    }
    tx.commit().map_err(db_err)?;
    get(conn, &id)?.ok_or_else(genome_core::AppError::not_found)
}

pub fn get(conn: &Connection, id: &str) -> AppResult<Option<WorkflowRecord>> {
    let mut wf = conn
        .query_row(
            "SELECT id, template_id, title, state, input_file_id, output_dir, cleanup_intermediates, created_at, finished_at, error_message
             FROM workflows WHERE id = ?1",
            [id],
            row_to_workflow,
        )
        .optional()
        .map_err(db_err)?;
    if let Some(ref mut w) = wf {
        w.steps = steps_for(conn, &w.id)?;
    }
    Ok(wf)
}

pub fn list(conn: &Connection, limit: u32) -> AppResult<Vec<WorkflowRecord>> {
    let limit = limit.clamp(1, 100);
    let mut stmt = conn
        .prepare(&format!(
            "SELECT id, template_id, title, state, input_file_id, output_dir, cleanup_intermediates, created_at, finished_at, error_message
             FROM workflows ORDER BY created_at DESC LIMIT {limit}"
        ))
        .map_err(db_err)?;
    let mut wfs = stmt
        .query_map([], row_to_workflow)
        .map_err(db_err)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(db_err)?;
    for w in &mut wfs {
        w.steps = steps_for(conn, &w.id)?;
    }
    Ok(wfs)
}

pub fn set_state(conn: &Connection, id: &str, state: WorkflowState, error: Option<&str>) -> AppResult<()> {
    let finished = matches!(
        state,
        WorkflowState::Completed | WorkflowState::Failed | WorkflowState::Cancelled
    )
    .then(now);
    conn.execute(
        "UPDATE workflows SET state = ?2, finished_at = COALESCE(?3, finished_at), error_message = ?4 WHERE id = ?1 AND state NOT IN ('completed','cancelled')",
        params![id, state.as_str(), finished, error],
    )
    .map_err(db_err)?;
    Ok(())
}

pub fn update_step(
    conn: &Connection,
    step_id: i64,
    state: WorkflowState,
    job_id: Option<&str>,
    output_file_id: Option<&str>,
    error: Option<&str>,
) -> AppResult<()> {
    conn.execute(
        "UPDATE workflow_steps
         SET state = ?2,
             job_id = COALESCE(?3, job_id),
             output_file_id = COALESCE(?4, output_file_id),
             error_message = ?5
         WHERE id = ?1",
        params![step_id, state.as_str(), job_id, output_file_id, error],
    )
    .map_err(db_err)?;
    Ok(())
}

pub fn reset_workflow_for_resume(conn: &Connection, id: &str) -> AppResult<()> {
    let changed=conn.execute(
        "UPDATE workflows SET state = 'pending', finished_at = NULL, error_message = NULL WHERE id = ?1 AND state IN ('failed','cancelled')",
        [id],
    ).map_err(db_err)?;
    if changed != 1 {
        return Err(genome_core::AppError::new(genome_core::ErrorCode::Conflict));
    }
    conn.execute(
        "UPDATE workflow_steps SET state = 'pending', error_message = NULL,
        job_id=CASE WHEN workflow_id IN (SELECT id FROM workflows WHERE template_id='genome_qc') THEN job_id END,
        output_file_id=NULL WHERE workflow_id = ?1 AND state != 'completed'",
        [id],
    )
    .map_err(db_err)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Db;

    #[test]
    fn workflow_crud_and_resume() {
        let db = Db::open_in_memory().unwrap();
        db.with(|c| {
            let wf = insert(
                c,
                &NewWorkflow {
                    template_id: "fastq_qc_stats".into(),
                    title: "QC".into(),
                    input_file_id: Some("f1".into()),
                    output_dir: None,
                    cleanup_intermediates: false,
                    steps: vec![
                        NewWorkflowStep {
                            tool_id: "fastp_qc".into(),
                            label: "fastp".into(),
                            params: serde_json::json!({}),
                        },
                        NewWorkflowStep {
                            tool_id: "seqkit_stats".into(),
                            label: "seqkit".into(),
                            params: serde_json::json!({}),
                        },
                    ],
                },
            )?;
            assert_eq!(wf.steps.len(), 2);
            update_step(
                c,
                wf.steps[0].id,
                WorkflowState::Completed,
                Some("j1"),
                Some("f2"),
                None,
            )?;
            update_step(c, wf.steps[1].id, WorkflowState::Failed, Some("j2"), None, Some("boom"))?;
            set_state(c, &wf.id, WorkflowState::Failed, Some("boom"))?;
            reset_workflow_for_resume(c, &wf.id)?;
            let w2 = get(c, &wf.id)?.unwrap();
            assert_eq!(w2.state, WorkflowState::Pending);
            assert_eq!(w2.steps[0].state, WorkflowState::Completed);
            assert_eq!(w2.steps[1].state, WorkflowState::Pending);
            Ok(())
        })
        .unwrap();
    }
}
