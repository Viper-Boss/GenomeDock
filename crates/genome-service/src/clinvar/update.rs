// SPDX-License-Identifier: AGPL-3.0-only
//! Explicit public-data fetch only. Neither the file registry nor personal
//! variants participate in URL construction, requests or update checks.
use super::*;
use reqwest::{Client, Response, StatusCode};
use std::time::{Duration, Instant};
use tokio::io::AsyncWriteExt;

const LIMIT: u64 = 1024 * 1024 * 1024;
static SLOT: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);
pub(crate) fn endpoint(assembly: &str) -> AppResult<&'static str> {
    match assembly {
        "GRCh37" => Ok("https://ftp.ncbi.nlm.nih.gov/pub/clinvar/vcf_GRCh37/"),
        "GRCh38" => Ok("https://ftp.ncbi.nlm.nih.gov/pub/clinvar/vcf_GRCh38/"),
        _ => Err(AppError::invalid("请选择 GRCh37 或 GRCh38", "Choose GRCh37 or GRCh38")),
    }
}

fn network() -> AppError {
    AppError::new(ErrorCode::EngineFailed).with_messages(
        "无法从 NCBI 获取完整的 ClinVar 文件，请检查网络后重试",
        "Unable to fetch a complete ClinVar file from NCBI. Check connectivity and retry.",
    )
}
fn checksum() -> AppError {
    AppError::new(ErrorCode::ChecksumFailed)
}
pub(super) struct Release {
    assembly: String,
    date: String,
    md5: String,
}
impl Release {
    fn parse(assembly: &str, payload: &[u8]) -> AppResult<Self> {
        let text = std::str::from_utf8(payload).map_err(|_| checksum())?;
        let mut tokens = text.split_whitespace();
        let md5 = tokens.next().ok_or_else(checksum)?.to_ascii_lowercase();
        let file = tokens.next().ok_or_else(checksum)?;
        if tokens.next().is_some()
            || md5.len() != 32
            || !md5.bytes().all(|b| b.is_ascii_hexdigit())
            || !file.contains(&format!("/vcf_{assembly}/"))
        {
            return Err(checksum());
        }
        let stamp = file
            .rsplit('/')
            .next()
            .and_then(|s| s.strip_prefix("clinvar_"))
            .and_then(|s| s.strip_suffix(".vcf.gz"))
            .ok_or_else(checksum)?;
        let date = chrono::NaiveDate::parse_from_str(stamp, "%Y%m%d")
            .map_err(|_| checksum())?
            .to_string();
        Ok(Self {
            assembly: assembly.into(),
            date,
            md5,
        })
    }
    fn verify(&self, meta: &Value) -> AppResult<()> {
        if meta["assembly"] != self.assembly || meta["date"] != self.date {
            return Err(checksum());
        }
        Ok(())
    }
    // A manual import may already have indexed exactly these bytes. Only
    // persist the publisher digest after checking the existing index.
    pub(super) fn certify(&self, path: &Path, sha: &str) -> AppResult<Value> {
        if !path.is_file() || path.is_symlink() {
            return Err(AppError::not_found());
        }
        let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_WRITE).map_err(AppError::internal)?;
        let mut meta = metadata(&db)?;
        self.verify(&meta)?;
        if meta["sha256"] != sha {
            return Err(checksum());
        }
        let check: String = db
            .query_row("PRAGMA quick_check", [], |r| r.get(0))
            .map_err(AppError::internal)?;
        if check != "ok" {
            return Err(checksum());
        }
        meta["provider"] = json!("NCBI");
        meta["md5"] = json!(self.md5);
        db.execute("UPDATE meta SET data=?", [meta.to_string()])
            .map_err(AppError::internal)?;
        Ok(meta)
    }
    fn current(&self, installed: &[Value]) -> AppResult<Option<Value>> {
        for meta in installed.iter().filter(|m| m["assembly"] == self.assembly) {
            if meta["date"].as_str().is_some_and(|d| d > self.date.as_str()) {
                return Err(AppError::new(ErrorCode::Conflict)
                    .with_messages("本地版本更新，已拒绝降级", "Local release is newer. Downgrade refused."));
            }
            if meta["md5"] == self.md5 && meta["date"] == self.date && meta["provider"] == "NCBI" {
                let mut current = meta.clone();
                current["unchanged"] = json!(true);
                return Ok(Some(current));
            }
        }
        Ok(None)
    }
}

async fn get(client: &Client, url: &str, cap: u64) -> AppResult<Response> {
    let res = client.get(url).send().await.map_err(|_| network())?;
    if res.status() != StatusCode::OK || res.content_length().is_some_and(|n| n > cap) {
        return Err(network());
    }
    Ok(res)
}

async fn download(ctx: &Ctx, assembly: &str) -> FResult<Download> {
    let root = endpoint(assembly)?;
    let client = Client::builder()
        .https_only(true)
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(20))
        .read_timeout(Duration::from_secs(90))
        .timeout(Duration::from_secs(3600))
        .user_agent(concat!("GenomeDock/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|_| network())?;
    ctx.stage("NCBI · MD5", ProgressKind::Exact, Some(0.)).await;
    let mut response = get(&client, &format!("{root}clinvar.vcf.gz.md5"), 4096).await?;
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| network())? {
        if body.len() + chunk.len() > 4096 {
            return Err(checksum().into());
        }
        body.extend_from_slice(&chunk);
    }
    let release = Release::parse(assembly, &body)?;
    let installed = list(&ctx.app).await?;
    if let Some(meta) = release.current(&installed)? {
        return Ok(Download::Existing(meta));
    }
    let filename = format!("clinvar_{}.vcf.gz", release.date.replace('-', ""));
    let mut resp = get(&client, &format!("{root}{filename}"), LIMIT).await?;
    let size = resp.content_length().unwrap_or(0);
    let dir = ctx.app.cfg.private_dir();
    crate::jobs::check_space(&ctx.app, &dir, if size == 0 { LIMIT * 2 } else { size * 7 }).await?;
    let tmp = tempfile::Builder::new().suffix(".vcf.gz.part").tempfile_in(&dir)?;
    let mut writer = tokio::io::BufWriter::with_capacity(1024 * 1024, tokio::fs::File::from_std(tmp.reopen()?));
    let mut sha = Sha256::new();
    let mut md5 = md5::Md5::new();
    let mut bytes = 0;
    let mut last = Instant::now();
    ctx.stage("NCBI · VCF", ProgressKind::Exact, Some(0.)).await;
    while let Some(chunk) = resp.chunk().await.map_err(|_| network())? {
        ctx.check_cancel()?;
        bytes += chunk.len() as u64;
        if bytes > LIMIT {
            return Err(network().into());
        }
        sha.update(&chunk);
        md5.update(&chunk);
        writer.write_all(&chunk).await?;
        if last.elapsed() >= Duration::from_millis(800) {
            let fraction = if size == 0 {
                None
            } else {
                Some(bytes as f64 / size as f64)
            };
            ctx.update_exact_progress(fraction, bytes).await;
            last = Instant::now();
        }
    }
    writer.flush().await?;
    drop(writer);
    if bytes == 0 || size != 0 && bytes != size || hex::encode(md5.finalize()) != release.md5 {
        return Err(checksum().into());
    }
    let digest = hex::encode(sha.finalize());
    if installed.iter().any(|m| m["sha256"] == digest) {
        return Ok(Download::Verify(path_for(&dir, &digest)?, digest, release));
    }
    Ok(Download::New(tmp, digest, release))
}

enum Download {
    Existing(Value),
    Verify(PathBuf, String, Release),
    New(tempfile::NamedTempFile, String, Release),
}
pub(crate) async fn execute(ctx: &Ctx) -> FResult<Value> {
    let assembly = ctx.param_str("clinvar_assembly").ok_or_else(invalid)?;
    let _slot = SLOT.try_acquire().map_err(|_| {
        AppError::new(ErrorCode::Conflict).with_messages("已有 ClinVar 更新，请稍后重试", "A ClinVar update is running")
    })?;
    let downloaded = {
        let _online = ctx.app.online().await?;
        tokio::select! {
            _=ctx.cancel.cancelled()=>return Err(Fail::Cancelled),
            value=download(ctx,&assembly)=>value?,
        }
    };
    ctx.check_cancel()?;
    match downloaded {
        Download::Existing(meta) => Ok(meta),
        Download::Verify(path, sha, release) => {
            ctx.stage("ClinVar SQLite", ProgressKind::Unsupported, None).await;
            let mut meta = tokio::task::spawn_blocking(move || release.certify(&path, &sha))
                .await
                .map_err(AppError::internal)??;
            meta["unchanged"] = json!(true);
            Ok(meta)
        }
        Download::New(tmp, sha, release) => {
            let mut meta = index(ctx, tmp.path().to_path_buf(), sha, Some(release)).await?;
            meta["unchanged"] = json!(false);
            Ok(meta)
        }
    }
}

#[test]
fn release_pinning_and_rollback() {
    let digest = "a".repeat(32);
    let body = format!("{digest}  /dir/vcf_GRCh38/clinvar_20261221.vcf.gz\n");
    assert!(endpoint("../GRCh38").is_err());
    assert!(Release::parse("GRCh37", body.as_bytes()).is_err());
    assert!(Release::parse("GRCh38", body.replace("20261221", "20261340").as_bytes()).is_err());
    let r = Release::parse("GRCh38", body.as_bytes()).unwrap();
    assert!(r.verify(&json!({"assembly":"GRCh37","date":"2026-12-21"})).is_err());
    assert!(r.current(&[json!({"assembly":"GRCh38","date":"2026-12-22"})]).is_err());
    assert!(r
        .current(&[json!({"assembly":"GRCh37","date":"2026-12-21","md5":digest})])
        .unwrap()
        .is_none());
    let installed = json!({"assembly":"GRCh38","date":"2026-12-21","md5":digest,"provider":"NCBI"});
    assert_eq!(r.current(&[installed]).unwrap().unwrap()["unchanged"], true);

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("manual.sqlite");
    let db = Connection::open(&path).unwrap();
    db.execute("CREATE TABLE meta(data TEXT)", []).unwrap();
    let manual = json!({"assembly":"GRCh38","date":"2026-12-21","sha256":"local"});
    db.execute("INSERT INTO meta VALUES (?)", [manual.to_string()]).unwrap();
    assert!(r.certify(&path, "wrong").is_err());
    assert_eq!(metadata(&db).unwrap(), manual);
    r.certify(&path, "local").unwrap();
    assert!(r.current(&[metadata(&db).unwrap()]).unwrap().is_some());
}
