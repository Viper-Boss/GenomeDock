// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Viper-Boss and GenomeDock contributors

//! Reference genomes, their per-contig digests and file ↔ reference matches.

use crate::{db_err, json_col, new_id, now, to_json};
use genome_core::fasta::ContigDigest;
use genome_core::model::{FileReferenceMatch, ReferenceRecord, ValidationStatus};
use genome_core::reference::MatchReport;
use genome_core::{AppError, AppResult, ErrorCode};
use rusqlite::{params, Connection, OptionalExtension, Row};

#[derive(Debug, Clone, Default)]
pub struct NewReference {
    pub name: String,
    pub release_id: Option<String>,
    pub source_uri: Option<String>,
    pub fasta_path: String,
    pub total_bytes: u64,
    pub license_url: Option<String>,
    pub downloaded_at: Option<String>,
    pub manifest: Option<serde_json::Value>,
}

const COLS: &str = "r.id, r.name, r.release_id, r.source_uri, r.fasta_path, r.fai_path, r.seq_count,
    r.total_length, r.total_bytes, r.validation_status, r.downloaded_at, r.created_at, r.license_url,
    (SELECT COUNT(*) FROM files f WHERE f.reference_id = r.id)";

fn row_to_ref(r: &Row) -> rusqlite::Result<ReferenceRecord> {
    let status: String = r.get(9)?;
    Ok(ReferenceRecord {
        id: r.get(0)?,
        name: r.get(1)?,
        release_id: r.get(2)?,
        source_uri: r.get(3)?,
        fasta_path: r.get(4)?,
        fai_path: r.get(5)?,
        seq_count: r.get::<_, i64>(6)? as u64,
        total_length: r.get::<_, i64>(7)? as u64,
        total_bytes: r.get::<_, i64>(8)? as u64,
        validation_status: ValidationStatus::parse(&status).unwrap_or(ValidationStatus::Pending),
        downloaded_at: r.get(10)?,
        created_at: r.get(11)?,
        license_url: r.get(12)?,
        linked_files: r.get::<_, i64>(13)? as u64,
    })
}

pub fn insert(conn: &Connection, n: &NewReference) -> AppResult<ReferenceRecord> {
    let id = new_id();
    conn.execute(
        "INSERT INTO reference_genomes (id, name, release_id, source_uri, fasta_path, total_bytes,
            validation_status, downloaded_at, license_url, manifest_json, created_at)
         VALUES (?1,?2,?3,?4,?5,?6,'pending',?7,?8,?9,?10)",
        params![
            id,
            n.name,
            n.release_id,
            n.source_uri,
            n.fasta_path,
            n.total_bytes as i64,
            n.downloaded_at,
            n.license_url,
            n.manifest.as_ref().map(to_json),
            now()
        ],
    )
    .map_err(|e| match e {
        rusqlite::Error::SqliteFailure(ref err, _) if err.code == rusqlite::ErrorCode::ConstraintViolation => {
            AppError::new(ErrorCode::Conflict)
                .with_messages("该 FASTA 已导入为参考基因组", "This FASTA is already imported")
        }
        e => db_err(e),
    })?;
    get(conn, &id)?.ok_or_else(AppError::not_found)
}

pub fn get(conn: &Connection, id: &str) -> AppResult<Option<ReferenceRecord>> {
    conn.query_row(
        &format!("SELECT {COLS} FROM reference_genomes r WHERE r.id = ?1"),
        [id],
        row_to_ref,
    )
    .optional()
    .map_err(db_err)
}

pub fn list(conn: &Connection) -> AppResult<Vec<ReferenceRecord>> {
    let mut stmt = conn
        .prepare(&format!(
            "SELECT {COLS} FROM reference_genomes r ORDER BY r.created_at DESC"
        ))
        .map_err(db_err)?;
    let rows = stmt
        .query_map([], row_to_ref)
        .map_err(db_err)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(db_err)?;
    Ok(rows)
}

pub fn count_verified(conn: &Connection) -> AppResult<u64> {
    conn.query_row(
        "SELECT COUNT(*) FROM reference_genomes WHERE validation_status = 'verified'",
        [],
        |r| r.get::<_, i64>(0),
    )
    .map(|v| v as u64)
    .map_err(db_err)
}

pub fn set_status(conn: &Connection, id: &str, status: ValidationStatus) -> AppResult<()> {
    conn.execute(
        "UPDATE reference_genomes SET validation_status = ?2 WHERE id = ?1",
        params![id, status.as_str()],
    )
    .map_err(db_err)?;
    Ok(())
}

/// Store contig digests and mark the reference verified, atomically.
/// The registered source may be compressed. Keep the measured size of the
/// indexed FASTA so consumers can budget for a local working copy.
pub fn store_contigs(
    conn: &mut Connection,
    id: &str,
    contigs: &[ContigDigest],
    fai_path: Option<&str>,
    fasta_bytes: u64,
) -> AppResult<()> {
    let tx = conn.transaction().map_err(db_err)?;
    tx.execute("DELETE FROM reference_contigs WHERE reference_id = ?1", [id])
        .map_err(db_err)?;
    {
        let mut stmt = tx
            .prepare(
                "INSERT INTO reference_contigs (reference_id, sequence_name, sequence_length, md5)
                 VALUES (?1, ?2, ?3, ?4)",
            )
            .map_err(db_err)?;
        for c in contigs {
            stmt.execute(params![id, c.name, c.length as i64, c.md5])
                .map_err(db_err)?;
        }
    }
    let total: u64 = contigs.iter().map(|c| c.length).sum();
    tx.execute(
        "UPDATE reference_genomes SET seq_count = ?2, total_length = ?3, fai_path = ?4,
            total_bytes = ?5, validation_status = 'verified' WHERE id = ?1",
        params![id, contigs.len() as i64, total as i64, fai_path, fasta_bytes],
    )
    .map_err(db_err)?;
    tx.commit().map_err(db_err)
}

pub fn contigs(conn: &Connection, id: &str) -> AppResult<Vec<ContigDigest>> {
    let mut stmt = conn
        .prepare(
            "SELECT sequence_name, sequence_length, md5 FROM reference_contigs
             WHERE reference_id = ?1 ORDER BY id",
        )
        .map_err(db_err)?;
    let rows = stmt
        .query_map([id], |r| {
            Ok(ContigDigest {
                name: r.get(0)?,
                length: r.get::<_, i64>(1)? as u64,
                md5: r.get(2)?,
            })
        })
        .map_err(db_err)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(db_err)?;
    Ok(rows)
}

/// Keep removal idempotent, including cleanup after a failed import.
pub fn delete(conn: &mut Connection, id: &str) -> AppResult<()> {
    crate::files::Registration::Reference(id).remove(conn)?;
    Ok(())
}

pub fn save_match(conn: &Connection, file_id: &str, reference_id: &str, report: &MatchReport) -> AppResult<()> {
    let saved = conn
        .execute(
            "INSERT INTO file_reference_matches (file_id, reference_id, match_status, report_json, checked_at)
         SELECT ?1, ?2, ?3, ?4, ?5
         WHERE EXISTS (SELECT 1 FROM files WHERE id=?1)
           AND EXISTS (SELECT 1 FROM reference_genomes WHERE id=?2)
         ON CONFLICT(file_id, reference_id) DO UPDATE SET
           match_status = excluded.match_status, report_json = excluded.report_json,
           checked_at = excluded.checked_at",
            params![file_id, reference_id, report.status.as_str(), to_json(report), now()],
        )
        .map_err(db_err)?;
    if saved == 0 {
        return Err(AppError::not_found());
    }
    Ok(())
}

pub fn matches_for_file(conn: &Connection, file_id: &str) -> AppResult<Vec<FileReferenceMatch>> {
    let mut stmt = conn
        .prepare(
            "SELECT m.file_id, m.reference_id, r.name, m.report_json, m.checked_at
             FROM file_reference_matches m JOIN reference_genomes r ON r.id = m.reference_id
             WHERE m.file_id = ?1 ORDER BY m.checked_at DESC",
        )
        .map_err(db_err)?;
    let rows = stmt
        .query_map([file_id], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, Option<String>>(3)?,
                r.get::<_, String>(4)?,
            ))
        })
        .map_err(db_err)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(db_err)?;
    Ok(rows
        .into_iter()
        .filter_map(|(file_id, reference_id, reference_name, report, checked_at)| {
            Some(FileReferenceMatch {
                file_id,
                reference_id,
                reference_name,
                report: json_col(report)?,
                checked_at,
            })
        })
        .collect())
}

pub fn get_match(conn: &Connection, file_id: &str, reference_id: &str) -> AppResult<Option<MatchReport>> {
    let v: Option<Option<String>> = conn
        .query_row(
            "SELECT report_json FROM file_reference_matches WHERE file_id = ?1 AND reference_id = ?2",
            params![file_id, reference_id],
            |r| r.get(0),
        )
        .optional()
        .map_err(db_err)?;
    Ok(v.flatten().and_then(|s| serde_json::from_str(&s).ok()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Db;

    #[test]
    fn reference_lifecycle() {
        let db = Db::open_in_memory().unwrap();
        db.with(|c| {
            let r = insert(
                c,
                &NewReference {
                    name: "GRCh38".into(),
                    fasta_path: "/r/a.fa".into(),
                    ..Default::default()
                },
            )?;
            assert_eq!(r.validation_status, ValidationStatus::Pending);
            let contigs = vec![ContigDigest {
                name: "chr1".into(),
                length: 10,
                md5: "aa".into(),
            }];
            store_contigs(c, &r.id, &contigs, Some("/r/a.fa.fai"), 19)?;
            let r2 = get(c, &r.id)?.unwrap();
            assert_eq!(r2.validation_status, ValidationStatus::Verified);
            assert_eq!(r2.total_length, 10);
            assert_eq!(r2.total_bytes, 19);
            // A failed re-verification leaves both the old size and contigs intact.
            assert!(store_contigs(c, &r.id, &[], None, u64::MAX).is_err());
            assert_eq!(get(c, &r.id)?.unwrap().total_bytes, 19);
            assert_eq!(super::contigs(c, &r.id)?, contigs);
            assert_eq!(count_verified(c)?, 1);
            // linked file blocks delete
            let f = crate::files::insert(c, &crate::files::tests::sample("/x/s.cram"))?;
            crate::files::set_reference(c, &f.id, Some(&r.id))?;
            assert!(!crate::files::auto_bind(c, &f.id, &r.id)?);
            let err = delete(c, &r.id).unwrap_err();
            assert_eq!(err.code, ErrorCode::InUse);
            assert_eq!(err.detail.as_deref(), Some("profiles=0;files=1;jobs=0;workflows=0"));
            crate::files::set_reference(c, &f.id, None)?;
            let rep = genome_core::reference::match_contigs(&[], &contigs);
            save_match(c, &f.id, &r.id, &rep)?;
            save_match(c, &f.id, &r.id, &rep)?;
            assert_eq!(matches_for_file(c, &f.id)?.len(), 1);
            delete(c, &r.id)?;
            assert!(get(c, &r.id)?.is_none());
            // The delete won while matching was in progress.
            assert_eq!(save_match(c, &f.id, &r.id, &rep).unwrap_err().code, ErrorCode::NotFound);
            assert_eq!(
                crate::files::set_reference(c, &f.id, Some(&r.id)).unwrap_err().code,
                ErrorCode::NotFound
            );
            assert!(!crate::files::auto_bind(c, &f.id, &r.id)?);
            assert!(crate::files::get(c, &f.id)?.unwrap().reference_id.is_none());
            Ok(())
        })
        .unwrap();
    }
}
