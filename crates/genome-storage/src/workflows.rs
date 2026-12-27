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
    let tx = conn
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .map_err(db_err)?;
    crate::files::check_inputs(&tx, nw.input_file_id.as_deref(), &serde_json::Value::Null)?;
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
        crate::files::check_inputs(&tx, None, &s.params)?;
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
    let changed = conn
        .execute(
            "UPDATE workflow_steps
         SET state = ?2,
             job_id = COALESCE(?3, job_id),
             output_file_id = COALESCE(?4, output_file_id),
             error_message = ?5
         WHERE id = ?1 AND (?4 IS NULL OR EXISTS (SELECT 1 FROM files WHERE id=?4))",
            params![step_id, state.as_str(), job_id, output_file_id, error],
        )
        .map_err(db_err)?;
    if changed == 0 {
        return Err(genome_core::AppError::not_found());
    }
    Ok(())
}

pub fn reset_workflow_for_resume(conn: &mut Connection, id: &str) -> AppResult<()> {
    let tx = conn
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .map_err(db_err)?;
    let changed = tx
        .execute(
            "UPDATE workflows SET state = 'pending', finished_at = NULL, error_message = NULL
         WHERE id = ?1 AND state IN ('failed','cancelled')",
            [id],
        )
        .map_err(db_err)?;
    if changed != 1 {
        return Err(genome_core::AppError::new(genome_core::ErrorCode::Conflict));
    }
    tx.execute(
        "UPDATE workflow_steps SET state = 'pending', error_message = NULL,
        job_id=CASE WHEN workflow_id IN (SELECT id FROM workflows WHERE template_id='genome_qc') THEN job_id END,
        output_file_id=NULL WHERE workflow_id = ?1 AND state != 'completed'",
        [id],
    )
    .map_err(db_err)?;
    // A failed or cancelled workflow does not permanently pin inputs. If
    // anything was removed, roll back without discarding its recovery state.
    let wf = get(&tx, id)?.ok_or_else(genome_core::AppError::not_found)?;
    crate::files::check_inputs(&tx, wf.input_file_id.as_deref(), &serde_json::Value::Null)?;
    for step in wf.steps {
        crate::files::check_inputs(&tx, step.output_file_id.as_deref(), &step.params)?;
    }
    tx.commit().map_err(db_err)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Db;

    #[test]
    fn workflow_crud_and_resume() {
        let db = Db::open_in_memory().unwrap();
        db.with(|c| {
            let input = crate::files::insert(c, &crate::files::tests::sample("/x/input.fq"))?;
            let output = crate::files::insert(c, &crate::files::tests::sample("/x/output.fq"))?;
            let wf = insert(
                c,
                &NewWorkflow {
                    template_id: "fastq_qc_stats".into(),
                    title: "QC".into(),
                    input_file_id: Some(input.id.clone()),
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
                Some(&output.id),
                None,
            )?;
            update_step(c, wf.steps[1].id, WorkflowState::Failed, Some("j2"), None, Some("boom"))?;
            set_state(c, &wf.id, WorkflowState::Failed, Some("boom"))?;
            reset_workflow_for_resume(c, &wf.id)?;
            let w2 = get(c, &wf.id)?.unwrap();
            assert_eq!(w2.state, WorkflowState::Pending);
            assert_eq!(w2.steps[0].state, WorkflowState::Completed);
            assert_eq!(w2.steps[1].state, WorkflowState::Pending);
            for id in [&input.id, &output.id] {
                let err = crate::files::delete_registration(c, id).unwrap_err();
                assert_eq!(err.detail.as_deref(), Some("profiles=0;files=0;jobs=0;workflows=1"));
            }
            set_state(c, &wf.id, WorkflowState::Cancelled, Some("stopped"))?;
            assert!(crate::files::delete_registration(c, &output.id)?);
            let stale = update_step(
                c,
                wf.steps[1].id,
                WorkflowState::Completed,
                None,
                Some(&output.id),
                None,
            );
            assert_eq!(stale.unwrap_err().code, genome_core::ErrorCode::NotFound);
            assert_eq!(
                reset_workflow_for_resume(c, &wf.id).unwrap_err().code,
                genome_core::ErrorCode::NotFound
            );
            let cancelled = get(c, &wf.id)?.unwrap();
            assert_eq!(cancelled.state, WorkflowState::Cancelled);
            assert_eq!(cancelled.error_message.as_deref(), Some("stopped"));
            assert!(crate::files::delete_registration(c, &input.id)?);
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn planned_reference_is_counted_once_and_stale_plans_cannot_start() {
        use crate::references;
        let db = Db::open_in_memory().unwrap();
        db.with(|c| {
            let r = references::insert(
                c,
                &references::NewReference {
                    name: "target".into(),
                    fasta_path: "/ref/target.fa".into(),
                    ..Default::default()
                },
            )?;
            let f = crate::files::insert(c, &crate::files::tests::sample("/x/input.cram"))?;
            let plan = NewWorkflow {
                template_id: "genome_qc".into(),
                title: "QC".into(),
                input_file_id: Some(f.id),
                output_dir: None,
                cleanup_intermediates: false,
                steps: vec![
                    NewWorkflowStep {
                        tool_id: "realign".into(),
                        label: "realign".into(),
                        params: serde_json::json!({"target_reference_id":r.id}),
                    },
                    NewWorkflowStep {
                        tool_id: "stats".into(),
                        label: "stats".into(),
                        params: serde_json::json!({"reference_id":r.id}),
                    },
                ],
            };
            let wf = insert(c, &plan)?;
            let err = references::delete(c, &r.id).unwrap_err();
            assert_eq!(err.detail.as_deref(), Some("profiles=0;files=0;jobs=0;workflows=1"));
            set_state(c, &wf.id, WorkflowState::Failed, None)?;
            references::delete(c, &r.id)?;
            assert_eq!(insert(c, &plan).unwrap_err().code, genome_core::ErrorCode::NotFound);
            assert_eq!(list(c, 5)?.len(), 1);
            Ok(())
        })
        .unwrap();
    }
}
