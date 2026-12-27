// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Viper-Boss and GenomeDock contributors

//! Workspace-wide aggregates. Never hydrate FileRecord or Job (private content).
use crate::App;
use chrono::{DateTime, Datelike, SecondsFormat, Utc};
use genome_core::format::FileFormat;
use genome_core::model::{JobKind, JobState, QuickcheckStatus};
use genome_core::{AppError, AppResult, ErrorCode};
use rusqlite::{Connection, Row};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub year: Option<i32>,
}

#[derive(Debug, Serialize)]
pub struct Summary {
    year: i32,
    current_year: i32,
    years: Vec<i32>,
    generated_at: String,
    months: [Month; 12],
    formats: Vec<FormatCount>,
    tasks: Vec<TaskCount>,
    verification: Verification,
    // Whole-workspace exclusions. A malformed timestamp cannot be assigned to a year.
    excluded_files: u64,
    excluded_jobs: u64,
}

#[derive(Default, Debug, Serialize)]
struct Month {
    month: usize,
    files: u64,
    bytes: u64,
    completed: u64,
    failed: u64,
    cancelled: u64,
    interrupted: u64,
}

#[derive(Default, Debug, Serialize)]
struct Verification {
    hashed: u64,
    alignments: u64,
    passed: u64,
    failed: u64,
}

#[derive(Debug, Serialize)]
struct FormatCount {
    format: &'static str,
    count: u64,
    bytes: u64,
}

#[derive(Debug, Serialize)]
struct TaskCount {
    kind: &'static str,
    count: u64,
}

pub async fn get(app: &App, request: Request) -> AppResult<Summary> {
    app.db
        .call(move |conn| {
            let tx = conn.transaction().map_err(db_error)?;
            let report = aggregate(&tx, request, Utc::now())?;
            tx.commit().map_err(db_error)?;
            Ok(report)
        })
        .await
}

fn db_error(_: rusqlite::Error) -> AppError {
    AppError::new(ErrorCode::Internal)
}
fn invalid_year() -> AppError {
    AppError::invalid("请选择列表中的年份", "Choose a year from the list")
}

fn text<'a>(row: &'a Row<'_>, index: usize) -> Option<&'a str> {
    row.get_ref(index).ok()?.as_str().ok()
}

fn date(value: &str, now: DateTime<Utc>) -> Option<DateTime<Utc>> {
    let stamp = DateTime::parse_from_rfc3339(value).ok()?.to_utc();
    (stamp.year() > 0 && stamp <= now).then_some(stamp)
}

const MAX_SAFE: u64 = (1 << 53) - 1;
struct File {
    stamp: DateTime<Utc>,
    format: FileFormat,
    bytes: u64,
    check: QuickcheckStatus,
    hashed: bool,
}

fn file(row: &Row<'_>, now: DateTime<Utc>) -> Option<File> {
    let format = FileFormat::parse(text(row, 1)?)?;
    let bytes = row.get::<_, u64>(2).ok()?;
    if format == FileFormat::Unknown || bytes > MAX_SAFE {
        return None;
    }
    Some(File {
        stamp: date(text(row, 0)?, now)?,
        format,
        bytes,
        check: QuickcheckStatus::parse(text(row, 3)?)?,
        hashed: row.get(4).ok()?,
    })
}

fn aggregate(conn: &Connection, request: Request, now: DateTime<Utc>) -> AppResult<Summary> {
    let current_year = now.year();
    let year = request.year.unwrap_or(current_year);
    if !(1..=current_year).contains(&year) {
        return Err(invalid_year());
    }
    let mut years = BTreeSet::from([current_year]);
    let mut months: [Month; 12] = std::array::from_fn(|i| Month {
        month: i + 1,
        ..Month::default()
    });
    let mut verification = Verification::default();
    let mut formats = BTreeMap::new();
    let mut tasks = BTreeMap::new();
    let mut excluded_files = 0;
    let mut excluded_jobs = 0;
    let mut total_bytes = 0;
    // Check the digest in SQLite. Neither private identifiers nor digest values
    // cross the query boundary. Check byte length too (embedded NUL, non-ASCII).
    let mut files = conn
        .prepare(
            "SELECT created_at,format,byte_size,quickcheck_status,
               typeof(sha256)='text' AND length(CAST(sha256 AS BLOB))=64
               AND length(sha256)=64 AND sha256 NOT GLOB '*[^0-9a-fA-F]*'
          FROM files",
        )
        .map_err(db_error)?;
    let mut rows = files.query([]).map_err(db_error)?;
    while let Some(row) = rows.next().map_err(db_error)? {
        let Some(f) = file(row, now) else {
            excluded_files += 1;
            continue;
        };
        years.insert(f.stamp.year());
        if f.stamp.year() != year {
            continue;
        }
        // Refuse imprecise JSON totals rather than rounding or truncating bytes.
        total_bytes += f.bytes;
        if total_bytes > MAX_SAFE {
            return Err(AppError::new(ErrorCode::Internal));
        }
        let m = &mut months[f.stamp.month0() as usize];
        m.files += 1;
        m.bytes += f.bytes;
        let format = f.format.as_str();
        let item = formats.entry(format).or_insert(FormatCount {
            format,
            count: 0,
            bytes: 0,
        });
        item.count += 1;
        item.bytes += f.bytes;
        verification.hashed += u64::from(f.hashed);
        if matches!(f.format, FileFormat::Bam | FileFormat::Cram) {
            verification.alignments += 1;
            match f.check {
                QuickcheckStatus::Passed => verification.passed += 1,
                QuickcheckStatus::Failed => verification.failed += 1,
                QuickcheckStatus::NotRun => {}
            }
        }
    }
    let mut jobs = conn
        .prepare("SELECT state,type,finished_at FROM jobs")
        .map_err(db_error)?;
    let mut rows = jobs.query([]).map_err(db_error)?;
    while let Some(row) = rows.next().map_err(db_error)? {
        let Some(state) = text(row, 0).and_then(JobState::parse) else {
            excluded_jobs += 1;
            continue;
        };
        if !state.is_terminal() {
            continue;
        }
        let (Some(kind), Some(stamp)) = (
            text(row, 1).and_then(JobKind::parse),
            text(row, 2).and_then(|v| date(v, now)),
        ) else {
            excluded_jobs += 1;
            continue;
        };
        years.insert(stamp.year());
        if stamp.year() != year {
            continue;
        }
        let m = &mut months[stamp.month0() as usize];
        match state {
            JobState::Completed => {
                m.completed += 1;
                let kind = kind.as_str();
                tasks.entry(kind).or_insert(TaskCount { kind, count: 0 }).count += 1;
            }
            JobState::Cancelled => m.cancelled += 1,
            JobState::Failed => m.failed += 1,
            JobState::Interrupted => m.interrupted += 1,
            _ => return Err(AppError::new(ErrorCode::Internal)),
        }
    }
    if !years.contains(&year) {
        return Err(invalid_year());
    }
    Ok(Summary {
        year,
        current_year,
        years: years.into_iter().rev().collect(),
        generated_at: now.to_rfc3339_opts(SecondsFormat::Millis, true),
        months,
        formats: formats.into_values().collect(),
        tasks: tasks.into_values().collect(),
        verification,
        excluded_files,
        excluded_jobs,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use genome_storage::Db;
    use rusqlite::params;

    fn report(db: &Db, year: Option<i32>) -> AppResult<Summary> {
        let now = "2026-03-01T00:00:00Z".parse().unwrap();
        db.with(|c| aggregate(c, Request { year }, now))
    }
    fn file(db: &Db, stamp: &str, format: &str, size: i64, qc: &str, sha: Option<&str>) {
        db.with(|c|{
            c.execute("INSERT INTO files(id,display_name,canonical_path,format,byte_size,quickcheck_status,sha256,created_at,header_json,stats_json)
            VALUES(hex(randomblob(16)),'private-name','private-path'||random(),?1,?2,?3,?4,?5,'private-header','private-stats')",
            params![format,size,qc,sha,stamp]).unwrap();
            Ok(())
        }).unwrap();
    }
    fn task(db: &Db, state: &str, kind: &str, finished: Option<&str>) {
        db.with(|c|{
            c.execute("INSERT INTO jobs(id,type,title,state,created_at,finished_at,params_json,result_json,input_path)
             VALUES(hex(randomblob(16)),?1,'private-title',?2,'2022-12-31T12:00:00Z',?3,'private-params','private-result','private-path')",
             params![kind,state,finished]).unwrap();
            Ok(())
        }).unwrap();
    }
    #[test]
    fn empty_workspace_and_request_validation() {
        let db = Db::open_in_memory().unwrap();
        let s = report(&db, None).unwrap();
        assert_eq!(s.years, [2026]);
        assert_eq!(s.year, 2026);
        assert_eq!(s.generated_at, "2026-03-01T00:00:00.000Z");
        assert!(s.formats.is_empty() && s.tasks.is_empty());
        for (i, m) in s.months.iter().enumerate() {
            assert_eq!((m.month, m.files, m.completed), (i + 1, 0, 0));
        }
        for y in [-1, 0, 2025, 2027] {
            assert_eq!(report(&db, Some(y)).unwrap_err().code, ErrorCode::InvalidInput);
        }
        assert!(serde_json::from_str::<Request>(r#"{"year":null,"profile":"private"}"#).is_err());
        assert!(serde_json::from_str::<Request>(r#"{"year":"2026"}"#).is_err());
    }
    #[test]
    fn retained_files_by_registration_utc_and_latest_flags_without_private_fields() {
        let db = Db::open_in_memory().unwrap();
        let digest = "aF".repeat(32);
        file(&db, "2026-01-01T01:00:00+08:00", "bam", 99, "passed", Some(&digest));
        let stamp = "2025-12-31T22:00:00-02:00";
        file(&db, stamp, "bam", 10, "passed", Some(&digest));
        file(&db, stamp, "bam", 20, "not_run", None);
        file(&db, stamp, "cram", 30, "failed", Some(&"g".repeat(64)));
        file(&db, stamp, "sam", 40, "passed", Some(&(digest.clone() + "\0")));
        file(
            &db,
            "2026-03-01T00:00:00Z",
            "vcf_gz",
            50,
            "not_run",
            Some(&"1".repeat(63)),
        );
        let s = report(&db, None).unwrap();
        assert_eq!(s.years, [2026, 2025]);
        assert_eq!(s.excluded_files, 0);
        assert_eq!((s.months[0].files, s.months[0].bytes, s.months[2].bytes), (4, 100, 50));
        assert_eq!(s.formats.len(), 4);
        assert_eq!(
            (s.formats[0].format, s.formats[0].count, s.formats[0].bytes),
            ("bam", 2, 30)
        );
        let v = &s.verification;
        assert_eq!((v.hashed, v.alignments, v.passed, v.failed), (1, 3, 1, 1));
        let json = serde_json::to_string(&s).unwrap();
        assert!(!json.contains("private") && !json.contains(&digest));
        let prior = report(&db, Some(2025)).unwrap();
        assert_eq!((prior.months[11].files, prior.months[11].bytes), (1, 99));
        db.with(|c| {
            c.execute("DELETE FROM files WHERE byte_size=99", []).unwrap();
            Ok(())
        })
        .unwrap();
        assert_eq!(report(&db, None).unwrap().years, [2026]);
    }
    #[test]
    fn tasks_use_terminal_time_and_only_completed_kinds() {
        let db = Db::open_in_memory().unwrap();
        let stamp = Some("2026-02-01T07:00:00+08:00");
        for state in ["completed", "completed", "cancelled", "failed", "interrupted"] {
            task(
                &db,
                state,
                if state == "completed" { "quickcheck" } else { "index" },
                stamp,
            );
        }
        task(&db, "running", "index", None);
        task(&db, "queued", "index", None);
        task(&db, "completed", "index", Some("2024-02-29T00:00:00Z"));
        let s = report(&db, None).unwrap();
        assert_eq!(s.years, [2026, 2024]);
        assert_eq!(s.excluded_jobs, 0);
        let m = &s.months[0];
        assert_eq!((m.completed, m.failed, m.cancelled, m.interrupted), (2, 1, 1, 1));
        assert_eq!(s.tasks.len(), 1);
        assert_eq!((s.tasks[0].kind, s.tasks[0].count), ("quickcheck", 2));
        assert_eq!(report(&db, Some(2024)).unwrap().months[1].completed, 1);
        assert!(!serde_json::to_string(&s).unwrap().contains("private"));
    }
    #[test]
    fn malformed_records_are_counted_but_never_exposed_or_misdated() {
        let db = Db::open_in_memory().unwrap();
        let stamp = "2025-01-01T00:00:00Z";
        file(&db, stamp, "cram", 20, "passed", None);
        file(&db, stamp, "private-format", 100, "passed", None);
        file(&db, stamp, "bam", -1, "passed", None);
        file(&db, stamp, "bam", 5, "private-status", None);
        file(&db, "2026-03-01T00:00:01Z", "bam", 4, "failed", None);
        file(&db, "2025-02-29T00:00:00Z", "bam", 4, "failed", None);
        task(&db, "completed", "private-kind", Some(stamp));
        task(&db, "private-state", "index", Some(stamp));
        task(&db, "interrupted", "index", None);
        task(&db, "failed", "index", Some("private-date"));
        task(&db, "completed", "index", Some("2026-04-01T00:00:00Z"));
        let s = report(&db, Some(2025)).unwrap();
        assert_eq!((s.excluded_files, s.excluded_jobs), (5, 5));
        assert_eq!((s.months[0].files, s.months[0].bytes), (1, 20));
        assert!(s.tasks.is_empty());
        assert!(!serde_json::to_string(&s).unwrap().contains("private"));
    }
    #[test]
    fn refuses_lossy_totals_or_sql_failure_without_raw_diagnostics() {
        let db = Db::open_in_memory().unwrap();
        let stamp = "2025-01-01T00:00:00Z";
        file(&db, stamp, "vcf", MAX_SAFE as i64, "not_run", None);
        file(&db, stamp, "vcf", 1, "not_run", None);
        assert_eq!(report(&db, Some(2025)).unwrap_err().code, ErrorCode::Internal);
        assert!(report(&db, None).is_ok());
        db.with(|c| {
            c.execute("ALTER TABLE files RENAME COLUMN format TO private_format", [])
                .unwrap();
            Ok(())
        })
        .unwrap();
        let e = report(&db, None).unwrap_err();
        assert!(e.detail.is_none());
        assert_eq!(e.code, ErrorCode::Internal);
    }
}
