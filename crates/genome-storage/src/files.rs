// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Viper-Boss and GenomeDock contributors

//! Registered genome files. Registration never copies or moves user data.

use crate::{db_err, json_col, new_id, now, to_json};
use genome_core::format::FileFormat;
use genome_core::header::SamHeader;
use genome_core::model::{FileRecord, QuickcheckStatus};
use genome_core::paths::redact_path;
use genome_core::reference::BuildGuess;
use genome_core::{AppError, AppResult};
use rusqlite::{params, Connection, OptionalExtension, Row};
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
        args.push(format!("%{}%", s.trim().replace('%', "\\%").replace('_', "\\_")));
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
            "SELECT {COLS} FROM files WHERE {w} ORDER BY {order} LIMIT {page_size} OFFSET {offset}"
        ))
        .map_err(db_err)?;
    let rows = stmt
        .query_map(rusqlite::params_from_iter(args.iter()), row_to_file)
        .map_err(db_err)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(db_err)?;
    Ok((rows, total as u64))
}

pub fn count(conn: &Connection) -> AppResult<u64> {
    conn.query_row("SELECT COUNT(*) FROM files", [], |r| r.get::<_, i64>(0))
        .map(|v| v as u64)
        .map_err(db_err)
}

/// Remove only the registration row; the file on disk is never touched.
pub fn delete_registration(conn: &Connection, id: &str) -> AppResult<bool> {
    let n = conn.execute("DELETE FROM files WHERE id = ?1", [id]).map_err(db_err)?;
    Ok(n > 0)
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
    conn.execute(
        "UPDATE files SET reference_id = ?2 WHERE id = ?1",
        params![id, reference_id],
    )
    .map_err(db_err)?;
    Ok(())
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
