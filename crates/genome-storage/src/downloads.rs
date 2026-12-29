// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Viper-Boss and GenomeDock contributors

//! Download bookkeeping and the persisted daily BT upload counter.

use crate::{db_err, new_id, now};
use genome_core::model::DownloadRecord;
use genome_core::{AppError, AppResult};
use rusqlite::{params, Connection, OptionalExtension, Row};

#[derive(Debug, Clone, Default)]
pub struct NewDownload {
    pub source_kind: String,
    pub name: String,
    pub source_uri: String,
    pub url_redacted: String,
    pub target_dir: String,
    pub total_bytes: Option<u64>,
    pub checksum_algo: Option<String>,
    pub checksum_expected: Option<String>,
    pub is_public_resource: bool,
    pub resource_id: Option<String>,
    pub post_action: Option<String>,
    pub client_request_id: Option<String>,
}

const COLS: &str = "id, aria_gid, source_kind, name, source_uri, url_redacted, target_dir, target_path,
    status, total_bytes, completed_bytes, download_speed, upload_speed, connections,
    upload_bytes_last_sample, upload_bytes_lifetime, checksum_algo, checksum_expected,
    checksum_result, is_public_resource, resource_id, post_action, quota_paused, error_message,
    created_at, finished_at";

fn row_to_dl(r: &Row) -> rusqlite::Result<DownloadRecord> {
    let u = |i: usize| -> rusqlite::Result<u64> { Ok(r.get::<_, i64>(i)? as u64) };
    Ok(DownloadRecord {
        id: r.get(0)?,
        aria_gid: r.get(1)?,
        source_kind: r.get(2)?,
        name: r.get(3)?,
        source_uri: r.get(4)?,
        url_redacted: r.get(5)?,
        target_dir: r.get(6)?,
        target_path: r.get(7)?,
        status: r.get(8)?,
        total_bytes: r.get::<_, Option<i64>>(9)?.map(|v| v as u64),
        completed_bytes: u(10)?,
        download_speed: u(11)?,
        upload_speed: u(12)?,
        connections: u(13)?,
        upload_bytes_last_sample: u(14)?,
        upload_bytes_lifetime: u(15)?,
        checksum_algo: r.get(16)?,
        checksum_expected: r.get(17)?,
        checksum_result: r.get(18)?,
        is_public_resource: r.get::<_, i64>(19)? != 0,
        resource_id: r.get(20)?,
        post_action: r.get(21)?,
        quota_paused: r.get::<_, i64>(22)? != 0,
        error_message: r.get(23)?,
        created_at: r.get(24)?,
        finished_at: r.get(25)?,
    })
}

pub fn insert(conn: &Connection, n: &NewDownload) -> AppResult<(DownloadRecord, bool)> {
    if let Some(crid) = &n.client_request_id {
        if let Some(d) = conn
            .query_row(
                &format!("SELECT {COLS} FROM downloads WHERE client_request_id = ?1"),
                [crid],
                row_to_dl,
            )
            .optional()
            .map_err(db_err)?
        {
            return Ok((d, false));
        }
    }
    let id = new_id();
    conn.execute(
        "INSERT INTO downloads (id, source_kind, name, source_uri, url_redacted, target_dir, status,
            total_bytes, checksum_algo, checksum_expected, is_public_resource, resource_id,
            post_action, created_at, client_request_id)
         VALUES (?1,?2,?3,?4,?5,?6,'waiting',?7,?8,?9,?10,?11,?12,?13,?14)",
        params![
            id,
            n.source_kind,
            n.name,
            n.source_uri,
            n.url_redacted,
            n.target_dir,
            n.total_bytes.map(|v| v as i64),
            n.checksum_algo,
            n.checksum_expected,
            n.is_public_resource as i64,
            n.resource_id,
            n.post_action,
            now(),
            n.client_request_id
        ],
    )
    .map_err(db_err)?;
    Ok((get(conn, &id)?.ok_or_else(AppError::not_found)?, true))
}

pub fn get(conn: &Connection, id: &str) -> AppResult<Option<DownloadRecord>> {
    conn.query_row(&format!("SELECT {COLS} FROM downloads WHERE id = ?1"), [id], row_to_dl)
        .optional()
        .map_err(db_err)
}

/// `group`: active | completed | bt | all
pub fn list(conn: &Connection, group: &str) -> AppResult<Vec<DownloadRecord>> {
    let filter = match group {
        "active" => "status IN ('waiting','active','paused','error','verifying')",
        "completed" => "status IN ('complete','seeding','verified','checksum_failed')",
        "bt" => "source_kind IN ('magnet','torrent')",
        _ => "status <> 'removed'",
    };
    let mut stmt = conn
        .prepare(&format!(
            "SELECT {COLS} FROM downloads WHERE {filter} AND status <> 'removed' ORDER BY created_at DESC LIMIT 500"
        ))
        .map_err(db_err)?;
    let rows = stmt
        .query_map([], row_to_dl)
        .map_err(db_err)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(db_err)?;
    Ok(rows)
}

/// Engine control must cover *all* outstanding tasks, even when the UI
/// history has another 500 newer completed or removed rows.
pub fn managed(conn: &Connection) -> AppResult<Vec<DownloadRecord>> {
    let mut stmt = conn
        .prepare(&format!(
            "SELECT {COLS} FROM downloads WHERE aria_gid IS NOT NULL
         AND status IN ('active','waiting','paused','seeding')
         ORDER BY source_kind IN ('torrent','magnet') DESC, created_at"
        ))
        .map_err(db_err)?;
    let rows = stmt
        .query_map([], row_to_dl)
        .map_err(db_err)?
        .collect::<Result<_, _>>()
        .map_err(db_err)?;
    Ok(rows)
}

/// Commit a sampled GID watermark and its daily charge together. If either
/// write fails the next sample can safely retry the entire delta.
pub fn save_sample(
    conn: &mut Connection,
    record: &DownloadRecord,
    date: &str,
    timezone: &str,
    delta: u64,
    quota: Option<u64>,
) -> AppResult<()> {
    let tx = conn.transaction().map_err(db_err)?;
    save(&tx, record)?;
    if delta != 0 {
        add_upload_usage(&tx, date, timezone, delta, quota)?;
    }
    tx.commit().map_err(db_err)
}

/// Persist all mutable fields of a record.
pub fn save(conn: &Connection, d: &DownloadRecord) -> AppResult<()> {
    conn.execute(
        "UPDATE downloads SET aria_gid=?2, name=?3, target_path=?4, status=?5, total_bytes=?6,
            completed_bytes=?7, download_speed=?8, upload_speed=?9, connections=?10,
            upload_bytes_last_sample=?11, upload_bytes_lifetime=?12, checksum_result=?13,
            quota_paused=?14, error_message=?15, finished_at=?16
         WHERE id=?1",
        params![
            d.id,
            d.aria_gid,
            d.name,
            d.target_path,
            d.status,
            d.total_bytes.map(|v| v as i64),
            d.completed_bytes as i64,
            d.download_speed as i64,
            d.upload_speed as i64,
            d.connections as i64,
            d.upload_bytes_last_sample as i64,
            d.upload_bytes_lifetime as i64,
            d.checksum_result,
            d.quota_paused as i64,
            d.error_message,
            d.finished_at
        ],
    )
    .map_err(db_err)?;
    Ok(())
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct DailyUsage {
    pub local_date: String,
    pub timezone: String,
    pub bytes_sampled: u64,
    pub quota_bytes: Option<u64>,
    pub last_updated: String,
}

/// Add an upload delta to the given local date (upsert).
pub fn add_upload_usage(
    conn: &Connection,
    local_date: &str,
    timezone: &str,
    delta: u64,
    quota: Option<u64>,
) -> AppResult<()> {
    conn.execute(
        "INSERT INTO daily_upload_usage (local_date, timezone, bytes_sampled, quota_bytes, last_updated)
         VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT(local_date) DO UPDATE SET
            bytes_sampled = bytes_sampled + excluded.bytes_sampled,
            quota_bytes = excluded.quota_bytes, timezone = excluded.timezone,
            last_updated = excluded.last_updated",
        params![local_date, timezone, delta as i64, quota.map(|q| q as i64), now()],
    )
    .map_err(db_err)?;
    Ok(())
}

pub fn usage_for(conn: &Connection, local_date: &str) -> AppResult<Option<DailyUsage>> {
    conn.query_row(
        "SELECT local_date, timezone, bytes_sampled, quota_bytes, last_updated
         FROM daily_upload_usage WHERE local_date = ?1",
        [local_date],
        |r| {
            Ok(DailyUsage {
                local_date: r.get(0)?,
                timezone: r.get(1)?,
                bytes_sampled: r.get::<_, i64>(2)? as u64,
                quota_bytes: r.get::<_, Option<i64>>(3)?.map(|v| v as u64),
                last_updated: r.get(4)?,
            })
        },
    )
    .optional()
    .map_err(db_err)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Db;

    #[test]
    fn download_roundtrip_and_usage() {
        let db = Db::open_in_memory().unwrap();
        db.with(|c| {
            let (mut d, created) = insert(
                c,
                &NewDownload {
                    source_kind: "magnet".into(),
                    name: "GRCh38".into(),
                    source_uri: "magnet:?xt=urn:btih:abc&tr=secret".into(),
                    url_redacted: "magnet:?xt=urn:btih:abc".into(),
                    target_dir: "/dl".into(),
                    is_public_resource: true,
                    client_request_id: Some("r1".into()),
                    ..Default::default()
                },
            )?;
            assert!(created);
            assert!(d.is_bt());
            assert!(
                !insert(
                    c,
                    &NewDownload {
                        client_request_id: Some("r1".into()),
                        ..Default::default()
                    }
                )?
                .1
            );
            d.status = "active".into();
            d.upload_bytes_lifetime = 42;
            save(c, &d)?;
            assert_eq!(get(c, &d.id)?.unwrap().upload_bytes_lifetime, 42);
            assert_eq!(list(c, "bt")?.len(), 1);
            // source uri is never serialised
            let v = serde_json::to_value(&d).unwrap();
            assert!(v.get("source_uri").is_none());

            add_upload_usage(c, "2026-09-27", "+08:00", 100, Some(1000))?;
            add_upload_usage(c, "2026-09-27", "+08:00", 50, Some(1000))?;
            assert_eq!(usage_for(c, "2026-09-27")?.unwrap().bytes_sampled, 150);
            assert!(usage_for(c, "2026-09-28")?.is_none());
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn outstanding_tasks_and_watermarks_survive_history_limits_and_failed_updates() {
        Db::open_in_memory()
            .unwrap()
            .with(|c| {
                let (mut d, _) = insert(
                    c,
                    &NewDownload {
                        source_kind: "torrent".into(),
                        ..Default::default()
                    },
                )?;
                d.aria_gid = Some("f000000000000001".into());
                save(c, &d)?;
                for _ in 0..501 {
                    let (mut other, _) = insert(c, &NewDownload::default())?;
                    other.status = "complete".into();
                    save(c, &other)?;
                }
                assert_eq!(list(c, "all")?.len(), 500);
                assert_eq!(managed(c)?.len(), 1);
                d.upload_bytes_last_sample = 517;
                d.upload_bytes_lifetime = 517;
                c.execute_batch(
                    "CREATE TRIGGER fail_usage BEFORE INSERT ON daily_upload_usage
                BEGIN SELECT RAISE(ABORT, 'busy'); END;",
                )
                .unwrap();
                assert!(save_sample(c, &d, "2026-09-27", "+08:00", 517, Some(1000)).is_err());
                assert_eq!(get(c, &d.id)?.unwrap().upload_bytes_last_sample, 0);
                assert!(usage_for(c, "2026-09-27")?.is_none());
                c.execute_batch("DROP TRIGGER fail_usage").unwrap();
                save_sample(c, &d, "2026-09-27", "+08:00", 517, Some(1000))?;
                assert_eq!(get(c, &d.id)?.unwrap().upload_bytes_last_sample, 517);
                assert_eq!(usage_for(c, "2026-09-27")?.unwrap().bytes_sampled, 517);
                Ok(())
            })
            .unwrap();
    }
}
