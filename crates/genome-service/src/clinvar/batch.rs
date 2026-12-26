// SPDX-License-Identifier: AGPL-3.0-only
//! Site-level VCF annotations, one entry per ALT. Sample fields pass through
//! unchanged and are never included in query keys or task summaries.
use super::*;
use genome_core::model::JobState;
use std::io::{BufWriter, Write};

fn bad() -> AppError {
    AppError::invalid(
        "VCF 不完整、格式不支持或已有 GD_CV 注释",
        "Incomplete, unsupported or already GD_CV annotated VCF",
    )
}
fn mismatch() -> AppError {
    AppError::new(ErrorCode::ReferenceMismatch).with_messages(
        "VCF、所选坐标版本或数据库不一致，已停止注释",
        "VCF, selected assembly or database disagree. Annotation stopped.",
    )
}
pub(crate) fn validate(base: &Path, sha: &str, assembly: &str) -> AppResult<(Connection, Value)> {
    let db = open(base, sha)?;
    let meta = metadata(&db)?;
    if !matches!(assembly, "GRCh37" | "GRCh38")
        || meta["assembly"] != assembly
        || meta["sha256"] != sha
        || meta["source"] != "ClinVar"
    {
        return Err(mismatch());
    }
    Ok((db, meta))
}

pub(crate) fn check_build(value: &str, assembly: &str) -> AppResult<()> {
    let v = value.to_ascii_lowercase();
    let has = |keys: &[&str]| keys.iter().any(|k| v.contains(k));
    if has(&["chm13", "t2t", "grch36", "hg18", "grch39", "grcm", "mm10", "mm39"])
        || (assembly != "GRCh37" && has(&["grch37", "b37", "hs37", "hg19", "assembly19"]))
        || (assembly != "GRCh38" && has(&["grch38", "hg38", "assembly38"]))
    {
        return Err(mismatch());
    }
    Ok(())
}

fn header(line: &str, assembly: &str) -> AppResult<()> {
    if line.starts_with("##GenomeDockClinVar=") || line.starts_with("##INFO=<") && line.contains("ID=GD_CV") {
        return Err(bad());
    }
    if line.starts_with("##reference=") || line.starts_with("##assembly=") {
        check_build(line, assembly)?;
    }
    if let Some(contig) = line.strip_prefix("##contig=<") {
        let field = |key: &str| {
            contig
                .trim_end_matches('>')
                .split(',')
                .find_map(|s| s.trim().strip_prefix(key))
                .map(|v| v.trim_matches('"'))
        };
        if let Some(v) = field("assembly=") {
            check_build(v, assembly)?;
        }
        if let (Some(id), Some(len)) = (field("ID="), field("length=")) {
            if let Some(expected) = genome_core::dictionary::primary_length(assembly, id) {
                if len.parse::<u64>().ok() != Some(expected) {
                    return Err(mismatch());
                }
            }
        }
    }
    Ok(())
}

const INFO: [(&str, &str); 6] = [
    (
        "GD_CV_STATUS",
        "Exact allele lookup: MATCH, CONFLICT, NO_MATCH or UNSUPPORTED. No genotype interpretation",
    ),
    ("GD_CV_ID", "ClinVar Variation ID"),
    ("GD_CV_SIG", "ClinVar germline classification"),
    ("GD_CV_REV", "ClinVar germline review status"),
    ("GD_CV_CONF", "ClinVar conflicting classifications"),
    ("GD_CV_DN", "ClinVar condition names"),
];
fn encode(out: &mut String, field: &Value) {
    use std::fmt::Write;
    if let Some(n) = field.as_u64() {
        let _ = write!(out, "{n}");
        return;
    }
    for b in field.as_str().unwrap_or(".").bytes() {
        if b.is_ascii_alphanumeric() || b"_.-".contains(&b) {
            out.push(b as char)
        } else {
            let _ = write!(out, "%{b:02X}");
        }
    }
}

#[derive(Default, serde::Serialize)]
struct Counts {
    records: u64,
    alleles: u64,
    matched: u64,
    conflicts: u64,
    unmatched: u64,
    unsupported: u64,
}

fn annotate(
    db: &Connection,
    assembly: &str,
    source: &Path,
    out: &mut File,
    cancel: &CancellationToken,
    done: Arc<AtomicU64>,
) -> AppResult<Value> {
    let meta = metadata(db)?;
    let mut meter = Meter {
        file: File::open(source)?,
        hash: Sha256::new(),
        done,
    };
    let mut raw = BufReader::new(&mut meter);
    let head = raw.fill_buf()?;
    // A truncated BGZF can end at a valid gzip member boundary.
    if genome_core::format::is_bgzf(head) && !genome_core::format::has_bgzf_eof(source)? {
        return Err(AppError::invalid(
            "缺少 BGZF 结束标记，请确认源文件完整后重新导出",
            "Missing BGZF end marker. Check the source and re-export a complete file.",
        ));
    }
    let reader: Box<dyn Read> = if head.starts_with(&[31, 139]) {
        Box::new(flate2::read::MultiGzDecoder::new(raw))
    } else {
        Box::new(raw)
    };
    let mut input = BufReader::with_capacity(128 * 1024, reader);
    let mut out = BufWriter::with_capacity(128 * 1024, out);
    let mut columns = 0;
    let mut line = String::new();
    let mut counts = Counts::default();
    let mut first = true;
    let mut fields: [String; 6] = Default::default();
    loop {
        if cancel.is_cancelled() {
            return Err(AppError::new(ErrorCode::JobInterrupted));
        }
        line.clear();
        let n = input.by_ref().take(8 << 20).read_line(&mut line)?;
        if n == 0 {
            break;
        }
        if n >= 8 << 20 || !line.ends_with('\n') || line.contains('\0') {
            return Err(bad());
        }
        let row = line.trim_end_matches(['\r', '\n']);
        if !first && row.starts_with("##fileformat=") {
            return Err(bad());
        }
        if first {
            if !row.starts_with("##fileformat=VCFv4.") {
                return Err(bad());
            }
            first = false;
        }
        if columns == 0 {
            if row.starts_with("##") {
                header(row, assembly)?;
            } else {
                let h: Vec<_> = row.split('\t').collect();
                if !h.starts_with(&["#CHROM", "POS", "ID", "REF", "ALT", "QUAL", "FILTER", "INFO"])
                    || h.len() != 8 && (h.len() < 10 || h[8] != "FORMAT")
                {
                    return Err(bad());
                }
                columns = h.len();
                writeln!(
                    out,
                    "##GenomeDockClinVar=<Assembly={assembly},Date={},SHA256={},GenomeDock={},Mode=exact_ALT>",
                    meta["date"],
                    meta["sha256"],
                    genome_core::VERSION
                )?;
                for (key, desc) in INFO {
                    writeln!(out,"##INFO=<ID={key},Number=A,Type=String,Description=\"{desc}. Values per ALT, multiple records separated by & and percent-escaped.\">")?;
                }
            }
            writeln!(out, "{row}")?;
            continue;
        }
        if row.starts_with('#') || row.split('\t').count() != columns || row.split('\t').any(str::is_empty) {
            return Err(bad());
        }
        let mut it = row.splitn(9, '\t');
        let mut next = || it.next().filter(|s| !s.is_empty()).ok_or_else(bad);
        let chr = next()?;
        let pos = next()?.parse::<u32>().map_err(|_| bad())?;
        next()?;
        let reference = next()?;
        let alt = next()?;
        next()?;
        next()?;
        let info = next()?;
        if pos == 0
            || chr.len() > 128
            || info.split(';').any(|s| s.starts_with("GD_CV"))
            || alt.split(',').count() > 1024
        {
            return Err(bad());
        }
        let sequence = |s: &str| s.len() <= 10000 && s.bytes().all(|b| b"ACGTacgt".contains(&b));
        let valid_ref = sequence(reference);
        let ref_upper = reference.to_ascii_uppercase();
        counts.records += 1;
        for f in &mut fields {
            f.clear()
        }
        for (i, a) in alt.split(',').enumerate() {
            if a.is_empty() {
                return Err(bad());
            }
            if i != 0 {
                for f in &mut fields {
                    f.push(',')
                }
            }
            counts.alleles += 1;
            let supported = valid_ref && sequence(a) && !a.eq_ignore_ascii_case(reference);
            let hits = if supported {
                evidence(db, chr, pos, &ref_upper, &a.to_ascii_uppercase())?
            } else {
                vec![]
            };
            let status = if !supported {
                counts.unsupported += 1;
                "UNSUPPORTED"
            } else if hits.is_empty() {
                counts.unmatched += 1;
                "NO_MATCH"
            } else {
                counts.matched += 1;
                if hits.iter().any(|r| r["conflict"] == true) {
                    counts.conflicts += 1;
                    "CONFLICT"
                } else {
                    "MATCH"
                }
            };
            fields[0].push_str(status);
            for (field, key) in
                fields[1..]
                    .iter_mut()
                    .zip(["variation_id", "classification", "review", "conflicts", "condition"])
            {
                if hits.is_empty() {
                    field.push('.')
                }
                for (j, r) in hits.iter().enumerate() {
                    if j != 0 {
                        field.push('&')
                    }
                    encode(field, &r[key]);
                    if field.len() > 2 << 20 {
                        return Err(bad());
                    }
                }
            }
        }
        let rest = it.next();
        let prefix = row.len() - rest.map_or(0, |s| s.len() + 1) - info.len();
        out.write_all(&row.as_bytes()[..prefix])?;
        if info != "." {
            write!(out, "{info};")?;
        }
        for (i, ((name, _), values)) in INFO.iter().zip(&fields).enumerate() {
            if i > 0 {
                out.write_all(b";")?;
            }
            write!(out, "{name}={values}")?;
        }
        if let Some(samples) = rest {
            write!(out, "\t{samples}")?;
        }
        writeln!(out)?;
    }
    drop(input);
    if columns == 0 || counts.records == 0 {
        return Err(bad());
    }
    out.flush()?;
    Ok(
        json!({"counts":counts,"database":meta,"input_sha256":hex::encode(meter.hash.finalize()),"mode":"exact_alt","version":genome_core::VERSION}),
    )
}

pub(crate) async fn execute(ctx: &Ctx, input: PathBuf, output: PathBuf) -> FResult<Value> {
    let base = ctx.app.cfg.private_dir();
    let assembly = ctx.param_str("clinvar_assembly").ok_or_else(bad)?;
    let sha = ctx.param_str("clinvar_sha256").ok_or_else(bad)?;
    let total = input.metadata()?.len().max(1);
    let done = Arc::new(AtomicU64::new(0));
    let progress = done.clone();
    let token = ctx.cancel.clone();
    let dir = output.parent().ok_or_else(bad)?.to_owned();
    ctx.stage("ClinVar · VCF", ProgressKind::Exact, Some(0.)).await;
    let mut h = tokio::task::spawn_blocking(move || -> AppResult<_> {
        let (db, _) = validate(&base, &sha, &assembly)?;
        let before = input.metadata()?;
        let mut tmp = tempfile::Builder::new().suffix(".part").tempfile_in(dir)?;
        let result = annotate(&db, &assembly, &input, tmp.as_file_mut(), &token, progress)?;
        let after = input.metadata()?;
        if before.len() != after.len() || before.modified().ok() != after.modified().ok() {
            return Err(bad());
        }
        tmp.as_file().sync_all()?;
        Ok((tmp, result))
    });
    let result = loop {
        tokio::select! {
            res=&mut h=>break res.map_err(AppError::internal)?,
            _=tokio::time::sleep(std::time::Duration::from_secs(1))=>{
                let n=done.load(Ordering::Relaxed);
                ctx.update_exact_progress(Some((n as f64/total as f64).min(1.)),n).await;
            }
        }
    };
    ctx.check_cancel()?;
    let (tmp, mut result) = result?;
    ctx.set_state(JobState::Verifying, "verifying").await?;
    result["bytes"] = json!(tmp.as_file().metadata()?.len());
    ctx.check_cancel()?;
    tmp.persist_noclobber(&output).map_err(|e| AppError::from(e.error))?;
    if let Ok(f) = crate::files::register(&ctx.app, &output.to_string_lossy(), true).await {
        result["output_file_id"] = json!(f.id);
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn truncated_bgzf_at_member_boundary_is_not_a_complete_vcf() {
        let dir = tempfile::tempdir().unwrap();
        let input = dir.path().join("synthetic.vcf.gz");
        let mut out = tempfile::tempfile().unwrap();
        let text =
            b"##fileformat=VCFv4.2\n#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\n1\t1\t.\tA\t<DEL>\t.\tPASS\t.\n";
        let mut encoder = flate2::GzBuilder::new()
            .extra(vec![66, 67, 2, 0, 0, 0])
            .write(Vec::new(), flate2::Compression::fast());
        encoder.write_all(text).unwrap();
        let mut bgzf = encoder.finish().unwrap();
        let size = (bgzf.len() - 1) as u16;
        bgzf[16..18].copy_from_slice(&size.to_le_bytes());
        fs::write(&input, &bgzf).unwrap();
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch("CREATE TABLE meta(data TEXT); INSERT INTO meta VALUES ('{}');")
            .unwrap();
        let mut run = || {
            annotate(
                &db,
                "GRCh38",
                &input,
                &mut out,
                &CancellationToken::new(),
                Default::default(),
            )
        };
        assert!(run().is_err());
        bgzf.extend_from_slice(&genome_core::format::BGZF_EOF_BLOCK);
        fs::write(&input, &bgzf).unwrap();
        assert_eq!(run().unwrap()["counts"]["unsupported"], 1);
    }
}
