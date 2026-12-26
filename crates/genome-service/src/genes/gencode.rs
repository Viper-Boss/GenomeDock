// SPDX-License-Identifier: AGPL-3.0-only
//! Curated CHR releases only. No user input is interpolated into a network request.
use super::*;
use crate::jobs::{check_space, Fail};
use std::time::{Duration, Instant};
use tokio::io::AsyncWriteExt;
static SLOT: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);

#[derive(Serialize, Clone, Copy)]
struct Edition {
    assembly: &'static str,
    release: &'static str,
    url: &'static str,
    sha256: &'static str,
    bytes: u64,
}
const EDITIONS: [Edition; 2] = [
    Edition {
        assembly: "GRCh37",
        release: "GENCODE v19",
        url: "https://ftp.ebi.ac.uk/pub/databases/gencode/Gencode_human/release_19/gencode.v19.annotation.gtf.gz",
        sha256: "9909e8123a40eca090c3f8e501633f7cc65cd6c4adb83b95009745eca3564d70",
        bytes: 37991892,
    },
    Edition {
        assembly: "GRCh38",
        release: "GENCODE v50",
        url: "https://ftp.ebi.ac.uk/pub/databases/gencode/Gencode_human/release_50/gencode.v50.annotation.gtf.gz",
        sha256: "83fba3e9b03f0b8c958f3595c6c350adc55f468abf8b0e47b6d5284cfe13a453",
        bytes: 124527720,
    },
];

fn compatible(rows: &[ContigDigest]) -> Option<Edition> {
    let a = assembly(rows)?;
    let d = EDITIONS.into_iter().find(|d| d.assembly == a)?;
    let names = (1..=22)
        .map(|n| n.to_string())
        .chain(["X", "Y", "MT"].map(String::from));
    for name in names {
        let alias = genome_core::reference::alias_name(&name)?;
        let mut candidates = rows.iter().filter(|r| r.name == name || r.name == alias);
        if !dictionary::matches_primary(a, candidates.next()?) || candidates.next().is_some() {
            return None;
        }
    }
    Some(d)
}
pub async fn offer(app: &App, rid: &str) -> AppResult<Value> {
    if references::get(app, rid).await?.validation_status != ValidationStatus::Verified {
        return Ok(Value::Null);
    }
    Ok(json!(compatible(&references::contigs(app, rid).await?)))
}
pub(crate) async fn prepare(app: &App, rid: &str) -> AppResult<Value> {
    let _permit = app.online().await?;
    let offer = offer(app, rid).await?;
    if offer.is_null() {
        return Err(mismatch());
    }
    Ok(offer)
}
fn network() -> AppError {
    AppError::new(ErrorCode::EngineFailed).with_messages(
        "无法完整获取 GENCODE 文件，请检查网络后重试",
        "Incomplete GENCODE download. Check network and retry.",
    )
}
fn validate_range(offset: u64, total: u64, range: Option<&str>, status: reqwest::StatusCode) -> AppResult<()> {
    if offset == 0 && status == reqwest::StatusCode::OK && range.is_none() {
        return Ok(());
    }
    if offset > 0
        && offset < total
        && status == reqwest::StatusCode::PARTIAL_CONTENT
        && range == Some(format!("bytes {offset}-{}/{total}", total - 1).as_str())
    {
        return Ok(());
    }
    Err(network())
}
#[test]
fn resume_requires_exact_interval() {
    use reqwest::StatusCode as S;
    assert!(validate_range(50, 100, Some("bytes 50-99/100"), S::PARTIAL_CONTENT).is_ok());
    assert!(validate_range(50, 100, None, S::OK).is_err());
    assert!(validate_range(50, 100, Some("bytes 49-99/100"), S::PARTIAL_CONTENT).is_err());
    assert!(validate_range(50, 100, Some("bytes 50-99/101"), S::PARTIAL_CONTENT).is_err());
}
async fn fetch(ctx: &Ctx, d: Edition) -> FResult<tempfile::NamedTempFile> {
    let base = ctx.app.cfg.private_dir();
    check_space(&ctx.app, &base, 4 << 30).await?;
    ctx.stage("GENCODE · HTTPS", ProgressKind::Exact, Some(0.)).await;
    let client = reqwest::Client::builder()
        .https_only(true)
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(20))
        .read_timeout(Duration::from_secs(90))
        .timeout(Duration::from_secs(3600))
        .build()
        .map_err(|_| network())?;
    let tmp = tempfile::Builder::new().suffix(".gtf.gz.part").tempfile_in(&base)?;
    let mut out = tokio::io::BufWriter::with_capacity(1024 * 1024, tokio::fs::File::from_std(tmp.reopen()?));
    let mut hash = Sha256::new();
    let mut n = 0u64;
    let mut last = Instant::now();
    for attempt in 0..5 {
        if n == d.bytes {
            break;
        }
        if attempt > 0 {
            tokio::time::sleep(Duration::from_secs(attempt * 2)).await
        }
        let mut req = client.get(d.url).header(reqwest::header::ACCEPT_ENCODING, "identity");
        if n > 0 {
            req = req.header(reqwest::header::RANGE, format!("bytes={n}-"))
        }
        let Ok(mut response) = req.send().await else { continue };
        if response.status().is_server_error() {
            continue;
        }
        let range = response
            .headers()
            .get(reqwest::header::CONTENT_RANGE)
            .and_then(|s| s.to_str().ok());
        validate_range(n, d.bytes, range, response.status())?;
        if response.content_length().is_some_and(|size| size != d.bytes - n) {
            return Err(network().into());
        }
        while let Ok(Some(chunk)) = response.chunk().await {
            n += chunk.len() as u64;
            if n > d.bytes {
                return Err(network().into());
            }
            hash.update(&chunk);
            out.write_all(&chunk).await?;
            if last.elapsed() > Duration::from_millis(500) {
                ctx.update_exact_progress(Some(n as f64 / d.bytes as f64), n).await;
                last = Instant::now()
            }
        }
    }
    out.flush().await?;
    if n != d.bytes {
        return Err(network().into());
    }
    if hex::encode(hash.finalize()) != d.sha256 {
        return Err(AppError::new(ErrorCode::ChecksumFailed).into());
    }
    Ok(tmp)
}
pub(crate) async fn execute(ctx: &Ctx) -> FResult<Value> {
    let _slot = SLOT.try_acquire().map_err(|_| AppError::new(ErrorCode::Conflict))?;
    let rid = ctx.param_str("reference_id").ok_or_else(mismatch)?;
    let rows = references::contigs(&ctx.app, &rid).await?;
    let d = compatible(&rows).ok_or_else(mismatch)?;
    if references::get(&ctx.app, &rid).await?.validation_status != ValidationStatus::Verified
        || ctx.job.params["gencode"] != json!(d)
    {
        return Err(mismatch().into());
    }
    let id = index_id(&rid, d.sha256);
    let base = ctx.app.cfg.private_dir();
    if path(&base, &id)?.try_exists()? {
        return Ok(tokio::task::spawn_blocking(move || -> AppResult<_> {
            let (db, mut meta) = open(&base, &id)?;
            let check: String = db
                .query_row("PRAGMA quick_check", [], |r| r.get(0))
                .map_err(AppError::internal)?;
            if check != "ok"
                || meta["sha256"] != d.sha256
                || meta["reference_id"] != rid
                || meta["assembly"] != d.assembly
            {
                return Err(mismatch());
            }
            meta["unchanged"] = json!(true);
            Ok(meta)
        })
        .await
        .map_err(AppError::internal)??);
    }
    let tmp = {
        let _permit = ctx.app.online().await?;
        tokio::select! {_=ctx.cancel.cancelled()=>return Err(Fail::Cancelled), t=fetch(ctx,d)=>t?}
    };
    ctx.check_cancel()?;
    let spec = Import {
        path: String::new(),
        reference_id: rid,
        release: d.release.into(),
        assembly: d.assembly.into(),
        sha256: Some(d.sha256.into()),
    };
    index(ctx, spec, tmp.path().into()).await
}

#[test]
fn full_primary_dictionary_required() {
    for (d, tsv) in EDITIONS.into_iter().zip([
        include_str!("../../../genome-core/src/assembly19.tsv"),
        include_str!("../../../genome-core/src/assembly38.tsv"),
    ]) {
        let mut rows: Vec<_> = tsv
            .lines()
            .skip(1)
            .take(25)
            .map(|line| {
                let mut c = line.split('\t');
                ContigDigest {
                    name: c.next().unwrap().into(),
                    length: c.next().unwrap().parse().unwrap(),
                    md5: c.next().unwrap().into(),
                }
            })
            .collect();
        assert_eq!(compatible(&rows).unwrap().sha256, d.sha256);
        assert!(compatible(&rows[..24]).is_none());
        if let Some(dir) = std::env::var_os("GD_TEST_GENCODE") {
            let tmp = tempfile::tempdir().unwrap();
            let spec = Import {
                path: String::new(),
                reference_id: "test".into(),
                release: d.release.into(),
                assembly: d.assembly.into(),
                sha256: Some(d.sha256.into()),
            };
            let src = PathBuf::from(dir).join(d.url.rsplit('/').next().unwrap());
            let m = build(
                &spec,
                &rows,
                &src,
                &tmp.path().join("index"),
                &CancellationToken::new(),
                Arc::default(),
            )
            .unwrap();
            eprintln!("{}", m);
            assert!(m["genes"].as_u64().unwrap() > 50000);
            assert_eq!(m["skipped_exons"], 0);
        }
        rows[1].md5 = "0".repeat(32);
        assert!(compatible(&rows).is_none())
    }
}
