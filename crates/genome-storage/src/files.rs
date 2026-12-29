// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Viper-Boss and GenomeDock contributors

//! Registered genome files. Registration never copies or moves user data.

use crate::{db_err, json_col, new_id, now, to_json};
use genome_core::format::FileFormat;
use genome_core::header::SamHeader;
use genome_core::model::{FileRecord, QuickcheckStatus};
use genome_core::paths::redact_path;
use genome_core::reference::BuildGuess;
use genome_core::{AppError, AppResult, ErrorCode};
use rusqlite::{params, Connection, OptionalExtension, Row, TransactionBehavior};
use std::path::Path;

#[derive(Debug, Clone)]
pub struct NewFile {
    pub display_name: String,
    pub canonical_path: String,
    pub format: FileFormat,
    pub format_version: Option<String>,
    pub bgzf: bool,
    pub gvcf: bool,
    pub extension_mismatch: bool,
    pub byte_size: u64,
    pub mtime: Option<String>,
    pub header: Option<SamHeader>,
    pub build_guess: Option<BuildGuess>,
    pub declared_depth: Option<f64>,
    pub declared_depth_source: Option<String>,
    pub index_path: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct FileQuery {
    pub search: Option<String>,
    pub format: Option<String>,
    /// "matched" | "unmatched"
    pub reference: Option<String>,
    /// "name" | "size" | "created" (default created desc)
    pub sort: Option<String>,
    pub page: u32,
    pub page_size: u32,
}

const COLS: &str = "id, display_name, canonical_path, format, format_version, bgzf, gvcf,
    extension_mismatch, byte_size, mtime, sort_order, header_json, build_guess_json,
    declared_depth, declared_depth_source, computed_depth, computed_depth_job_id,
    reference_id, index_path, quickcheck_status, sha256, stats_json, created_at";

fn row_to_file(r: &Row) -> rusqlite::Result<FileRecord> {
    let path: String = r.get(2)?;
    let format: String = r.get(3)?;
    let qc: String = r.get(19)?;
    Ok(FileRecord {
        id: r.get(0)?,
        display_name: r.get(1)?,
        path_redacted: redact_path(Path::new(&path)),
        exists: true,
        path,
        format: FileFormat::parse(&format).unwrap_or(FileFormat::Unknown),
        format_version: r.get(4)?,
        bgzf: r.get::<_, i64>(5)? != 0,
        gvcf: r.get::<_, i64>(6)? != 0,
        extension_mismatch: r.get::<_, i64>(7)? != 0,
        byte_size: r.get::<_, i64>(8)? as u64,
        mtime: r.get(9)?,
        sort_order: r.get(10)?,
        header: json_col(r.get(11)?),
        build_guess: json_col(r.get(12)?),
        declared_depth: r.get(13)?,
        declared_depth_source: r.get(14)?,
        computed_depth: r.get(15)?,
        computed_depth_job_id: r.get(16)?,
        reference_id: r.get(17)?,
        index_path: r.get(18)?,
        quickcheck_status: QuickcheckStatus::parse(&qc).unwrap_or(QuickcheckStatus::NotRun),
        sha256: r.get(20)?,
        stats_json: json_col(r.get(21)?),
        created_at: r.get(22)?,
    })
}

pub fn insert(conn: &Connection, f: &NewFile) -> AppResult<FileRecord> {
    let id = new_id();
    let sort_order = f.header.as_ref().and_then(|h| h.sort_order.clone());
    conn.execute(
        "INSERT INTO files (id, display_name, canonical_path, format, format_version, bgzf, gvcf,
            extension_mismatch, byte_size, mtime, sort_order, header_json, build_guess_json,
            declared_depth, declared_depth_source, index_path, quickcheck_status, created_at)
         VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,'not_run',?17)",
        params![
            id,
            f.display_name,
            f.canonical_path,
            f.format.as_str(),
            f.format_version,
            f.bgzf as i64,
            f.gvcf as i64,
            f.extension_mismatch as i64,
            f.byte_size as i64,
            f.mtime,
            sort_order,
            f.header.as_ref().map(to_json),
            f.build_guess.as_ref().map(to_json),
            f.declared_depth,
            f.declared_depth_source,
            f.index_path,
            now(),
        ],
    )
    .map_err(|e| match e {
        rusqlite::Error::SqliteFailure(ref err, _) if err.code == rusqlite::ErrorCode::ConstraintViolation => {
            AppError::new(genome_core::ErrorCode::Conflict)
                .with_messages("该文件已经登记过", "This file is already registered")
        }
        e => db_err(e),
    })?;
    get(conn, &id)?.ok_or_else(AppError::not_found)
}

pub fn get(conn: &Connection, id: &str) -> AppResult<Option<FileRecord>> {
    conn.query_row(&format!("SELECT {COLS} FROM files WHERE id = ?1"), [id], row_to_file)
        .optional()
        .map_err(db_err)
}

pub fn get_by_path(conn: &Connection, path: &str) -> AppResult<Option<FileRecord>> {
    conn.query_row(
        &format!("SELECT {COLS} FROM files WHERE canonical_path = ?1"),
        [path],
        row_to_file,
    )
    .optional()
    .map_err(db_err)
}

pub fn list(conn: &Connection, q: &FileQuery) -> AppResult<(Vec<FileRecord>, u64)> {
    let mut where_ = vec!["1=1".to_string()];
    let mut args: Vec<String> = Vec::new();
    if let Some(s) = q.search.as_ref().filter(|s| !s.trim().is_empty()) {
        args.push(format!(
            "%{}%",
            s.trim().replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_")
        ));
        where_.push(format!("display_name LIKE ?{} ESCAPE '\\'", args.len()));
    }
    if let Some(f) = q.format.as_ref().filter(|s| !s.is_empty()) {
        args.push(f.clone());
        where_.push(format!("format = ?{}", args.len()));
    }
    match q.reference.as_deref() {
        Some("matched") => where_.push("reference_id IS NOT NULL".into()),
        Some("unmatched") => where_.push("reference_id IS NULL".into()),
        _ => {}
    }
    let order = match q.sort.as_deref() {
        Some("name") => "display_name COLLATE NOCASE ASC",
        Some("size") => "byte_size DESC",
        _ => "created_at DESC",
    };
    let w = where_.join(" AND ");
    let total: i64 = conn
        .query_row(
            &format!("SELECT COUNT(*) FROM files WHERE {w}"),
            rusqlite::params_from_iter(args.iter()),
            |r| r.get(0),
        )
        .map_err(db_err)?;
    let page_size = q.page_size.clamp(1, 200);
    let offset = q.page.saturating_sub(1) as i64 * page_size as i64;
    let mut stmt = conn
        .prepare(&format!(
            "SELECT {COLS} FROM files WHERE {w} ORDER BY {order}, id ASC LIMIT {page_size} OFFSET {offset}"
        ))
        .map_err(db_err)?;
    let rows = stmt
        .query_map(rusqlite::params_from_iter(args.iter()), row_to_file)
        .map_err(db_err)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(db_err)?;
    Ok((rows, total as u64))
}

/// Internal inputs for a user-requested registration review. In particular,
/// do not parse every file's SAM header and statistics for a library scan.
pub struct ReviewInput {
    pub id: String,
    pub name: String,
    pub path: String,
    pub format: FileFormat,
    pub bytes: u64,
    pub mtime: Option<String>,
    pub sha256: Option<String>,
    pub extension_mismatch: bool,
    pub quickcheck_failed: bool,
    pub checksum_conflict: bool,
}

/// A failed checksum conflict leaves the old digest intact for recovery.
/// It must not be presented as current evidence. Use the order of committed
/// terminal events, not submission times (jobs can overlap). Cancellation,
/// quick checks and retryable read failures cannot clear the warning.
pub fn checksum_conflicts(conn: &Connection, id: Option<&str>) -> AppResult<std::collections::HashSet<String>> {
    let mut stmt = conn
        .prepare(
            "SELECT j.input_file_id
         FROM jobs j JOIN job_events e ON e.job_id=j.id AND e.new_state=j.state
         WHERE j.type='sha256' AND j.input_file_id IS NOT NULL
           AND (?1 IS NULL OR j.input_file_id=?1)
           AND (j.state='completed' OR (j.state='failed' AND j.error_code='CONFLICT'))
         GROUP BY j.input_file_id
         HAVING MAX(CASE WHEN j.state='failed' THEN e.id ELSE 0 END)
              > MAX(CASE WHEN j.state='completed' THEN e.id ELSE 0 END)",
        )
        .map_err(db_err)?;
    let rows = stmt.query_map([id], |r| r.get(0)).map_err(db_err)?;
    rows.collect::<Result<_, _>>().map_err(db_err)
}

pub fn review_inputs(conn: &Connection, limit: u32) -> AppResult<Vec<ReviewInput>> {
    let conflicts = checksum_conflicts(conn, None)?;
    let mut stmt = conn
        .prepare(
            "SELECT id, display_name, canonical_path, format, byte_size, mtime, sha256,
                    extension_mismatch, quickcheck_status
             FROM files ORDER BY id LIMIT ?1",
        )
        .map_err(db_err)?;
    let rows = stmt
        .query_map([limit], |r| {
            let id: String = r.get(0)?;
            Ok(ReviewInput {
                checksum_conflict: conflicts.contains(&id),
                id,
                name: r.get(1)?,
                path: r.get(2)?,
                format: FileFormat::parse(&r.get::<_, String>(3)?).unwrap_or(FileFormat::Unknown),
                bytes: r.get(4)?,
                mtime: r.get(5)?,
                sha256: r.get(6)?,
                extension_mismatch: r.get(7)?,
                quickcheck_failed: r.get::<_, String>(8)? == "failed",
            })
        })
        .map_err(db_err)?;
    rows.collect::<Result<Vec<_>, _>>().map_err(db_err)
}

pub fn count(conn: &Connection) -> AppResult<u64> {
    conn.query_row("SELECT COUNT(*) FROM files", [], |r| r.get::<_, i64>(0))
        .map(|v| v as u64)
        .map_err(db_err)
}

/// Recheck planned inputs *inside* the job/workflow write transaction. A
/// registration can disappear while a service is preparing the operation.
pub(crate) fn check_inputs(conn: &Connection, input: Option<&str>, params: &serde_json::Value) -> AppResult<()> {
    for id in [input, params["file_id"].as_str(), params["second_file_id"].as_str()]
        .into_iter()
        .flatten()
    {
        if !conn
            .prepare_cached("SELECT 1 FROM files WHERE id=?1")
            .and_then(|mut q| q.exists([id]))
            .map_err(db_err)?
        {
            return Err(AppError::not_found());
        }
    }
    for id in [
        params["reference_id"].as_str(),
        params["target_reference_id"].as_str(),
        params["request"]["gene_import"]["reference_id"].as_str(),
    ]
    .into_iter()
    .flatten()
    {
        if !conn
            .prepare_cached("SELECT 1 FROM reference_genomes WHERE id=?1")
            .and_then(|mut q| q.exists([id]))
            .map_err(db_err)?
        {
            return Err(AppError::not_found());
        }
    }
    Ok(())
}

pub(crate) enum Registration<'a> {
    File(&'a str),
    Reference(&'a str),
}

impl Registration<'_> {
    /// Both kinds of registration share these links. Take the SQLite writer
    /// lock before counting them, even if two app instances share the DB.
    pub(crate) fn remove(self, conn: &mut Connection) -> AppResult<bool> {
        let (file, reference, id, sql) = match self {
            Self::File(id) => (Some(id), None, id, "DELETE FROM files WHERE id=?1"),
            Self::Reference(id) => (None, Some(id), id, "DELETE FROM reference_genomes WHERE id=?1"),
        };
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(db_err)?;
        // Revoking consent keeps the source binding. Terminal job history and
        // cached reference matches are not dependencies. Count a workflow only
        // once, including the handoff before its completed step records output.
        let (profiles, files, jobs, workflows): (i64, i64, i64, i64) = tx.query_row(
            "SELECT
             (SELECT COUNT(*) FROM personal_profiles WHERE vcf=?1 OR reference_id=?2),
             (SELECT COUNT(*) FROM files WHERE reference_id=?2),
             (SELECT COUNT(*) FROM jobs
                WHERE state NOT IN ('completed','failed','cancelled','interrupted')
                  AND (?1 IN (input_file_id, json_extract(params_json,'$.file_id'),
                              json_extract(params_json,'$.second_file_id'))
                    OR ?2 IN (json_extract(params_json,'$.reference_id'),
                              json_extract(params_json,'$.target_reference_id'),
                              json_extract(params_json,'$.request.gene_import.reference_id'))
                    OR output_path=(SELECT canonical_path FROM files WHERE id=?1))),
             (SELECT COUNT(*) FROM workflows w
                WHERE w.state IN ('pending','running')
                  AND (w.input_file_id=?1 OR EXISTS (
                    SELECT 1 FROM workflow_steps s LEFT JOIN jobs j ON j.id=s.job_id
                    WHERE s.workflow_id=w.id AND (
                        ?1 IN (s.output_file_id, json_extract(j.result_json,'$.output_file_id'),
                               json_extract(s.params_json,'$.file_id'), json_extract(s.params_json,'$.second_file_id'))
                     OR ?2 IN (json_extract(s.params_json,'$.reference_id'), json_extract(s.params_json,'$.target_reference_id'))
                    ))))",
            params![file, reference],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        ).map_err(db_err)?;
        if profiles + files + jobs + workflows > 0 {
            let mut zh = vec![];
            let mut en = vec![];
            for (n, cn, english) in [
                (profiles, "个人档案", "profiles"),
                (files, "关联文件", "linked files"),
                (jobs, "未结束任务", "active jobs"),
                (workflows, "未结束工作流", "active workflows"),
            ] {
                if n > 0 {
                    zh.push(format!("{cn} {n}"));
                    en.push(format!("{english} {n}"));
                }
            }
            return Err(AppError::new(ErrorCode::InUse)
                .with_messages(
                    format!("仍有关联，无法移除登记（{}）。", zh.join("、")),
                    format!(
                        "Cannot remove this registration while it is in use ({}).",
                        en.join(", ")
                    ),
                )
                .with_detail(format!(
                    "profiles={profiles};files={files};jobs={jobs};workflows={workflows}"
                )));
        }
        let removed = tx.execute(sql, [id]).map_err(db_err)? > 0;
        tx.commit().map_err(db_err)?;
        Ok(removed)
    }
}

/// Remove only the registration row; the file on disk is never touched.
pub fn delete_registration(conn: &mut Connection, id: &str) -> AppResult<bool> {
    Registration::File(id).remove(conn)
}

pub fn set_quickcheck(conn: &Connection, id: &str, status: QuickcheckStatus) -> AppResult<()> {
    conn.execute(
        "UPDATE files SET quickcheck_status = ?2 WHERE id = ?1",
        params![id, status.as_str()],
    )
    .map_err(db_err)?;
    Ok(())
}

pub fn set_index_path(conn: &Connection, id: &str, index: Option<&str>) -> AppResult<()> {
    conn.execute("UPDATE files SET index_path = ?2 WHERE id = ?1", params![id, index])
        .map_err(db_err)?;
    Ok(())
}

pub fn set_sha256(conn: &Connection, id: &str, sha: &str) -> AppResult<()> {
    conn.execute("UPDATE files SET sha256 = ?2 WHERE id = ?1", params![id, sha])
        .map_err(db_err)?;
    Ok(())
}

/// Merge a JSON object into `stats_json` under `key` (e.g. "flagstat").
pub fn merge_stats(conn: &Connection, id: &str, key: &str, value: serde_json::Value) -> AppResult<()> {
    let existing: Option<String> = conn
        .query_row("SELECT stats_json FROM files WHERE id = ?1", [id], |r| r.get(0))
        .optional()
        .map_err(db_err)?
        .flatten();
    let mut obj = existing
        .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
        .filter(|v| v.is_object())
        .unwrap_or_else(|| serde_json::json!({}));
    obj[key] = value;
    conn.execute(
        "UPDATE files SET stats_json = ?2 WHERE id = ?1",
        params![id, to_json(&obj)],
    )
    .map_err(db_err)?;
    Ok(())
}

pub fn set_computed_depth(conn: &Connection, id: &str, depth: f64, job_id: &str) -> AppResult<()> {
    conn.execute(
        "UPDATE files SET computed_depth = ?2, computed_depth_job_id = ?3 WHERE id = ?1",
        params![id, depth, job_id],
    )
    .map_err(db_err)?;
    Ok(())
}

pub fn set_reference(conn: &Connection, id: &str, reference_id: Option<&str>) -> AppResult<()> {
    let changed = conn
        .execute(
            "UPDATE files SET reference_id = ?2 WHERE id = ?1 AND
            (?2 IS NULL OR EXISTS (SELECT 1 FROM reference_genomes WHERE id=?2 AND validation_status='verified'))",
            params![id, reference_id],
        )
        .map_err(db_err)?;
    if changed == 0 {
        return Err(AppError::not_found());
    }
    Ok(())
}

/// A delayed automatic match must not overwrite the user's newer binding.
pub fn auto_bind(conn: &Connection, id: &str, reference_id: &str) -> AppResult<bool> {
    conn.execute(
        "UPDATE files SET reference_id=?2 WHERE id=?1 AND reference_id IS NULL
         AND EXISTS (SELECT 1 FROM reference_genomes WHERE id=?2 AND validation_status='verified')",
        params![id, reference_id],
    )
    .map(|n| n > 0)
    .map_err(db_err)
}

pub fn total_bytes(conn: &Connection) -> AppResult<u64> {
    conn.query_row("SELECT COALESCE(SUM(byte_size),0) FROM files", [], |r| {
        r.get::<_, i64>(0)
    })
    .map(|v| v as u64)
    .map_err(db_err)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::Db;

    pub(crate) fn sample(path: &str) -> NewFile {
        NewFile {
            display_name: "s.cram".into(),
            canonical_path: path.into(),
            format: FileFormat::Cram,
            format_version: Some("3.1".into()),
            bgzf: false,
            gvcf: false,
            extension_mismatch: false,
            byte_size: 100,
            mtime: None,
            header: Some(SamHeader::parse("@HD\tVN:1.6\tSO:coordinate\n")),
            build_guess: None,
            declared_depth: Some(30.0),
            declared_depth_source: Some("file_name".into()),
            index_path: None,
        }
    }

    #[test]
    fn profile_keeps_both_registrations_even_after_revocation() {
        use crate::references;
        let db = Db::open_in_memory().unwrap();
        db.with(|c| {
            let mut vcf = sample("/private/subj.vcf.gz");
            vcf.format = FileFormat::VcfGz;
            vcf.bgzf = true;
            let f = insert(c, &vcf)?;
            let r = references::insert(
                c,
                &references::NewReference {
                    name: "private-reference".into(),
                    fasta_path: "/private/ref.fa".into(),
                    ..Default::default()
                },
            )?;
            c.execute(
                "INSERT INTO personal_profiles (id,alias,vcf,reference_id,fingerprint,consent_at,created_at)
                       VALUES ('p','private-alias',?1,?2,'digest',?3,?3)",
                params![f.id, r.id, now()],
            )
            .unwrap();
            for _ in 0..2 {
                for err in [
                    delete_registration(c, &f.id).unwrap_err(),
                    references::delete(c, &r.id).unwrap_err(),
                ] {
                    assert_eq!(err.code, ErrorCode::InUse);
                    assert_eq!(err.detail.as_deref(), Some("profiles=1;files=0;jobs=0;workflows=0"));
                    assert!(err.message_zh.contains("个人档案 1"));
                    assert!(err.message_en.contains("profiles 1"));
                    let text = to_json(&err);
                    assert!(!text.contains("private") && !text.contains(&f.id) && !text.contains(&r.id));
                }
                c.execute("UPDATE personal_profiles SET consent_at=NULL", []).unwrap();
            }
            c.execute("DELETE FROM personal_profiles", []).unwrap();
            assert!(delete_registration(c, &f.id)?);
            references::delete(c, &r.id)
        })
        .unwrap();
    }

    #[test]
    fn file_search_treats_pattern_characters_as_text() {
        let db = Db::open_in_memory().unwrap();
        db.with(|c| {
            for (i, name) in [r"case\_50%_demo.cram", "caseA50B_demo.cram", "case_50_demo.cram"]
                .iter()
                .enumerate()
            {
                let mut f = sample(&format!("/data/file-{i}.cram"));
                f.display_name = (*name).into();
                insert(c, &f)?;
            }
            for (term, expected) in [(r"\_", 1), ("_50%", 1), ("case_50", 1), ("50", 3), ("missing", 0)] {
                let (_, count) = list(
                    c,
                    &FileQuery {
                        search: Some(term.into()),
                        page_size: 10,
                        ..Default::default()
                    },
                )?;
                assert_eq!(count, expected);
            }
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn insert_list_remove() {
        let db = Db::open_in_memory().unwrap();
        db.with(|c| {
            let f = insert(c, &sample("/data/a/s.cram"))?;
            assert_eq!(f.sort_order.as_deref(), Some("coordinate"));
            assert_eq!(f.path_redacted, "…/a/s.cram");
            // duplicate path is a conflict, not a crash
            let e = insert(c, &sample("/data/a/s.cram")).unwrap_err();
            assert_eq!(e.code, genome_core::ErrorCode::Conflict);
            insert(c, &sample("/data/b/t.cram"))?;
            let (rows, total) = list(
                c,
                &FileQuery {
                    page: 1,
                    page_size: 1,
                    ..Default::default()
                },
            )?;
            assert_eq!(total, 2);
            assert_eq!(rows.len(), 1);
            let (rows, _) = list(
                c,
                &FileQuery {
                    search: Some("s.cr".into()),
                    page: 1,
                    page_size: 50,
                    ..Default::default()
                },
            )?;
            assert_eq!(rows.len(), 2);
            merge_stats(c, &f.id, "flagstat", serde_json::json!({"total": 5}))?;
            merge_stats(c, &f.id, "idx", serde_json::json!(1))?;
            let g = get(c, &f.id)?.unwrap();
            assert_eq!(g.stats_json.unwrap()["flagstat"]["total"], 5);
            assert!(delete_registration(c, &f.id)?);
            assert_eq!(count(c)?, 1);
            Ok(())
        })
        .unwrap();
    }
}
