// SPDX-License-Identifier: AGPL-3.0-only
//! Read-only summaries. No sample IDs, query history or file paths in responses.
use super::window::{capture, dense, safe_name, vcf_source, VcfHeader, SLOTS};
use super::*;
use crate::genes::{self, token};
use genome_tools::ToolCommand;

use rusqlite::params;
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Gene {
    pub id: String,
    pub reference_id: String,
    pub chr: String,
    pub gid: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Personal {
    pub gene: Gene,
    pub file_id: String,
    pub vcf_id: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Density {
    pub file_id: String,
    pub reference_id: String,
    pub vcf_id: String,
}

fn bad() -> AppError {
    AppError::invalid("无法解析或校验本地 VCF，请核对文件和索引", "Check local VCF and index")
}
struct Locus {
    lo: u64,
    hi: u64,
    info: Value,
}
async fn locus(app: &App, q: Gene) -> AppResult<Locus> {
    if !safe_name(&q.chr) || !token(&q.gid) {
        return Err(mismatch());
    }
    let base = app.cfg.private_dir();
    tokio::task::spawn_blocking(move || -> AppResult<Locus> {
        let (db,meta)=genes::open(&base,&q.id)?;
        if meta["reference_id"]!=q.reference_id{return Err(mismatch())}
        let (symbol,strand,lo,hi,count):(String,String,u64,u64,u64)=db.query_row(
           "SELECT symbol,strand,lo,hi,n FROM genes WHERE chr=? AND gid=?",params![q.chr,q.gid],
           |r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?))).map_err(|_|AppError::not_found())?;
        if !token(&symbol)||lo==0||hi<lo||hi>u32::MAX as u64{return Err(mismatch())}
        let sql="SELECT tid,lo,hi,n FROM transcript WHERE chr=? AND gid=? ORDER BY lo,tid LIMIT 100";
        let mut stmt=db.prepare(sql).map_err(AppError::internal)?;
        let isoforms=stmt.query_map(params![q.chr,q.gid],|r|{
            Ok(json!({"tid":r.get::<_,String>(0)?,"lo":r.get::<_,u64>(1)?,"hi":r.get::<_,u64>(2)?,"exons":r.get::<_,u64>(3)?}))
        }).map_err(AppError::internal)?.collect::<Result<Vec<_>,_>>().map_err(AppError::internal)?;
        let info=json!({
            "symbol":symbol,"gid":q.gid,"chr":q.chr,"strand":strand,
            "lo":lo,"hi":hi,"count":count,"isoforms":isoforms,
            "release":meta["release"],"assembly":meta["assembly"],"sha256":meta["sha256"]
        });
        Ok(Locus{lo,hi,info})
    }).await.map_err(AppError::internal)?
}
pub async fn gene_detail(app: &App, q: Gene) -> AppResult<Value> {
    Ok(locus(app, q).await?.info)
}

pub(super) fn single_sample(header: &[u8]) -> AppResult<()> {
    let text = std::str::from_utf8(header).map_err(|_| bad())?;
    let mut lines = text.lines().filter(|s| s.starts_with("#CHROM\t"));
    if lines.next().map(|s| s.split('\t').count()) != Some(10)
        || lines.next().is_some()
        || !text.lines().any(|s| s.starts_with("##FORMAT=<ID=GT,"))
    {
        return Err(AppError::invalid(
            "个人汇总需要恰含一个样本及 GT 字段的 VCF",
            "Personal summary requires one sample and a GT field",
        ));
    }
    Ok(())
}
pub(super) fn called(gt: &str, alts: usize) -> AppResult<Option<Vec<usize>>> {
    let values = gt.split(['|', '/']).collect::<Vec<_>>();
    if values.len() > 2 || values.contains(&".") {
        return Ok(None);
    }
    let mut out = Vec::new();
    for s in values {
        let i = s.parse::<usize>().map_err(|_| bad())?;
        if i > alts {
            return Err(bad());
        }
        if i > 0 && !out.contains(&i) {
            out.push(i)
        }
    }
    Ok(Some(out))
}
fn summarize(data: &[u8], seq: &[u8], lo: u64) -> AppResult<Value> {
    let text = std::str::from_utf8(data).map_err(|_| bad())?;
    let (mut records, mut skipped, mut unknown, mut hom_ref, mut snv, mut indel, mut other, mut sites) =
        (0, 0, 0, 0, 0, 0, 0, 0);
    let mut rows = Vec::new();
    for line in text.lines() {
        records += 1;
        if records > 10000 {
            return Err(dense());
        }
        let cols = line.split('\t').collect::<Vec<_>>();
        let [pos, reference, alt, filter, gt] = cols.as_slice() else {
            return Err(bad());
        };
        let pos = pos.parse::<u64>().map_err(|_| bad())?;
        let off = pos.checked_sub(lo).ok_or_else(bad)? as usize;
        if off >= seq.len() {
            return Err(mismatch());
        }
        let alts = alt.split(',').collect::<Vec<_>>();
        let supported = |s: &str| !s.is_empty() && s.len() <= 100 && s.bytes().all(|b| b"ACGT".contains(&b));
        if *filter != "PASS"
            || !supported(reference)
            || !alts.iter().all(|a| supported(a) && a != reference)
            || off + reference.len() > seq.len()
        {
            skipped += 1;
            continue;
        }
        if seq.get(off..off + reference.len()) != Some(reference.as_bytes()) {
            return Err(mismatch());
        }
        let Some(hits) = called(gt, alts.len())? else {
            unknown += 1;
            continue;
        };
        if hits.is_empty() {
            hom_ref += 1;
            continue;
        }
        sites += 1;
        for idx in hits {
            let a = alts[idx - 1];
            let kind = if a.len() == 1 && reference.len() == 1 {
                snv += 1;
                "SNV"
            } else if a.len() != reference.len() {
                indel += 1;
                "INDEL"
            } else {
                other += 1;
                "MNV"
            };
            if rows.len() < 200 {
                rows.push(json!({"pos":pos,"reference":reference,"alternate":a,"kind":kind,"gt":gt,"index":idx}))
            }
        }
    }
    Ok(
        json!({"records":records,"skipped":skipped,"unknown":unknown,"hom_ref":hom_ref,"sites":sites,"snv":snv,"indel":indel,"other":other,"rows":rows,"more":snv+indel+other>200}),
    )
}
pub async fn gene_variants(app: &App, q: Personal) -> AppResult<Value> {
    let _guard = SLOTS.try_acquire().map_err(|_| AppError::new(ErrorCode::Conflict))?;
    let f = files::get(app, &q.file_id).await?;
    current(app, &f)?;
    let fasta = exact(app, &f, &q.gene.reference_id).await?;
    let chr = q.gene.chr.clone();
    let locus = locus(app, q.gene).await?;
    if locus.hi - locus.lo >= 4_000_000 {
        return Err(dense());
    }
    let row = f
        .header
        .as_ref()
        .and_then(|h| h.sequences.iter().find(|r| r.name == chr && r.length >= locus.hi))
        .ok_or_else(mismatch)?;
    let (engine, p, header) = vcf_source(app, &q.vcf_id).await?;
    VcfHeader::parse(&header)?.check(&chr, row.md5.as_deref().ok_or_else(mismatch)?, row.length)?;
    single_sample(&header)?;
    let region = format!("{chr}:{}-{}", locus.lo, locus.hi);
    let tools = app.tools().await?;
    let raw = capture(app, tools.sam().arg("faidx").arg(fasta).arg(&region)).await?;
    let seq = std::str::from_utf8(&raw)
        .map_err(|_| mismatch())?
        .lines()
        .skip(1)
        .collect::<String>()
        .to_ascii_uppercase();
    if seq.len() as u64 != locus.hi - locus.lo + 1 {
        return Err(mismatch());
    }
    let data = capture(
        app,
        ToolCommand::new(engine)
            .args([
                "query",
                "--regions-overlap",
                "0",
                "-r",
                &region,
                "-f",
                "%POS\t%REF\t%ALT\t%FILTER[\t%GT]\n",
            ])
            .arg(p),
    )
    .await?;
    summarize(&data, seq.as_bytes(), locus.lo)
}

pub async fn density(app: &App, q: Density) -> AppResult<Value> {
    let _guard = SLOTS.try_acquire().map_err(|_| AppError::new(ErrorCode::Conflict))?;
    let f = files::get(app, &q.file_id).await?;
    current(app, &f)?;
    exact(app, &f, &q.reference_id).await?;
    let (engine, p, header) = vcf_source(app, &q.vcf_id).await?;
    let data = capture(app, ToolCommand::new(engine).args(["index", "--stats", "--all"]).arg(p)).await?;
    let mut out = serde_json::Map::new();
    let lines = std::str::from_utf8(&data).map_err(|_| bad())?.lines();
    let sequences = &f.header.as_ref().ok_or_else(mismatch)?.sequences;
    let seq: std::collections::HashMap<_, _> = sequences.iter().map(|s| (s.name.as_str(), s)).collect();
    let header = VcfHeader::parse(&header)?;
    let mut refused = None;
    for line in lines {
        let cols = line.split('\t').collect::<Vec<_>>();
        let [chr, len, n] = cols.as_slice() else {
            return Err(bad());
        };

        let Some(r) = seq.get(*chr) else {
            continue;
        };
        let Some(md5) = r.md5.as_deref() else { continue };

        if let Err(e) = header.check(chr, md5, r.length) {
            refused.get_or_insert(e);
            continue;
        }
        if len.parse::<u64>().ok() != Some(r.length) {
            continue;
        }
        if let Ok(n) = n.parse::<u64>() {
            out.insert((*chr).to_owned(), json!(n));
        }
    }
    if out.is_empty() {
        return Err(refused.unwrap_or_else(mismatch));
    }
    Ok(Value::Object(out))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tiles {
    file_id: String,
    reference_id: String,
    chr: String,
    start: u64,
}

fn bins(start: u64, length: u64) -> AppResult<Vec<(u64, u64)>> {
    if start == 0 || start > length || length > u32::MAX as u64 {
        return Err(bad());
    }
    Ok((start - 1..length)
        .step_by(20000)
        .take(50)
        .map(|i| (i, (i + 20000).min(length)))
        .collect())
}
pub async fn tiles(app: &App, q: Tiles) -> AppResult<Value> {
    use std::io::Write;
    let _guard = SLOTS.try_acquire().map_err(|_| AppError::new(ErrorCode::Conflict))?;
    if !safe_name(&q.chr) {
        return Err(mismatch());
    }
    let f = files::get(app, &q.file_id).await?;
    let p = current(app, &f)?;
    let fasta = exact(app, &f, &q.reference_id).await?;
    let idx = checked_index(app, &p, f.format)?.ok_or_else(mismatch)?;
    let r = f
        .header
        .as_ref()
        .and_then(|h| h.sequences.iter().find(|r| r.name == q.chr))
        .ok_or_else(mismatch)?;
    let intervals = bins(q.start, r.length)?;
    let mut bed = tempfile::Builder::new()
        .suffix(".bed")
        .tempfile_in(app.cfg.private_dir())?;
    for (a, b) in &intervals {
        writeln!(bed, "{}\t{a}\t{b}", q.chr)?;
    }
    bed.flush()?;
    let cmd = app
        .tools()
        .await?
        .sam()
        .args(["bedcov", "-X", "-j", "-d", "1", "--reference"])
        .arg(fasta)
        .arg(bed.path())
        .arg(p)
        .arg(idx);
    let data = capture(app, cmd).await?;
    let mut lines = std::str::from_utf8(&data).map_err(|_| bad())?.lines();
    let mut rows = vec![];
    for (a, b) in intervals {
        let mut cols = lines.next().ok_or_else(mismatch)?.split('\t');
        if cols.next() != Some(&q.chr) {
            return Err(mismatch());
        }
        let mut num = || cols.next().and_then(|s| s.parse::<u64>().ok()).ok_or_else(mismatch);
        if num()? != a || num()? != b {
            return Err(mismatch());
        }
        let depth = num()?;
        let covered = num()?;
        if covered > b - a || cols.next().is_some() {
            return Err(mismatch());
        }
        rows.push(json!({"start":a+1,"end":b,"depth":depth as f64/(b-a) as f64,"uncovered":b-a-covered}));
    }
    if lines.next().is_some() {
        return Err(mismatch());
    }
    Ok(json!(rows))
}

#[test]
fn last_partial_bin_is_kept() {
    assert_eq!(bins(1, 20_001).unwrap(), vec![(0, 20_000), (20_000, 20_001)]);
    assert_eq!(bins(1, 1_050_000).unwrap().len(), 50);
    assert_eq!(bins(1_000_001, 1_000_005).unwrap(), vec![(1_000_000, 1_000_005)]);
    assert!(bins(0, 100).is_err());
    assert!(bins(101, 100).is_err());
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_called_pass_alleles() {
        let s=summarize(b"1\tA\tC,G\tPASS\t2|2\n2\tC\tT,G\tPASS\t1/2\n3\tT\tTA\tPASS\t1\n4\tA\tG\tPASS\t./1\n5\tC\tG\tPASS\t0/0\n6\tG\tA\t.\t0/1\n",b"ACTACG",1).unwrap();
        assert_eq!(s["sites"], 3);
        assert_eq!(s["snv"], 3);
        assert_eq!(s["indel"], 1);
        assert_eq!(s["unknown"], 1);
        assert_eq!(s["skipped"], 1);
        assert_eq!(s["hom_ref"], 1);
        assert_eq!(s["rows"][0]["alternate"], "G");
        assert!(summarize(b"1\tC\tT\tPASS\t0/1\n", b"A", 1).is_err());
        assert!(called("0/3", 2).is_err());
    }
    #[test]
    fn personal_requires_one_sample() {
        let h = "##FORMAT=<ID=GT,Number=1>\n#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\tFORMAT";
        for suffix in ["", "\tone\ttwo"] {
            assert!(single_sample(format!("{h}{suffix}").as_bytes()).is_err())
        }
        assert!(single_sample(format!("{h}\tone").as_bytes()).is_ok())
    }
}
