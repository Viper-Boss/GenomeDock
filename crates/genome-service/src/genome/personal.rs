// SPDX-License-Identifier: AGPL-3.0-only
//! Local, profile-scoped notebook and bounded, read-only VCF exploration.
use super::{
    explore::{called, single_sample},
    window::{capture, dense, safe_name, vcf_source, VcfHeader, SLOTS},
    *,
};
use crate::{clinvar, genes};
use genome_core::{dictionary, model::ValidationStatus};
use genome_storage::{
    new_id, now,
    rusqlite::{params, Connection, OptionalExtension},
};
use genome_tools::ToolCommand;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
mod review;
const PAGE: usize = 50;

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum Request {
    List,
    Create {
        alias: String,
        vcf: String,
        reference_id: String,
        consent: bool,
    },
    Rename {
        id: String,
        alias: String,
    },
    Consent {
        id: String,
        allow: bool,
    },
    Delete {
        id: String,
    },
    Open {
        id: String,
    },
    Save {
        id: String,
        target: Target,
        body: String,
        favorite: bool,
    },
    Remove {
        id: String,
        target: Target,
    },
    HeightPgs {
        id: String,
        consent: bool,
        research_only: bool,
        model: String,
    },
    TraitReport {
        // Older clients have permission for the first six topics only.
        #[serde(default)]
        extended: bool,
        #[serde(default)]
        polygenic: bool,
        id: String,
        consent: bool,
        predict: bool,
    },
    Traits {
        id: String,
        consent: bool,
        topic: String,
        #[serde(default)]
        polygenic: bool,
        #[serde(default)]
        predict: bool,
    },
    LocusInfo {
        id: String,
    },
    ReviewInfo {
        id: String,
    },
    ReviewFavorites {
        id: String,
        from: String,
        to: String,
    },
    Browse {
        id: String,
        query: Query,
    },
}
#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Target {
    Journal,
    Gene {
        index: String,
        chr: String,
        gid: String,
        symbol: String,
        lo: u64,
        hi: u64,
    },
    Variant {
        chr: String,
        pos: u64,
        reference: String,
        alt: String,
    },
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Query {
    chr: String,
    lo: u64,
    hi: u64,
    page: usize,
    kind: String,
    zygosity: String,
    pass: bool,
    min_qual: Option<f64>,
    clinvar: Option<String>,
    evidence: String,
}
fn invalid() -> AppError {
    AppError::invalid("请检查档案、查询范围和筛选条件", "Check profile, interval and filters")
}
fn conflict() -> AppError {
    AppError::new(ErrorCode::Conflict).with_messages(
        "别名或文件已绑定，或数据已变化。请刷新检查。",
        "Duplicate alias, bound file or changed data. Refresh to check.",
    )
}
fn alias(a: &str) -> AppResult<&str> {
    let a = a.trim();
    if a.is_empty() || a.chars().count() > 40 || a.chars().any(char::is_control) {
        return Err(invalid());
    }
    Ok(a)
}
fn dna(s: &str) -> bool {
    !s.is_empty() && s.len() <= 100 && s.bytes().all(|b| b"ACGT".contains(&b))
}
fn key(t: &Target) -> AppResult<String> {
    let valid = match t {
        Target::Journal => true,
        Target::Gene {
            index,
            chr,
            gid,
            symbol,
            lo,
            hi,
        } => {
            genes::token(index)
                && genes::token(gid)
                && genes::token(symbol)
                && safe_name(chr)
                && *lo > 0
                && hi >= lo
                && *hi <= u32::MAX.into()
        }
        Target::Variant {
            chr,
            pos,
            reference,
            alt,
        } => safe_name(chr) && *pos > 0 && *pos <= u32::MAX.into() && dna(reference) && dna(alt) && reference != alt,
    };
    if !valid {
        return Err(invalid());
    }
    serde_json::to_string(t).map_err(AppError::internal)
}
#[derive(PartialEq, Eq)]
struct Binding {
    vcf: String,
    rid: String,
    fingerprint: String,
    consent: String,
}
fn binding(db: &Connection, id: &str) -> AppResult<Binding> {
    db.query_row(
        "SELECT vcf,reference_id,fingerprint,consent_at FROM personal_profiles WHERE id=? AND consent_at IS NOT NULL",
        [id],
        |r| {
            Ok(Binding {
                vcf: r.get(0)?,
                rid: r.get(1)?,
                fingerprint: r.get(2)?,
                consent: r.get(3)?,
            })
        },
    )
    .optional()
    .map_err(AppError::internal)?
    .ok_or_else(|| AppError::new(ErrorCode::Forbidden))
}
fn notes(db: &Connection, id: &str) -> AppResult<Value> {
    binding(db, id)?;
    let mut stmt = db
        .prepare(
            "SELECT target,body,favorite,updated FROM personal_notes
         WHERE profile=? ORDER BY favorite DESC,updated DESC,target",
        )
        .map_err(AppError::internal)?;
    let rows = stmt
        .query_map([id], |r| {
            Ok(json!({
                "target":serde_json::from_str::<Value>(&r.get::<_,String>(0)?).unwrap_or_default(),
                "body":r.get::<_,String>(1)?,
                "favorite":r.get::<_,bool>(2)?,
                "updated":r.get::<_,String>(3)?
            }))
        })
        .map_err(AppError::internal)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(AppError::internal)?;
    Ok(Value::Array(rows))
}

fn mutate(db: &Connection, q: Request) -> AppResult<Value> {
    use Request::*;
    let count = match q {
        List => {
            let mut stmt = db
                .prepare("SELECT id,alias,consent_at,created_at FROM personal_profiles ORDER BY created_at,id")
                .map_err(AppError::internal)?;
            let rows = stmt
                .query_map([], |r| {
                    Ok(json!({
                        "id":r.get::<_,String>(0)?,
                        "alias":r.get::<_,String>(1)?,
                        "active":r.get::<_,Option<String>>(2)?.is_some(),
                        "created":r.get::<_,String>(3)?
                    }))
                })
                .map_err(AppError::internal)?
                .collect::<Result<Vec<_>, _>>()
                .map_err(AppError::internal)?;
            return Ok(Value::Array(rows));
        }
        Rename { id, alias: a } => db.execute(
            "UPDATE OR IGNORE personal_profiles SET alias=? WHERE id=?",
            params![alias(&a)?, id],
        ),
        Consent { id, allow } => db.execute(
            "UPDATE personal_profiles SET consent_at=? WHERE id=?",
            params![allow.then(now), id],
        ),
        Delete { id } => db.execute("DELETE FROM personal_profiles WHERE id=?", [id]),
        Save {
            id,
            target,
            body,
            favorite,
        } => {
            binding(db, &id)?;
            if body.len() > 8000 || (!favorite && body.trim().is_empty()) {
                return Err(invalid());
            }
            let k = key(&target)?;
            let full: bool = db
                .query_row(
                    "SELECT count(*)>=500 FROM personal_notes WHERE profile=? AND target<>?",
                    params![id, k],
                    |r| r.get(0),
                )
                .map_err(AppError::internal)?;
            if full {
                return Err(AppError::invalid(
                    "每份档案最多保存 500 条笔记",
                    "Up to 500 notes per profile",
                ));
            }
            db.execute(
                "INSERT INTO personal_notes(profile,target,body,favorite,updated) VALUES (?,?,?,?,?)
                 ON CONFLICT(profile,target) DO UPDATE SET body=excluded.body,
                 favorite=excluded.favorite,updated=excluded.updated",
                params![id, k, body.trim(), favorite, now()],
            )
            .map_err(AppError::internal)?;
            return notes(db, &id);
        }
        Remove { id, target } => {
            binding(db, &id)?;
            db.execute(
                "DELETE FROM personal_notes WHERE profile=? AND target=?",
                params![id, key(&target)?],
            )
            .map_err(AppError::internal)?;
            return notes(db, &id);
        }
        _ => return Err(invalid()),
    }
    .map_err(AppError::internal)?;
    if count != 1 {
        return Err(conflict());
    }
    Ok(Value::Null)
}

/// Resolve optional sample fields only from standard FORMAT declarations.
/// In particular, never substitute a site-wide INFO/DP for the sample depth.
fn locus_format(header: &[u8]) -> String {
    let text = std::str::from_utf8(header).unwrap_or_default();
    let mut fmt = String::from("%POS\t%REF\t%ALT\t%FILTER\t%QUAL[\t%GT");
    for (id, number) in [("DP", "1"), ("GQ", "1"), ("AD", "R")] {
        let prefix = format!("##FORMAT=<ID={id},");
        let mut definitions = text.lines().filter(|line| line.starts_with(&prefix));
        let tag = format!("##FORMAT=<ID={id},Number={number},Type=Integer,");
        if definitions.next().is_some_and(|line| line.starts_with(&tag)) && definitions.next().is_none() {
            fmt.push_str("\t%");
            fmt.push_str(id);
        } else {
            fmt.push_str("\t.");
        }
    }
    fmt.push_str("]\n");
    fmt
}

fn sample_count(field: &str) -> Option<u32> {
    field.parse::<u32>().ok()
}

fn allele_depths(field: &str, alternatives: usize) -> Option<Vec<Option<u32>>> {
    let mut values = Vec::new();
    for part in field.split(',') {
        if values.len() > alternatives {
            return None;
        }
        values.push(if part == "." { None } else { Some(sample_count(part)?) });
    }
    (values.len() == alternatives + 1).then_some(values)
}

pub(super) struct Source {
    locus_format: String,
    pub(super) engine: PathBuf,
    pub(super) path: PathBuf,
    pub(super) fasta: PathBuf,
    pub(super) fingerprint: String,
    pub(super) sequences: Vec<genome_core::fasta::ContigDigest>,
    pub(super) assembly: Option<&'static str>,
}
async fn source(app: &App, id: &str, rid: &str) -> AppResult<(Source, HtsSnapshot)> {
    let r = references::get(app, rid).await?;
    if r.validation_status != ValidationStatus::Verified {
        return Err(mismatch());
    }
    let fasta = fasta_index(app, &r.fasta_path)?;
    let f = files::get(app, id).await?;
    if f.gvcf {
        return Err(AppError::invalid(
            "请使用单样本 VCF，暂不支持 gVCF",
            "Use single-sample VCF. gVCF is unsupported.",
        ));
    }
    if f.format != FileFormat::VcfGz || !f.bgzf {
        return Err(AppError::invalid("需要已建索引的 BGZF VCF", "Use an indexed BGZF VCF"));
    }
    let snapshot = HtsSnapshot::vcf(app, Path::new(&f.path), &fasta)?;
    let (engine, path, header) = vcf_source(app, id).await?;
    single_sample(&header)?;
    let h = VcfHeader::parse(&header)?;
    let mut seq = references::contigs(app, rid).await?;
    let assembly = genes::assembly(&seq);
    let mut refused = None;
    seq.retain(|r| {
        r.length > 0
            && safe_name(&r.name)
            && match h.check(&r.name, &r.md5, r.length) {
                Ok(()) => true,
                Err(e) => {
                    refused.get_or_insert(e);
                    false
                }
            }
    });
    if seq.is_empty() {
        return Err(refused.unwrap_or_else(mismatch));
    }
    let fingerprint = hex::encode(
        Sha256::new()
            .chain_update(&header)
            .chain_update(f.byte_size.to_le_bytes())
            .chain_update(f.mtime.unwrap_or_default())
            .finalize(),
    );
    if snapshot != HtsSnapshot::vcf(app, &path, &fasta)? {
        return Err(conflict());
    }
    Ok((
        Source {
            locus_format: locus_format(&header),
            engine,
            path,
            fasta,
            fingerprint,
            sequences: seq,
            assembly,
        },
        snapshot,
    ))
}

// A profile fingerprint is durable, but cannot detect a changed index or a
// same-size write within a coarse file timestamp during an active query.
async fn revalidate(app: &App, b: &Binding, before: &HtsSnapshot) -> AppResult<Source> {
    let (after, current) = source(app, &b.vcf, &b.rid).await?;
    if after.fingerprint != b.fingerprint || current != *before {
        return Err(conflict());
    }
    Ok(after)
}

pub async fn handle(app: &App, q: Request) -> AppResult<Value> {
    use Request::*;
    match q {
        Create {
            alias: a,
            vcf,
            reference_id,
            consent,
        } => {
            if !consent {
                return Err(AppError::new(ErrorCode::Forbidden));
            }
            alias(&a)?;
            let _guard = SLOTS.try_acquire().map_err(|_| AppError::new(ErrorCode::Conflict))?;
            let (src, _) = source(app, &vcf, &reference_id).await?;
            app.db
                .call(move |db| {
                    let id = new_id();
                    let n = db
                        .execute(
                            "INSERT OR IGNORE INTO personal_profiles
                     (id,alias,vcf,reference_id,fingerprint,consent_at,created_at)
                     SELECT ?1,?2,?3,?4,?5,?6,?6
                      WHERE EXISTS(SELECT 1 FROM files WHERE id=?3 AND canonical_path=?7)
                        AND EXISTS(SELECT 1 FROM reference_genomes WHERE id=?4 AND fasta_path=?8
                                   AND validation_status=?9)",
                            params![
                                id,
                                a.trim(),
                                vcf,
                                reference_id,
                                src.fingerprint,
                                now(),
                                src.path.to_string_lossy(),
                                src.fasta.to_string_lossy(),
                                ValidationStatus::Verified.as_str()
                            ],
                        )
                        .map_err(AppError::internal)?;
                    if n != 1 {
                        return Err(conflict());
                    }
                    Ok(json!({"id":id}))
                })
                .await
        }
        TraitReport {
            polygenic: true,
            extended: false,
            ..
        }
        | Traits {
            polygenic: true,
            predict: false,
            ..
        }
        | HeightPgs { consent: false, .. }
        | HeightPgs {
            research_only: false, ..
        }
        | TraitReport { consent: false, .. }
        | TraitReport { predict: false, .. }
        | Traits { consent: false, .. } => Err(AppError::new(ErrorCode::Forbidden)),
        HeightPgs { ref id, .. }
        | TraitReport { ref id, .. }
        | Traits { ref id, .. }
        | LocusInfo { ref id }
        | ReviewInfo { ref id }
        | ReviewFavorites { ref id, .. }
        | Open { ref id }
        | Browse { ref id, .. } => {
            let _guard = SLOTS.try_acquire().map_err(|_| AppError::new(ErrorCode::Conflict))?;
            let profile = id.clone();
            let b = app.db.call(move |db| binding(db, &profile)).await?;
            let (src, snapshot) = source(app, &b.vcf, &b.rid).await?;
            if src.fingerprint != b.fingerprint {
                return Err(conflict());
            }
            let profile = id.clone();
            if let ReviewFavorites { from, to, .. } = q {
                return review::handle(app, profile, b, src, snapshot, Some((from, to))).await;
            }
            if matches!(q, ReviewInfo { .. }) {
                return review::handle(app, profile, b, src, snapshot, None).await;
            }
            let long_query = !matches!(q, LocusInfo { .. } | Open { .. });
            let result = if let HeightPgs { ref model, .. } = q {
                let path = super::height_models::height_model_path(app, model)?;
                let report = super::traits::height_pgs::inspect(app, &src, model, path).await?;
                report
            } else if let Traits {
                ref topic,
                polygenic: true,
                ..
            } = q
            {
                let report = super::traits::inspect_polygenic(app, &src, topic).await?;
                report
            } else if let Traits { topic, predict, .. } = q {
                super::traits::inspect(app, &src, &topic, predict).await?
            } else if let TraitReport {
                extended, polygenic, ..
            } = q
            {
                let mut reports = Vec::new();
                let original = ["blood", "hair", "eyes", "texture", "earwax", "lactose"];
                let added = ["height", "skin", "alcohol"];
                for topic in original.into_iter().chain(added.into_iter().filter(|_| extended)) {
                    let report = if polygenic && matches!(topic, "height" | "skin") {
                        super::traits::inspect_polygenic(app, &src, topic).await?
                    } else {
                        super::traits::inspect(app, &src, topic, true).await?
                    };
                    reports.push(report);
                }
                Value::Array(reports)
            } else if let Browse { query, .. } = q {
                browse(app, src, query).await?
            } else {
                let sequences = src
                    .sequences
                    .iter()
                    .map(|s| {
                        json!({
                            "chr":s.name,"length":s.length,
                            "clinical":src.assembly.is_some_and(|a|dictionary::matches_primary(a,s))
                        })
                    })
                    .collect::<Vec<_>>();
                let id = profile.clone();
                if matches!(q, LocusInfo { .. }) {
                    let saved = app.db.call(move |db| review::coordinates(db, &id)).await?;
                    json!({"sequences":sequences,"assembly":src.assembly,"saved":saved})
                } else {
                    let notes = app.db.call(move |db| notes(db, &id)).await?;
                    json!({"sequences":sequences,"reference_id":b.rid,"assembly":src.assembly,"notes":notes})
                }
            };
            if long_query {
                revalidate(app, &b, &snapshot).await?;
            }
            app.db
                .call(move |db| {
                    if binding(db, &profile)? != b {
                        return Err(conflict());
                    }
                    Ok(result)
                })
                .await
        }
        _ => app.db.call(move |db| mutate(db, q)).await,
    }
}

async fn browse(app: &App, src: Source, q: Query) -> AppResult<Value> {
    let row = src.sequences.iter().find(|s| s.name == q.chr).ok_or_else(mismatch)?;
    if q.lo == 0
        || q.hi < q.lo
        || q.hi > row.length
        || q.hi - q.lo >= 2_000_000
        || q.page > 400
        || !matches!(q.kind.as_str(), "" | "SNV" | "MNV" | "INDEL")
        || !matches!(q.zygosity.as_str(), "" | "het" | "hom" | "hap")
        || !matches!(q.evidence.as_str(), "" | "found" | "absent" | "conflict")
        || q.min_qual.is_some_and(|n| !n.is_finite() || n < 0.)
        || (q.clinvar.is_none() && !q.evidence.is_empty())
    {
        return Err(invalid());
    }
    if q.clinvar.is_some() && !src.assembly.is_some_and(|a| dictionary::matches_primary(a, row)) {
        return Err(mismatch());
    }
    let region = format!("{}:{}-{}", q.chr, q.lo, q.hi);
    let end = (q.hi + 99).min(row.length);
    let raw = capture(
        app,
        app.tools()
            .await?
            .sam()
            .arg("faidx")
            .arg(src.fasta)
            .arg(format!("{}:{}-{end}", q.chr, q.lo)),
    )
    .await?;
    let seq = std::str::from_utf8(&raw)
        .map_err(|_| mismatch())?
        .lines()
        .skip(1)
        .collect::<String>()
        .to_ascii_uppercase();
    if seq.len() as u64 != end - q.lo + 1 {
        return Err(mismatch());
    }
    let data = capture(
        app,
        ToolCommand::new(src.engine)
            .args([
                "query",
                "--regions-overlap",
                "0",
                "-r",
                &region,
                "-f",
                if q.lo == q.hi {
                    &src.locus_format
                } else {
                    "%POS\t%REF\t%ALT\t%FILTER\t%QUAL[\t%GT]\n"
                },
            ])
            .arg(src.path),
    )
    .await?;
    let root = app.cfg.private_dir();
    tokio::task::spawn_blocking(move || {
        let db = q
            .clinvar
            .as_ref()
            .map(|sha| clinvar::batch::validate(&root, sha, src.assembly.unwrap_or_default()).map(|v| v.0))
            .transpose()?;
        filter(&q, &data, seq.as_bytes(), db.as_ref())
    })
    .await
    .map_err(AppError::internal)?
}
fn filter(q: &Query, data: &[u8], seq: &[u8], db: Option<&Connection>) -> AppResult<Value> {
    let (mut records, mut missing, mut unsupported, mut reference_only, mut carried, mut total) =
        (0, 0, 0, 0, 0, 0usize);
    let mut rows = vec![];
    for line in std::str::from_utf8(data).map_err(|_| invalid())?.lines() {
        records += 1;
        if records > 10000 {
            return Err(dense());
        }
        let fields = line.split('\t').collect::<Vec<_>>();
        let [pos, r, alts, status, quality, gt, extra @ ..] = fields.as_slice() else {
            return Err(invalid());
        };
        if !extra.is_empty() && (extra.len() != 3 || q.lo != q.hi) {
            return Err(invalid());
        }
        let pos = pos.parse::<u64>().map_err(|_| invalid())?;
        if !(q.lo..=q.hi).contains(&pos) {
            return Err(mismatch());
        }
        let off = (pos - q.lo) as usize;
        let alts = if *alts == "." {
            Vec::new()
        } else {
            alts.split(',').collect::<Vec<_>>()
        };
        if !dna(r) || alts.iter().any(|a| !dna(a) || a == r) || status.len() > 200 {
            unsupported += 1;
            continue;
        }
        if seq.get(off..off + r.len()) != Some(r.as_bytes()) {
            return Err(mismatch());
        }
        if gt.split(['|', '/']).count() > 2 {
            unsupported += 1;
            continue;
        }
        let Some(indices) = called(gt, alts.len())? else {
            missing += 1;
            continue;
        };
        if indices.is_empty() {
            reference_only += 1;
            continue;
        }
        let qual = if *quality == "." {
            None
        } else {
            Some(
                quality
                    .parse::<f64>()
                    .ok()
                    .filter(|n| n.is_finite() && *n >= 0.)
                    .ok_or_else(invalid)?,
            )
        };
        let zygosity = match gt.split_once(['|', '/']) {
            None => "hap",
            Some((a, b)) if a == b => "hom",
            _ => "het",
        };
        carried += indices.len();
        if q.pass && *status != "PASS"
            || q.min_qual.is_some_and(|v| qual.is_none_or(|n| n < v))
            || !q.zygosity.is_empty() && q.zygosity != zygosity
        {
            continue;
        }
        let depths = extra.get(2).and_then(|v| allele_depths(v, alts.len()));
        for i in indices {
            let alt = alts[i - 1];
            let kind = if alt.len() != r.len() {
                "INDEL"
            } else if r.len() == 1 {
                "SNV"
            } else {
                "MNV"
            };
            if !q.kind.is_empty() && q.kind != kind {
                continue;
            }
            let hits = db
                .map(|d| clinvar::evidence(d, &q.chr, pos.try_into().map_err(|_| invalid())?, r, alt))
                .transpose()?;
            let conflict = hits.as_ref().is_some_and(|a| a.iter().any(|h| h["conflict"] == true));
            let count = hits.as_ref().map(Vec::len);
            if q.evidence == "found" && count == Some(0)
                || q.evidence == "absent" && count != Some(0)
                || q.evidence == "conflict" && !conflict
            {
                continue;
            }
            if total >= q.page * PAGE && rows.len() < PAGE {
                let mut item = json!({
                    "pos":pos,"reference":r,"alt":alt,"kind":kind,"filter":status,"qual":qual,
                    "zygosity":zygosity,"gt":gt,"index":i,"count":count,"conflict":conflict,
                    "evidence":hits.unwrap_or_default().into_iter().take(3).collect::<Vec<_>>()
                });
                if let [dp, gq, _] = extra {
                    item["dp"] = json!(sample_count(dp));
                    item["gq"] = json!(sample_count(gq));
                    item["ref_depth"] = json!(depths.as_ref().and_then(|values| values[0]));
                    item["alt_depth"] = json!(depths.as_ref().and_then(|values| values[i]));
                }
                rows.push(item);
            }
            total += 1;
        }
    }
    Ok(
        json!({"records":records,"missing":missing,"unsupported":unsupported,"reference_only":reference_only,"carried":carried,"total":total,"rows":rows}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sample_fields_are_optional_and_allele_indexed() {
        let header = b"##INFO=<ID=DP,Number=1,Type=Integer,Description=\"site\">\n##FORMAT=<ID=AD,Number=R,Type=Integer,Description=\"depth\">\n##FORMAT=<ID=GQ,Number=1,Type=String,Description=\"not an integer\">\n";
        assert!(locus_format(header).ends_with("[\t%GT\t.\t.\t%AD]\n"));
        assert!(locus_format(b"##FORMAT=<ID=DP,Number=1,Type=Integer,Description=\"DP\">\n##FORMAT=<ID=GQ,Number=1,Type=Integer,Description=\"GQ\">\n").ends_with("[\t%GT\t%DP\t%GQ\t.]\n"));
        let q = Query {
            chr: "chr1".into(),
            lo: 1,
            hi: 1,
            page: 0,
            kind: "".into(),
            zygosity: "".into(),
            pass: false,
            min_qual: None,
            clinvar: None,
            evidence: "".into(),
        };
        let summary = filter(
            &q,
            b"1\tA\t.\tq10\t.\t0/0\n1\tA\t.\tPASS\t.\t./.\n1\tA\tC\tPASS\t.\t./1\n1\tA\tC,G\tPASS\t.\t0/1/2\n",
            b"A",
            None,
        )
        .unwrap();
        assert_eq!(summary["reference_only"], 1);
        assert_eq!(summary["missing"], 2);
        assert_eq!(summary["unsupported"], 1);
        assert_eq!(summary["total"], 0);
        assert!(filter(&q, b"1\tA\t.\tPASS\t.\t0/1\n", b"A", None).is_err());
        assert!(filter(&q, b"1\tC\t.\tPASS\t.\t0/0\n", b"A", None).is_err());
        let rows = |data: &[u8]| filter(&q, data, b"A", None).unwrap()["rows"].clone();
        let a = rows(b"1\tA\tC,G\tPASS\t99\t1|2\t18\t41\t0,11,7\n");
        assert_eq!(a[0]["dp"], 18);
        assert_eq!(a[0]["gq"], 41);
        assert_eq!(a[0]["ref_depth"], 0);
        assert_eq!(a[0]["alt_depth"], 11);
        assert_eq!(a[1]["alt_depth"], 7);
        let b = rows(b"1\tA\tC,G\tPASS\t99\t0/2\t.\t-3\t12,4\n");
        for field in ["dp", "gq", "ref_depth", "alt_depth"] {
            assert!(b[0].get(field).unwrap().is_null());
        }
        assert_eq!(allele_depths(".,8", 1), Some(vec![None, Some(8)]));
        assert!(allele_depths("12,1,4", 1).is_none());
        assert!(allele_depths("12,-1", 1).is_none());
        assert!(rows(b"1\tA\tC\tPASS\t.\t0/1\n")[0].get("dp").is_none());
    }

    #[test]
    fn alternate_filters_and_boundaries() {
        let mut q = Query {
            chr: "chr1".into(),
            lo: 1,
            hi: 6,
            page: 0,
            kind: "".into(),
            zygosity: "".into(),
            pass: true,
            min_qual: None,
            clinvar: None,
            evidence: "".into(),
        };
        let data=b"1\tA\tC,T\tPASS\t50\t1|2\n2\tC\tCT\tPASS\t.\t1/1\n3\tG\tT\tq10\t1\t1\n4\tA\tC\tPASS\t60\t./1\n5\tA\tC\tPASS\t70\t0/0\n6\tC\t<DEL>\tPASS\t60\t1/1\n";
        let result = |q: &Query| filter(q, data, b"ACGAAC", None).unwrap();
        let a = result(&q);
        assert_eq!(a["total"], 3);
        assert_eq!(a["carried"], 4);
        assert_eq!(a["missing"], 1);
        assert_eq!(a["unsupported"], 1);
        assert_eq!(a["rows"][1]["alt"], "T");
        q.min_qual = Some(0.);
        assert_eq!(result(&q)["total"], 2);
        q.pass = false;
        q.zygosity = "hap".into();
        assert_eq!(result(&q)["rows"][0]["pos"], 3);
        assert!(filter(&q, data, b"TCGAAC", None).is_err());
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch("CREATE TABLE evidence(chrom,pos,ref,alt,variation,classification,review,conflicts,condition); INSERT INTO evidence VALUES ('1',1,'A','T',42,'conflict',NULL,NULL,NULL);").unwrap();
        q.zygosity.clear();
        q.evidence = "conflict".into();
        assert_eq!(filter(&q, data, b"ACGAAC", Some(&db)).unwrap()["total"], 1);
        q.evidence.clear();
        q.page = 1;
        assert_eq!(
            filter(&q, &b"1\tA\tC\tPASS\t5\t1\n".repeat(51), b"A", None).unwrap()["rows"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
    }
    #[tokio::test]
    async fn profile_scoping_revocation_and_cascade() {
        genome_storage::Db::open_in_memory()
            .unwrap()
            .call(|db| {
                for id in ["a", "b"] {
                    db.execute(
                        "INSERT INTO personal_profiles VALUES (?1,?1,?1,'r','f','yes','today')",
                        [id],
                    )
                    .unwrap();
                    mutate(
                        db,
                        Request::Save {
                            id: id.into(),
                            target: Target::Journal,
                            body: id.into(),
                            favorite: false,
                        },
                    )?;
                }
                assert_eq!(notes(db, "a")?[0]["body"], "a");
                mutate(
                    db,
                    Request::Consent {
                        id: "a".into(),
                        allow: false,
                    },
                )?;
                assert!(notes(db, "a").is_err());
                assert!(mutate(
                    db,
                    Request::Remove {
                        id: "a".into(),
                        target: Target::Journal
                    }
                )
                .is_err());
                mutate(db, Request::Delete { id: "a".into() })?;
                assert_eq!(
                    db.query_row("SELECT count(*) FROM personal_notes", [], |r| r.get::<_, usize>(0))
                        .unwrap(),
                    1
                );
                assert_eq!(notes(db, "b")?[0]["body"], "b");
                Ok(())
            })
            .await
            .unwrap()
    }
}
