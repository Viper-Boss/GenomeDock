// SPDX-License-Identifier: AGPL-3.0-only
//! The relationship is to a registration, never to a reusable path or name.

use crate::db_err;
use genome_core::model::{JobKind, JobState};
use genome_core::paths::PathPolicy;
use genome_core::{AppError, AppResult, ErrorCode};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use std::path::Path;

const PAGE_SIZE: u32 = 6;

pub enum Filter {
    All,
    Input,
    Output,
}

#[derive(Debug, Serialize)]
pub struct Page {
    pub items: Vec<Entry>,
    pub page: u32,
    pub page_size: u32,
    pub total: u64,
}

/// Deliberately not a Job. Titles, commands, results and even some tool
/// version records can contain sample data or paths.
#[derive(Debug, Serialize)]
pub struct Entry {
    pub id: String,
    pub role: String,
    pub kind: JobKind,
    pub state: JobState,
    pub created_at: String,
    pub plugin: Option<&'static str>,
    pub quickcheck_passed: Option<bool>,
}

// Restrict each JSON key to the producers that actually store a registration
// there. An arbitrary request's second_file_id or a stats result's file_id is
// not evidence. CASE short-circuits before inspecting large unrelated reports.
// Materialize only row IDs and relationship codes for counts and pagination.
const QUERY: &str = "
WITH related AS MATERIALIZED (
  SELECT rowid AS rid, CASE
    WHEN input_file_id = ?1 THEN 'input'
    WHEN type IN ('reads_zip','reads_cram','tool_run') AND json_valid(params_json)
      AND json_extract(params_json,'$.second_file_id') = ?1 THEN 'second'
    WHEN state = 'completed' AND error_code IS NULL
       AND type IN ('cram_to_bam','bam_to_cram','sam_to_bam','bam_to_sam','reads_cram',
                    'realign','vcf_bgzip','vcf_filter','vcf_normalize','vcf_liftover',
                    'clinvar_annotate','tool_run') AND json_valid(result_json) THEN
      CASE
        WHEN type='vcf_filter' AND json_extract(result_json,'$.file_id') = ?1 THEN 'output'
        WHEN type='vcf_liftover' AND json_extract(result_json,'$.rejected_file_id') = ?1 THEN 'rejected'
        WHEN json_extract(result_json,'$.output_file_id') = ?1 THEN 'output'
        WHEN type='tool_run' AND json_type(result_json,'$.output_file_ids')='array'
           AND EXISTS (SELECT 1 FROM json_each(result_json,'$.output_file_ids')
                         WHERE type='text' AND value=?1) THEN 'output'
      END
  END AS role
  FROM jobs
), matches AS MATERIALIZED (
  SELECT rid, role FROM related
  WHERE role IS NOT NULL AND (?2='all'
      OR (?2='input' AND role IN ('input','second'))
      OR (?2='output' AND role IN ('output','rejected')))
), selected AS (
  SELECT rid, role FROM matches JOIN jobs ON jobs.rowid=rid
  ORDER BY created_at DESC, rid DESC LIMIT ?3 OFFSET ?4
)
SELECT sizes.total, j.id, selected.role, j.type, j.state, j.created_at,
  CASE WHEN j.type='tool_run' AND json_valid(j.params_json)
      THEN json_extract(j.params_json,'$.tool_id') END,
  CASE WHEN j.type='quickcheck' AND j.state='completed' AND j.error_code IS NULL AND json_valid(j.result_json)
      THEN CASE
        WHEN json_type(j.result_json,'$.passed') IN ('true','false')
         AND (json_type(j.result_json,'$.exit_code') IS NULL
           OR (json_type(j.result_json,'$.exit_code')='integer'
             AND (json_extract(j.result_json,'$.exit_code')=0) = json_extract(j.result_json,'$.passed')))
        THEN json_extract(j.result_json,'$.passed')
      END
  END
FROM (SELECT count(*) AS total FROM matches) sizes
LEFT JOIN selected ON TRUE LEFT JOIN jobs j ON j.rowid=selected.rid
ORDER BY j.created_at DESC, selected.rid DESC";

pub fn list(conn: &mut Connection, policy: &PathPolicy, id: &str, filter: Filter, page: u32) -> AppResult<Page> {
    let tx = conn.transaction().map_err(db_err)?;
    let path: String = tx
        .query_row("SELECT canonical_path FROM files WHERE id=?1", [id], |r| r.get(0))
        .optional()
        .map_err(db_err)?
        .ok_or_else(AppError::not_found)?;
    // Only the saved path is inspected. The file itself may no longer exist.
    policy
        .check_resolved(Path::new(&path))
        .map_err(|_| AppError::new(ErrorCode::PathForbidden))?;
    let filter = match filter {
        Filter::All => "all",
        Filter::Input => "input",
        Filter::Output => "output",
    };
    let offset = i64::from(page.saturating_sub(1)) * i64::from(PAGE_SIZE);
    let mut stmt = tx.prepare_cached(QUERY).map_err(db_err)?;
    let mut rows = stmt.query(params![id, filter, PAGE_SIZE, offset]).map_err(db_err)?;
    let mut items = Vec::new();
    let mut total = 0;
    let invalid = || AppError::new(ErrorCode::Internal);
    while let Some(row) = rows.next().map_err(db_err)? {
        total = row.get(0).map_err(db_err)?;
        let Some(id) = row.get::<_, Option<String>>(1).map_err(db_err)? else {
            continue;
        };
        let kind = JobKind::parse(&row.get::<_, String>(3).map_err(db_err)?).ok_or_else(invalid)?;
        let state = JobState::parse(&row.get::<_, String>(4).map_err(db_err)?).ok_or_else(invalid)?;
        let created_at: String = row.get(5).map_err(db_err)?;
        if id.is_empty()
            || id.len() > 128
            || !id
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))
            || chrono::DateTime::parse_from_rfc3339(&created_at).is_err()
        {
            return Err(invalid());
        }
        let plugin = match row.get_ref(6).map_err(db_err)?.as_str().ok() {
            Some("seqkit_stats") => Some("SeqKit"),
            Some("fastp_qc") => Some("fastp"),
            Some("mosdepth_depth") => Some("mosdepth"),
            Some("plink2_export") => Some("PLINK 2"),
            Some("snpeff_annotate") => Some("SnpEff"),
            _ => None,
        };
        items.push(Entry {
            id,
            role: row.get(2).map_err(db_err)?,
            kind,
            state,
            created_at,
            plugin,
            quickcheck_passed: row.get(7).map_err(db_err)?,
        });
    }
    Ok(Page {
        items,
        page,
        page_size: PAGE_SIZE,
        total,
    })
}
