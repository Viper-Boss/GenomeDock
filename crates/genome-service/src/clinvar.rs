// SPDX-License-Identifier: AGPL-3.0-only
//! Versioned, local-only ClinVar VCF index. No sample fields and no inference.
pub(crate) mod batch;
pub(crate) mod update;
use crate::{
    jobs::{Ctx, FResult, Fail},
    App,
};
use genome_core::{model::ProgressKind, AppError, AppResult, ErrorCode};
use rusqlite::{params, Connection, OpenFlags};
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{BufRead, BufReader, Read},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc,
    },
};
use tokio_util::sync::CancellationToken;

fn invalid() -> AppError {
    AppError::invalid(
        "需要带发布日期、GRCh37/38 版本和 8 列无样本记录的 ClinVar VCF",
        "Expected dated GRCh37/38 ClinVar VCF with eight columns and no samples",
    )
}
fn path_for(base: &Path, sha: &str) -> AppResult<PathBuf> {
    if sha.len() != 64 || !sha.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(invalid());
    }
    Ok(base.join(format!("clinvar-{sha}.sqlite")))
}
fn open(base: &Path, sha: &str) -> AppResult<Connection> {
    let p = path_for(base, sha)?;
    if !p.is_file() || p.is_symlink() {
        return Err(AppError::not_found());
    }
    Connection::open_with_flags(p, OpenFlags::SQLITE_OPEN_READ_ONLY).map_err(AppError::internal)
}
fn metadata(db: &Connection) -> AppResult<Value> {
    let text: String = db
        .query_row("SELECT data FROM meta", [], |r| r.get(0))
        .map_err(AppError::internal)?;
    Ok(serde_json::from_str(&text)?)
}
pub async fn list(app: &App) -> AppResult<Vec<Value>> {
    let base = app.cfg.private_dir();
    tokio::task::spawn_blocking(move || {
        let mut out = Vec::new();
        for item in fs::read_dir(&base)? {
            let name = item?.file_name();
            if let Some(sha) = name
                .to_str()
                .and_then(|n| n.strip_prefix("clinvar-"))
                .and_then(|n| n.strip_suffix(".sqlite"))
            {
                out.push(metadata(&open(&base, sha)?)?);
            }
        }
        out.sort_by(|a, b| b["date"].as_str().cmp(&a["date"].as_str()));
        Ok(out)
    })
    .await
    .map_err(AppError::internal)?
}
pub fn remove(app: &App, sha: &str) -> AppResult<()> {
    fs::remove_file(path_for(&app.cfg.private_dir(), sha)?)?;
    Ok(())
}

#[derive(Deserialize)]
pub struct Lookup {
    sha256: String,
    assembly: String,
    chrom: String,
    pos: u32,
    reference: String,
    alternate: String,
}
fn chrom(s: &str) -> &str {
    match s.strip_prefix("chr").unwrap_or(s) {
        "M" => "MT",
        v => v,
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Region {
    sha256: String,
    assembly: String,
    chrom: String,
    start: u32,
    end: u32,
}
fn browse(base: &Path, q: Region) -> AppResult<Value> {
    let chr = chrom(&q.chrom);
    if chr.is_empty()
        || chr.len() > 128
        || !chr.bytes().all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b))
        || q.start == 0
        || q.end < q.start
        || q.end - q.start >= 20000
    {
        return Err(AppError::invalid(
            "请检查染色体和区间（最多 20,000 bp）",
            "Check chromosome and range (up to 20,000 bp)",
        ));
    }
    let (db, _) = batch::validate(base, &q.sha256, &q.assembly)?;
    // Keep unsupported symbolic and very long alleles out of exact lookup.
    let mut stmt = db
        .prepare(
            "SELECT DISTINCT pos,ref,alt FROM evidence WHERE chrom=? AND pos BETWEEN ? AND ?
         AND length(ref) BETWEEN 1 AND 10000 AND length(alt) BETWEEN 1 AND 10000
         AND ref NOT GLOB '*[^ACGTN]*' AND alt NOT GLOB '*[^ACGTN]*'
         ORDER BY pos,ref,alt LIMIT 101",
        )
        .map_err(AppError::internal)?;
    let mut rows = stmt
        .query_map(params![chr, q.start, q.end], |r| {
            Ok(json!({"pos":r.get::<_,u32>(0)?,"reference":r.get::<_,String>(1)?,"alternate":r.get::<_,String>(2)?}))
        })
        .map_err(AppError::internal)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(AppError::internal)?;
    let more = rows.len() > 100;
    rows.truncate(100);
    Ok(json!({"rows":rows,"more":more}))
}
pub async fn region(app: &App, q: Region) -> AppResult<Value> {
    let base = app.cfg.private_dir();
    tokio::task::spawn_blocking(move || browse(&base, q))
        .await
        .map_err(AppError::internal)?
}
fn query(db: &Connection, q: Lookup) -> AppResult<Vec<Value>> {
    let m = metadata(db)?;
    if m["assembly"] != q.assembly || m["sha256"] != q.sha256 || m["source"] != "ClinVar" {
        return Err(AppError::new(ErrorCode::ReferenceMismatch));
    }
    if q.pos == 0
        || q.chrom.is_empty()
        || q.chrom.len() > 128
        || [&q.reference, &q.alternate]
            .iter()
            .any(|s| s.is_empty() || s.len() > 10000 || !s.bytes().all(|b| b"ACGTNacgtn".contains(&b)))
    {
        return Err(AppError::invalid(
            "请检查位置与 REF、ALT 碱基",
            "Check position and REF/ALT bases",
        ));
    }
    evidence(
        db,
        &q.chrom,
        q.pos,
        &q.reference.to_ascii_uppercase(),
        &q.alternate.to_ascii_uppercase(),
    )
}

pub(crate) fn evidence(
    db: &Connection,
    chr: &str,
    pos: u32,
    reference: &str,
    alternate: &str,
) -> AppResult<Vec<Value>> {
    review_evidence(db, chr, pos, reference, alternate)?
        .ok_or_else(|| AppError::invalid("匹配结果过多，无法完整显示", "Too many matches to display safely"))
}

fn evidence_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Value> {
    let field = |i| r.get::<_, Option<String>>(i);
    let sig = field(1)?;
    let review = field(2)?;
    let conflicts = field(3)?;
    let conflict = conflicts.is_some()
        || [&sig, &review].iter().any(|v| {
            v.as_ref().is_some_and(|s| {
                s.to_ascii_lowercase()
                    .replace("no_conflicts", "")
                    .replace("no conflicts", "")
                    .contains("conflict")
            })
        });
    Ok(json!({
        "variation_id":r.get::<_,i64>(0)?,
        "classification":sig, "review":review,
        "conflicts":conflicts, "conflict":conflict, "condition":field(4)?
    }))
}

// Distinguish a presentation limit from an unreadable or damaged database.
// A batch may omit an oversized locus but must never display one side only.
pub(crate) fn review_evidence(
    db: &Connection,
    chr: &str,
    pos: u32,
    reference: &str,
    alternate: &str,
) -> AppResult<Option<Vec<Value>>> {
    let mut stmt = db
        .prepare_cached(
            "SELECT variation,classification,review,conflicts,condition
           FROM evidence WHERE chrom=? AND pos=? AND ref=? AND alt=? LIMIT 51",
        )
        .map_err(AppError::internal)?;
    let args = params![chrom(chr), pos, reference, alternate];
    let mut rows = Vec::new();
    let mut matches = stmt.query(args).map_err(AppError::internal)?;
    let mut size = 0usize;
    while let Some(r) = matches.next().map_err(AppError::internal)? {
        if rows.len() >= 50 {
            return Ok(None);
        }
        let row = evidence_row(r).map_err(AppError::internal)?;
        size += row.to_string().len();
        if size > (2 << 20) {
            return Ok(None);
        }
        rows.push(row);
    }
    Ok(Some(rows))
}
pub async fn lookup(app: &App, q: Lookup) -> AppResult<Vec<Value>> {
    let base = app.cfg.private_dir();
    tokio::task::spawn_blocking(move || query(&open(&base, &q.sha256)?, q))
        .await
        .map_err(AppError::internal)?
}

pub(crate) struct Meter {
    pub(crate) file: File,
    pub(crate) hash: Sha256,
    pub(crate) done: Arc<AtomicU64>,
}
impl Read for Meter {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = self.file.read(buf)?;
        self.hash.update(&buf[..n]);
        self.done.fetch_add(n as u64, Ordering::Relaxed);
        Ok(n)
    }
}

fn build(source: &Path, tmp: &Path, sha: &str, cancel: &CancellationToken, done: Arc<AtomicU64>) -> AppResult<Value> {
    let mut meter = Meter {
        file: File::open(source)?,
        hash: Sha256::new(),
        done,
    };
    let mut raw = BufReader::new(&mut meter);
    let gzip = raw.fill_buf()?.starts_with(&[31, 139]);
    let input: Box<dyn Read> = if gzip {
        Box::new(flate2::read::MultiGzDecoder::new(raw))
    } else {
        Box::new(raw)
    };
    let mut input = BufReader::with_capacity(128 * 1024, input);
    let mut db = Connection::open(tmp).map_err(AppError::internal)?;
    // Disable journaling only on the disposable copy used for initial indexing.
    db.execute_batch("PRAGMA journal_mode=OFF; PRAGMA synchronous=OFF; PRAGMA max_page_count=2097152;
        CREATE TABLE meta(data TEXT);
        CREATE TABLE evidence(chrom TEXT,pos INTEGER,ref TEXT,alt TEXT,variation INTEGER,classification TEXT,review TEXT,conflicts TEXT,condition TEXT);
        CREATE INDEX locus ON evidence(chrom,pos);").map_err(AppError::internal)?;
    let tx = db.transaction().map_err(AppError::internal)?;
    let mut insert = tx
        .prepare("INSERT INTO evidence VALUES(?,?,?,?,?,?,?,?,?)")
        .map_err(AppError::internal)?;
    let mut line = String::new();
    let (mut date, mut assembly) = (String::new(), String::new());
    let (mut source_ok, mut header, mut format) = (false, false, false);
    let mut count = 0u64;
    let mut total = 0u64;
    loop {
        if cancel.is_cancelled() {
            return Err(AppError::new(ErrorCode::JobInterrupted));
        }
        line.clear();
        let n = input.by_ref().take(2 << 20).read_line(&mut line)?;
        if n == 0 {
            break;
        }
        total += n as u64;
        if n >= 2 << 20 || total > 16 << 30 || !line.ends_with('\n') {
            return Err(invalid());
        }
        let row = line.trim_end_matches(['\r', '\n']);
        if !header {
            if let Some(v) = row.strip_prefix("##fileformat=") {
                if format || !v.starts_with("VCFv4.") {
                    return Err(invalid());
                }
                format = true
            } else if let Some(v) = row.strip_prefix("##source=") {
                if source_ok || v != "ClinVar" {
                    return Err(invalid());
                }
                source_ok = true
            } else if let Some(v) = row.strip_prefix("##fileDate=") {
                if !date.is_empty() {
                    return Err(invalid());
                }
                date = chrono::NaiveDate::parse_from_str(v, "%Y-%m-%d")
                    .or_else(|_| chrono::NaiveDate::parse_from_str(v, "%Y%m%d"))
                    .map_err(|_| invalid())?
                    .to_string()
            } else if let Some(v) = row.strip_prefix("##reference=") {
                if !assembly.is_empty() || !matches!(v, "GRCh37" | "GRCh38") {
                    return Err(invalid());
                }
                assembly = v.into();
            } else if row == "#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO" {
                if !format || !source_ok || date.is_empty() || assembly.is_empty() {
                    return Err(invalid());
                }
                header = true;
            } else if !row.starts_with("##") {
                return Err(invalid());
            }
            continue;
        }
        let mut columns = row.split('\t');
        let mut next = || columns.next().filter(|x| !x.is_empty()).ok_or_else(invalid);
        let chr = chrom(next()?);
        let pos = next()?.parse::<u32>().map_err(|_| invalid())?;
        let variation = next()?.parse::<u32>().map_err(|_| invalid())?;
        let reference = next()?;
        let alt = next()?;
        next()?;
        next()?;
        let info = next()?;
        if columns.next().is_some() || chr.is_empty() || pos == 0 || variation == 0 || alt.contains(',') {
            return Err(invalid());
        }
        let mut fields = [None; 4];
        let mut allele = false;
        for f in info.split(';') {
            if let Some((k, v)) = f.split_once('=') {
                let i = match k {
                    "ALLELEID" => {
                        allele = v.parse::<u32>().is_ok();
                        continue;
                    }
                    "CLNSIG" => 0,
                    "CLNREVSTAT" => 1,
                    "CLNSIGCONF" => 2,
                    "CLNDN" => 3,
                    _ => continue,
                };
                if v != "." && !v.is_empty() {
                    fields[i] = Some(v)
                }
            }
        }
        if !allele {
            return Err(invalid());
        }
        insert
            .execute(params![
                chr, pos, reference, alt, variation, fields[0], fields[1], fields[2], fields[3]
            ])
            .map_err(AppError::internal)?;
        count += 1;
    }
    drop(input);
    drop(insert);
    if count == 0 {
        return Err(invalid());
    }
    if hex::encode(meter.hash.finalize()) != sha {
        return Err(AppError::new(ErrorCode::ChecksumFailed));
    }
    let meta = json!({"source":"ClinVar","date":date,"assembly":assembly,"records":count,"sha256":sha,"imported":crate::now()});
    tx.execute("INSERT INTO meta VALUES (?)", [meta.to_string()])
        .map_err(AppError::internal)?;
    tx.commit().map_err(AppError::internal)?;
    db.close().map_err(|(_, e)| AppError::internal(e))?;
    Ok(meta)
}

pub(crate) async fn import(ctx: &Ctx, path: PathBuf, sha: String) -> FResult<Value> {
    index(ctx, path, sha, None).await
}

async fn index(ctx: &Ctx, path: PathBuf, sha: String, source: Option<update::Release>) -> FResult<Value> {
    let base = ctx.app.cfg.private_dir();
    let dest = path_for(&base, &sha)?;
    if dest.exists() {
        return Err(AppError::new(ErrorCode::OutputExists).into());
    }
    let total = path.metadata()?.len().max(1);
    let done = Arc::new(AtomicU64::new(0));
    let progress = done.clone();
    let token = ctx.cancel.clone();
    ctx.stage("ClinVar SQLite", ProgressKind::Exact, Some(0.)).await;
    let mut h = tokio::task::spawn_blocking(move || -> AppResult<_> {
        let tmp = tempfile::Builder::new().suffix(".part").tempfile_in(base)?;
        let mut meta = build(&path, tmp.path(), &sha, &token, progress)?;
        if let Some(release) = source {
            meta = release.certify(tmp.path(), &sha)?;
        }
        tmp.as_file().sync_all()?;
        Ok((tmp, meta))
    });
    let result = loop {
        tokio::select! {
            res=&mut h=>break res.map_err(AppError::internal)?,
            _=tokio::time::sleep(std::time::Duration::from_secs(1))=>{
                let n=done.load(Ordering::Relaxed);
                ctx.update_exact_progress(Some(n as f64/total as f64),n).await;
            }
        }
    };
    ctx.check_cancel()?;
    let (tmp, meta) = result.map_err(Fail::Error)?;
    tmp.persist_noclobber(dest).map_err(|e| AppError::from(e.error))?;
    Ok(meta)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    const VCF:&str="##fileformat=VCFv4.1\n##fileDate=20260101\n##source=ClinVar\n##reference=GRCh37\n#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\n1\t42\t123\tA\tG\t.\t.\tALLELEID=1;CLNSIG=Conflicting_classifications_of_pathogenicity;CLNREVSTAT=criteria_provided;CLNSIGCONF=conflict\n1\t43\t124\tA\tG\t.\t.\tALLELEID=2\n";
    fn fixture(data: &[u8], cancel: &CancellationToken) -> AppResult<(tempfile::TempDir, String)> {
        let dir = tempfile::tempdir()?;
        let p = dir.path().join("local.vcf");
        fs::write(&p, data)?;
        let digest = hex::encode(Sha256::digest(data));
        let dest = path_for(dir.path(), &digest)?;
        build(&p, &dest, &digest, cancel, Default::default())?;
        Ok((dir, digest))
    }
    #[test]
    fn region_does_not_offer_unsupported_alleles() {
        let data = format!("{VCF}1\t44\t125\tA\t<DEL>\t.\t.\tALLELEID=3\n");
        let (tmp, sha256) = fixture(data.as_bytes(), &CancellationToken::new()).unwrap();
        let out = browse(
            tmp.path(),
            Region {
                sha256,
                assembly: "GRCh37".into(),
                chrom: "1".into(),
                start: 44,
                end: 44,
            },
        )
        .unwrap();
        assert_eq!(out["rows"], json!([]));
    }
    #[test]
    fn explicit_no_conflicts_does_not_trigger_warning() {
        for (status, expected) in [
            ("criteria_provided,_multiple_submitters,_no_conflicts", false),
            ("criteria_provided,_conflicting_classifications", true),
            ("no_conflicts|conflicting_interpretations", true),
            ("no_conflicts;CLNSIGCONF=discordant", true),
            ("no_conflicts;CLNSIG=Conflicting_classifications_of_pathogenicity", true),
        ] {
            let data = VCF.replace("ALLELEID=2", &format!("ALLELEID=2;CLNREVSTAT={status}"));
            let (tmp, sha) = fixture(data.as_bytes(), &CancellationToken::new()).unwrap();
            let db = open(tmp.path(), &sha).unwrap();
            let rows = query(
                &db,
                Lookup {
                    sha256: sha,
                    assembly: "GRCh37".into(),
                    chrom: "1".into(),
                    pos: 43,
                    reference: "A".into(),
                    alternate: "G".into(),
                },
            )
            .unwrap();
            assert_eq!(rows[0]["conflict"], expected, "{status}");
        }
    }
    #[test]
    fn evidence_is_assembly_and_allele_specific() {
        let mut gzip = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        gzip.write_all(VCF.as_bytes()).unwrap();
        let bytes = gzip.finish().unwrap();
        let (tmp, sha) = fixture(&bytes, &CancellationToken::new()).unwrap();
        let db = open(tmp.path(), &sha).unwrap();
        let range = |a: &str, start, end| {
            browse(
                tmp.path(),
                Region {
                    sha256: sha.clone(),
                    assembly: a.into(),
                    chrom: "chr1".into(),
                    start,
                    end,
                },
            )
        };
        assert!(range("GRCh38", 42, 43).is_err());
        assert!(range("GRCh37", 42, 41).is_err());
        assert!(range("GRCh37", 1, 20001).is_err());
        assert_eq!(range("GRCh37", 42, 43).unwrap()["rows"].as_array().unwrap().len(), 2);
        assert_eq!(range("GRCh37", 43, 43).unwrap()["rows"][0]["pos"], 43);
        let find = |version: &str, pos, alt: &str| {
            query(
                &db,
                Lookup {
                    sha256: sha.clone(),
                    assembly: version.into(),
                    chrom: "chr1".into(),
                    pos,
                    reference: "a".into(),
                    alternate: alt.into(),
                },
            )
        };
        assert!(find("GRCh38", 42, "G").is_err());
        assert!(find("GRCh37", 42, "T").unwrap().is_empty());
        assert_eq!(find("GRCh37", 42, "G").unwrap()[0]["conflict"], true);
        assert!(find("GRCh37", 43, "G").unwrap()[0]["classification"].is_null());
        assert!(fixture(&bytes[..bytes.len() - 3], &CancellationToken::new()).is_err());
        assert!(path_for(tmp.path(), "../../other").is_err());
    }
    #[test]
    fn rejects_samples_bad_source_incomplete_data_and_cancellation() {
        for data in [
            VCF.replace("INFO\n", "INFO\tFORMAT\tSAMPLE\n"),
            VCF.replace("ClinVar", "unknown"),
            VCF.replace("GRCh37", "unknown"),
            VCF.replace("ALLELEID=2", "GT=0"),
            VCF.trim_end().to_owned(),
        ] {
            assert!(fixture(data.as_bytes(), &CancellationToken::new()).is_err());
        }
        let token = CancellationToken::new();
        token.cancel();
        assert_eq!(
            fixture(VCF.as_bytes(), &token).unwrap_err().code,
            ErrorCode::JobInterrupted
        );
    }
}
