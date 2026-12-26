// SPDX-License-Identifier: AGPL-3.0-only
//! Local GTF exon index. GTF coordinates are 1-based inclusive. IGV alone
//! receives zero-based, half-open intervals. A label never proves an M5.
pub mod gencode;
use crate::{
    jobs::{Ctx, FResult},
    references, App,
};
use genome_core::{
    dictionary,
    fasta::ContigDigest,
    model::{ProgressKind, ValidationStatus},
    AppError, AppResult, ErrorCode,
};
use rusqlite::{params, Connection, OpenFlags};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    fs::{self, File},
    io::{BufRead, BufReader, Read},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc,
    },
};
use tokio_util::sync::CancellationToken;

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Import {
    pub path: String,
    pub reference_id: String,
    pub release: String,
    pub assembly: String,
    pub sha256: Option<String>,
}
fn invalid() -> AppError {
    AppError::invalid(
        "请检查 GTF 外显子、版本、序列名称和坐标",
        "Check GTF exons, release, contigs and bounds",
    )
}
fn mismatch() -> AppError {
    AppError::new(ErrorCode::ReferenceMismatch)
}
pub(crate) fn token(s: &str) -> bool {
    !s.is_empty() && s.len() <= 160 && s.bytes().all(|b| b.is_ascii_alphanumeric() || b"_.:+-()/".contains(&b))
}
fn hex_id(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())
}
fn path(base: &Path, id: &str) -> AppResult<PathBuf> {
    if !hex_id(id) {
        return Err(invalid());
    }
    Ok(base.join(format!("genes-{id}.sqlite")))
}
pub(crate) fn open(base: &Path, id: &str) -> AppResult<(Connection, Value)> {
    let p = path(base, id)?;
    if !p.is_file() || p.is_symlink() {
        return Err(AppError::not_found());
    }
    let db = Connection::open_with_flags(p, OpenFlags::SQLITE_OPEN_READ_ONLY).map_err(AppError::internal)?;
    let meta: String = db
        .query_row("SELECT data FROM meta", [], |r| r.get(0))
        .map_err(AppError::internal)?;
    let m: Value = serde_json::from_str(&meta)?;
    if m["id"] != id {
        return Err(invalid());
    }
    Ok((db, m))
}
impl Import {
    pub(crate) async fn check(&self, app: &App) -> AppResult<PathBuf> {
        let p = app.policy.check_existing(Path::new(&self.path))?;
        let name = p.to_string_lossy().to_lowercase();
        if !p.is_file()
            || !(name.ends_with(".gtf") || name.ends_with(".gtf.gz"))
            || self.release.trim().is_empty()
            || self.release.len() > 96
            || self.release.chars().any(char::is_control)
            || !matches!(self.assembly.as_str(), "GRCh37" | "GRCh38" | "custom")
            || self.sha256.as_deref().is_some_and(|s| !hex_id(s))
        {
            return Err(invalid());
        }
        if references::get(app, &self.reference_id).await?.validation_status != ValidationStatus::Verified {
            return Err(mismatch());
        }
        Ok(p)
    }
}

pub async fn list(app: &App) -> AppResult<Vec<Value>> {
    let base = app.cfg.private_dir();
    tokio::task::spawn_blocking(move || {
        let mut v = vec![];
        for f in fs::read_dir(&base)? {
            let name = f?.file_name();
            if let Some(id) = name
                .to_str()
                .and_then(|n| n.strip_prefix("genes-"))
                .and_then(|n| n.strip_suffix(".sqlite"))
            {
                v.push(open(&base, id)?.1);
            }
        }
        v.sort_by(|a, b| b["imported"].as_str().cmp(&a["imported"].as_str()));
        Ok(v)
    })
    .await
    .map_err(AppError::internal)?
}
pub fn remove(app: &App, id: &str) -> AppResult<()> {
    fs::remove_file(path(&app.cfg.private_dir(), id)?)?;
    Ok(())
}

pub(crate) fn assembly(rows: &[ContigDigest]) -> Option<&'static str> {
    let mut found = None;
    for r in rows {
        if let Some(a) = dictionary::primary_assembly(r) {
            if found.is_some_and(|v| v != a) {
                return None;
            }
            found = Some(a);
        }
    }
    let a = found?;
    rows.iter()
        .all(|r| dictionary::primary_length(a, &r.name).is_none() || dictionary::matches_primary(a, r))
        .then_some(a)
}

fn attrs(text: &str) -> AppResult<(&str, &str, &str)> {
    let (mut gid, mut name, mut tx) = (None, None, None);
    for s in text.split(';') {
        let Some((k, v)) = s.trim().split_once(char::is_whitespace) else {
            continue;
        };
        let field = match k {
            "gene_id" => &mut gid,
            "gene_name" => &mut name,
            "transcript_id" => &mut tx,
            _ => continue,
        };
        let val = v.trim().trim_matches('"');
        if !token(val) || field.replace(val).is_some() {
            return Err(invalid());
        }
    }
    let id = gid.ok_or_else(invalid)?;
    Ok((id, name.unwrap_or(id), tx.ok_or_else(invalid)?))
}
fn build(
    spec: &Import,
    rows: &[ContigDigest],
    p: &Path,
    tmp: &Path,
    cancel: &CancellationToken,
    progress: Arc<AtomicU64>,
) -> AppResult<Value> {
    let known = assembly(rows);
    if (known.unwrap_or("custom")) != spec.assembly {
        return Err(mismatch());
    }
    let dict: HashMap<_, _> = rows.iter().map(|r| (r.name.as_str(), r)).collect();
    let mut meter = crate::clinvar::Meter {
        file: File::open(p)?,
        hash: Sha256::new(),
        done: progress,
    };
    let mut reader = BufReader::new(&mut meter);
    let raw: Box<dyn Read> = if reader.fill_buf()?.starts_with(&[31, 139]) {
        Box::new(flate2::read::MultiGzDecoder::new(reader))
    } else {
        Box::new(reader)
    };
    let mut input = BufReader::with_capacity(128 * 1024, raw);
    let mut db = Connection::open(tmp).map_err(AppError::internal)?;
    db.execute_batch(
        "PRAGMA journal_mode=OFF;PRAGMA synchronous=OFF;PRAGMA max_page_count=1048576;
        CREATE TABLE meta(data TEXT);
        CREATE TABLE exon(chr TEXT,gid TEXT,symbol TEXT,tid TEXT,strand TEXT,lo INTEGER,hi INTEGER);",
    )
    .map_err(AppError::internal)?;
    let tx = db.transaction().map_err(AppError::internal)?;
    let mut insert = tx
        .prepare("INSERT INTO exon VALUES(?,?,?,?,?,?,?)")
        .map_err(AppError::internal)?;
    let mut count = 0u64;
    let mut line = String::new();
    let mut total = 0u64;
    let mut skipped = 0;
    loop {
        if cancel.is_cancelled() {
            return Err(AppError::new(ErrorCode::JobInterrupted));
        }
        line.clear();
        let n = input.by_ref().take(1 << 20).read_line(&mut line)?;
        if n == 0 {
            break;
        }
        total += n as u64;
        if n >= 1 << 20 || total > 16 << 30 {
            return Err(invalid());
        }
        let text = line.trim_end_matches(['\r', '\n']);
        if text.starts_with('#') {
            if known.is_some() {
                crate::clinvar::batch::check_build(text, &spec.assembly)?;
            }
            let lower = text.to_ascii_lowercase();
            for (key, build) in [
                ("grch37", "GRCh37"),
                ("grch38", "GRCh38"),
                ("hg19", "GRCh37"),
                ("hg38", "GRCh38"),
            ] {
                if lower.contains(key) && spec.assembly != build {
                    return Err(mismatch());
                }
            }
            continue;
        }
        if text.is_empty() {
            continue;
        }
        let c: Vec<_> = text.splitn(9, '\t').collect();
        if c.len() != 9 {
            return Err(invalid());
        }
        if c[2] != "exon" {
            continue;
        }
        let chr = c[0];
        let alias = genome_core::reference::alias_name(chr);
        let row = dict.get(chr).or_else(|| {
            alias
                .as_deref()
                .and_then(|a| dict.get(a))
                .filter(|r| known.is_some_and(|a| dictionary::matches_primary(a, r)))
        });
        let Some(row) = row else {
            if known.is_some_and(|a| dictionary::primary_length(a, chr).is_some()) || known.is_none() {
                return Err(mismatch());
            }
            skipped += 1;
            continue;
        };
        let lo = c[3].parse::<u64>().map_err(|_| invalid())?;
        let hi = c[4].parse::<u64>().map_err(|_| invalid())?;
        if lo == 0 || lo > hi || hi > row.length || !matches!(c[6], "+" | "-") {
            return Err(invalid());
        }
        let (gid, symbol, tid) = attrs(c[8])?;
        insert
            .execute(params![row.name, gid, symbol, tid, c[6], lo, hi])
            .map_err(AppError::internal)?;
        count += 1;
    }
    drop(input);
    drop(insert);
    let sha = hex::encode(meter.hash.finalize());
    if spec.sha256.as_ref().is_some_and(|s| !s.eq_ignore_ascii_case(&sha)) {
        return Err(AppError::new(ErrorCode::ChecksumFailed));
    }
    if count == 0 {
        return Err(invalid());
    }
    for sql in [
        "CREATE INDEX e ON exon(chr,gid,tid,lo)",
        "CREATE TABLE transcript AS SELECT chr,gid,symbol,tid,strand,min(lo) AS lo,max(hi) AS hi,count(*) AS n FROM exon GROUP BY chr,gid,tid,symbol,strand",
        "CREATE UNIQUE INDEX t ON transcript(chr,gid,tid)",
        "CREATE INDEX region ON transcript(chr,lo)",
        "CREATE TABLE genes AS SELECT chr,gid,symbol,strand,min(lo) AS lo,max(hi) AS hi,count(*) AS n FROM transcript GROUP BY chr,gid,symbol,strand",
        "CREATE UNIQUE INDEX g ON genes(chr,gid)",
        "CREATE INDEX symbol ON genes(symbol COLLATE NOCASE)",
        "CREATE INDEX identifier ON genes(gid COLLATE NOCASE)"
    ]{
        if cancel.is_cancelled(){return Err(AppError::new(ErrorCode::JobInterrupted))}
        tx.execute_batch(sql).map_err(|_|invalid())?;
    }
    let genes: i64 = tx
        .query_row("SELECT count(*) FROM genes", [], |r| r.get(0))
        .map_err(AppError::internal)?;
    let id = index_id(&spec.reference_id, &sha);
    let meta = json!({"id":id,"reference_id":spec.reference_id,"sha256":sha,"verified_checksum":spec.sha256.is_some(),"release":spec.release,"assembly":spec.assembly,"genes":genes,"exons":count,"skipped_exons":skipped,"imported":crate::now()});
    tx.execute("INSERT INTO meta VALUES (?)", [meta.to_string()])
        .map_err(AppError::internal)?;
    tx.commit().map_err(AppError::internal)?;
    Ok(meta)
}
fn index_id(rid: &str, sha: &str) -> String {
    hex::encode(Sha256::digest(format!("{rid}:{sha}")))
}
pub(crate) async fn import(ctx: &Ctx) -> FResult<Value> {
    let spec: Import =
        serde_json::from_value(ctx.job.params["request"]["gene_import"].clone()).map_err(|_| invalid())?;
    let p = spec.check(&ctx.app).await?;
    index(ctx, spec, p).await
}
async fn index(ctx: &Ctx, spec: Import, p: PathBuf) -> FResult<Value> {
    let rows = references::contigs(&ctx.app, &spec.reference_id).await?;
    let total = p.metadata()?.len().max(1);
    let done = Arc::new(AtomicU64::new(0));
    let (progress, cancel, base) = (done.clone(), ctx.cancel.clone(), ctx.app.cfg.private_dir());
    ctx.stage("GTF · SQLite", ProgressKind::Exact, Some(0.)).await;
    let mut h = tokio::task::spawn_blocking(move || -> AppResult<_> {
        let tmp = tempfile::Builder::new().suffix(".part").tempfile_in(&base)?;
        let meta = build(&spec, &rows, &p, tmp.path(), &cancel, progress)?;
        let dest = path(&base, meta["id"].as_str().ok_or_else(invalid)?)?;
        tmp.as_file().sync_all()?;
        Ok((tmp, dest, meta))
    });
    let result = loop {
        tokio::select! {
            r=&mut h=>break r.map_err(AppError::internal)?,
            _=tokio::time::sleep(std::time::Duration::from_secs(1))=>{
                let n=done.load(Ordering::Relaxed);
                ctx.update_exact_progress(Some((n as f64/total as f64).min(0.99)),n).await;
            }
        }
    };
    ctx.check_cancel()?;
    let (tmp, dest, meta) = result?;
    tmp.persist_noclobber(dest).map_err(|e| AppError::from(e.error))?;
    Ok(meta)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Search {
    pub id: String,
    pub reference_id: String,
    pub query: String,
}

fn search_db(base: &Path, q: Search) -> AppResult<Value> {
    let (db, m) = open(base, &q.id)?;
    if m["reference_id"] != q.reference_id {
        return Err(mismatch());
    }
    let key = q.query.trim();
    if !token(key) {
        return Err(invalid());
    }
    let prefix = format!("{}%", key.replace('_', "\\_"));
    let mut s = db
        .prepare(
            r"SELECT chr,gid,symbol,strand,lo,hi,n FROM genes
        WHERE symbol LIKE ?1 ESCAPE '\' OR gid LIKE ?1 ESCAPE '\'
        ORDER BY symbol=?2 COLLATE NOCASE DESC,gid=?2 COLLATE NOCASE DESC,symbol,chr,lo,gid LIMIT 31",
        )
        .map_err(AppError::internal)?;
    let mut hits=s.query_map(params![prefix,key],|r|Ok(json!({"chr":r.get::<_,String>(0)?,"gid":r.get::<_,String>(1)?,"symbol":r.get::<_,String>(2)?,"strand":r.get::<_,String>(3)?,"lo":r.get::<_,u64>(4)?,"hi":r.get::<_,u64>(5)?,"n":r.get::<_,u64>(6)?}))).map_err(AppError::internal)?.collect::<Result<Vec<_>,_>>().map_err(AppError::internal)?;
    let more = hits.len() > 30;
    hits.truncate(30);
    Ok(json!({"rows":hits,"more":more}))
}
pub async fn search(app: &App, q: Search) -> AppResult<Value> {
    let base = app.cfg.private_dir();
    tokio::task::spawn_blocking(move || search_db(&base, q))
        .await
        .map_err(AppError::internal)?
}
fn features(base: &Path, id: &str, rid: &str, chr: &str, lo: u64, hi: u64) -> AppResult<Value> {
    let (db, m) = open(base, id)?;
    if m["reference_id"] != rid {
        return Err(mismatch());
    }
    let mut s=db.prepare("SELECT gid,symbol,tid,strand,lo,hi,n FROM transcript WHERE chr=? AND lo<=? AND hi>=? ORDER BY lo,gid,tid LIMIT 51").map_err(AppError::internal)?;
    let mut rows = s.query(params![chr, hi, lo]).map_err(AppError::internal)?;
    let mut ex = db
        .prepare("SELECT lo,hi FROM exon WHERE chr=? AND gid=? AND tid=? ORDER BY lo LIMIT 1001")
        .map_err(AppError::internal)?;
    let mut out = vec![];
    let mut more = false;
    let mut total = 0;
    while let Some(r) = rows.next().map_err(AppError::internal)? {
        let get = |i| r.get::<_, String>(i).map_err(AppError::internal);
        let num = |i| r.get::<_, u64>(i).map_err(AppError::internal);
        let n = num(6)?;
        if out.len() >= 50 || n > 1000 || total + n > 5000 {
            more = true;
            continue;
        }
        total += n;
        let (gid, gene, tid, strand) = (get(0)?, get(1)?, get(2)?, get(3)?);
        let exons = ex
            .query_map(params![chr, gid, tid], |e| {
                Ok(json!({"start":e.get::<_,u64>(0)?.saturating_sub(1),"end":e.get::<_,u64>(1)?}))
            })
            .map_err(AppError::internal)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(AppError::internal)?;
        if !token(&gene) || !token(&tid) || exons.len() as u64 != n {
            return Err(invalid());
        }
        out.push(json!({"chr":chr,"name":format!("{gene} · {tid}"),"gene":gene,"transcript":tid,"strand":strand,"start":num(4)?.saturating_sub(1),"end":num(5)?,"exons":exons}));
    }
    Ok(json!({"features":out,"more":more}))
}
pub async fn track(app: &App, id: String, rid: String, chr: String, lo: u64, hi: u64) -> AppResult<Value> {
    let base = app.cfg.private_dir();
    tokio::task::spawn_blocking(move || features(&base, &id, &rid, &chr, lo, hi))
        .await
        .map_err(AppError::internal)?
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    #[test]
    fn assembly_requires_matching_primary_digests() {
        let mut rows = [
            ContigDigest {
                name: "chr1".into(),
                length: 248956422,
                md5: "6aef897c3d6ff0c78aff06ac189178dd".into(),
            },
            ContigDigest {
                name: "chr2".into(),
                length: 1,
                md5: "0".repeat(32),
            },
        ];
        assert_eq!(assembly(&rows[..1]), Some("GRCh38"));
        assert_eq!(assembly(&rows), None);
        rows[0].md5 = "0".repeat(32);
        assert_eq!(assembly(&rows[..1]), None);
    }
    #[test]
    fn gtf_search_track_and_guards() {
        let tmp = tempfile::tempdir().unwrap();
        let base = tmp.path();
        let p = base.join("sample.gtf.gz");
        let mut gz = flate2::write::GzEncoder::new(File::create(&p).unwrap(), flate2::Compression::fast());
        for (l, h) in [(1, 5), (9, 11)] {
            writeln!(
                gz,
                "chr1\tdemo\texon\t{l}\t{h}\t.\t-\t.\tgene_id \"ID_1\"; gene_name \"DEMO\"; transcript_id \"T1\";"
            )
            .unwrap();
        }
        gz.finish().unwrap();
        let mut spec = Import {
            path: String::new(),
            reference_id: "ref".into(),
            assembly: "custom".into(),
            release: "test".into(),
            sha256: None,
        };
        let mut rows = [ContigDigest {
            name: "chr1".into(),
            length: 11,
            md5: "".into(),
        }];
        let cancel = CancellationToken::new();
        let run = |s: &Import, r: &[ContigDigest]| {
            build(
                s,
                r,
                &p,
                tempfile::NamedTempFile::new_in(base).unwrap().path(),
                &cancel,
                Arc::default(),
            )
        };
        let file = base.join("test");
        let m = build(&spec, &rows, &p, &file, &cancel, Arc::default()).unwrap();
        let id = m["id"].as_str().unwrap();
        fs::rename(file, path(base, id).unwrap()).unwrap();
        let search = |k: &str| {
            search_db(
                base,
                Search {
                    id: id.into(),
                    reference_id: "ref".into(),
                    query: k.into(),
                },
            )
        };
        assert_eq!(search("dem").unwrap()["rows"][0]["lo"], 1);
        assert_eq!(search("ID_1").unwrap()["rows"][0]["hi"], 11);
        assert!(search("%").is_err());
        assert!(features(base, id, "other", "chr1", 1, 11).is_err());
        let f = features(base, id, "ref", "chr1", 11, 11).unwrap();
        assert_eq!(
            f["features"][0]["exons"],
            json!([{"start":0,"end":5},{"start":8,"end":11}])
        );
        assert_eq!(
            features(base, id, "ref", "chr1", 12, 15).unwrap()["features"],
            json!([])
        );
        spec.sha256 = Some("0".repeat(64));
        assert!(run(&spec, &rows).is_err());
        spec.sha256 = None;
        rows[0].length = 10;
        assert!(run(&spec, &rows).is_err());
        rows[0].length = 11;
        fs::write(
            &p,
            "##genome-build GRCh38\nchr1\tdemo\texon\t1\t5\t.\t+\t.\tgene_id \"g\"; transcript_id \"t\";",
        )
        .unwrap();
        assert!(run(&spec, &rows).is_err());
        cancel.cancel();
        assert!(run(&spec, &rows).is_err());
    }
}
