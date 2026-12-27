// SPDX-License-Identifier: AGPL-3.0-only
//! Bounded, read-only per-base depth. Never infer gaps from overview tiles.
use super::{
    checked_index, current, fasta_index, mismatch,
    window::{capture, safe_name, SLOTS},
    HtsSnapshot,
};
use crate::{files, references, App};
use genome_core::{
    fasta::ContigDigest, format::FileFormat, header::SamHeader, model::ValidationStatus, reference::match_contigs,
    AppError, AppResult, ErrorCode,
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use tokio::io::AsyncReadExt;

/// Pickers only need registration metadata. Never stat the whole NAS or
/// send unrelated files, absolute paths, command lines, SM or RG fields.
pub async fn options(app: &App) -> AppResult<Value> {
    let policy = app.policy.clone();
    app.db
        .call(move |db| {
            let collect = |sql: &str, alignment: bool| -> rusqlite::Result<Vec<Value>> {
                let mut stmt = db.prepare(sql)?;
                let mut rows = stmt.query([])?;
                let mut result = Vec::new();
                while let Some(row) = rows.next()? {
                    // Stored canonical paths are a shortlist, never authority
                    // to open a file. Resolve again on selection and analysis.
                    let path = row.get::<_, String>(0)?;
                    if policy.check_resolved(Path::new(&path)).is_err() {
                        continue;
                    }
                    let id = row.get::<_, String>(1)?;
                    let name = row.get::<_, String>(2)?;
                    let created = row.get::<_, String>(3)?;
                    result.push(if alignment {
                        json!({"id":id,"display_name":name,"created_at":created,
                            "byte_size":row.get::<_,u64>(4)?, "reference_id":row.get::<_,Option<String>>(5)?})
                    } else {
                        json!({"id":id,"name":name,"created_at":created})
                    });
                }
                Ok(result)
            };
            let db_error = |_| AppError::new(ErrorCode::Internal);
            let files = collect(
                "SELECT canonical_path,id,display_name,created_at,byte_size,reference_id
                 FROM files WHERE format IN ('bam','cram') ORDER BY created_at DESC,id",
                true,
            )
            .map_err(db_error)?;
            let references = collect(
                "SELECT fasta_path,id,name,created_at FROM reference_genomes
                 WHERE validation_status='verified' ORDER BY created_at DESC,id",
                false,
            )
            .map_err(db_error)?;
            Ok(json!({"files":files,"references":references}))
        })
        .await
}

// Sample tags describe the header only. Even a single label cannot
// establish which reads belong to one person, or identify untagged reads.
fn sample_scope(header: &SamHeader) -> &'static str {
    let mut first = None;
    let mut missing = false;
    for group in &header.read_groups {
        match group.sample.as_deref() {
            Some(name) if !name.trim().is_empty() && name != "." => {
                if first.is_some_and(|other| other != name) {
                    return "multiple";
                }
                first = Some(name);
            }
            _ => missing = true,
        }
    }
    if missing || first.is_none() {
        "unknown"
    } else {
        "single"
    }
}

fn private_error(mut err: AppError) -> AppError {
    err.detail = None;
    err
}

pub async fn contigs(app: &App, id: &str) -> AppResult<Value> {
    let id = id.to_owned();
    let policy = app.policy.clone();
    let file = app
        .db
        .call(move |db| {
            let file = genome_storage::files::get(db, &id)?.ok_or_else(AppError::not_found)?;
            policy.check_resolved(Path::new(&file.path))?;
            Ok(file)
        })
        .await
        .map_err(private_error)?;
    current(app, &file).map_err(private_error)?;
    let header = file.header.ok_or_else(mismatch)?;
    let scope = sample_scope(&header);
    let sequences = header
        .sequences
        .iter()
        .filter(|s| scope != "multiple" && s.length > 0 && safe_name(&s.name))
        .map(|s| json!({"name":s.name,"length":s.length}))
        .collect::<Vec<_>>();
    Ok(json!({"sample_scope":scope,"sequences":sequences}))
}

const MAX_REGION_BASES: usize = 20_000;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Region {
    pub reference_id: String,
    pub chrom: String,
    pub start: u64,
    pub end: u64,
    pub threshold: u32,
}

impl Region {
    fn validate(&self) -> AppResult<()> {
        if !safe_name(&self.chrom)
            || self.start == 0
            || self.end < self.start
            || self.end - self.start >= MAX_REGION_BASES as u64
            || self.end > u32::MAX as u64
            || !(1..=1000).contains(&self.threshold)
        {
            return Err(AppError::invalid(
                "请选择 1–20000 bp 的有效区间和 1–1000 的深度阈值",
                "Choose a valid 1–20,000 bp interval and a depth threshold of 1–1,000",
            ));
        }
        Ok(())
    }
}

// Check line geometry and file bounds in addition to names and lengths.
// CRLF, LF, and a final line with no terminator are all legitimate.
fn check_fai(text: &str, dict: &[ContigDigest], size: u64) -> AppResult<()> {
    let mut lines = text.lines();
    let mut prev = 0;
    for r in dict {
        let mut fields = lines.next().ok_or_else(mismatch)?.split('\t');
        if fields.next() != Some(r.name.as_str()) {
            return Err(mismatch());
        }
        let mut next = || fields.next().and_then(|v| v.parse::<u64>().ok()).ok_or_else(mismatch);
        let (length, offset, bases, width) = (next()?, next()?, next()?, next()?);
        if fields.next().is_some()
            || length != r.length
            || length == 0
            || offset <= prev
            || bases == 0
            || bases > length
            || (width == bases && length > bases)
            || !(bases..=bases.saturating_add(2)).contains(&width)
        {
            return Err(mismatch());
        }
        let last = (length - 1) / bases;
        prev = last
            .checked_mul(width)
            .and_then(|n| n.checked_add(offset))
            .and_then(|n| n.checked_add((length - 1) % bases))
            .filter(|n| *n < size)
            .ok_or_else(mismatch)?;
    }
    if lines.next().is_some() {
        return Err(mismatch());
    }
    Ok(())
}

fn remote_uri(u: &str) -> bool {
    let raw = u.trim().replace('\\', "/");
    if raw.starts_with("//") || raw.contains("##idx##") {
        return true;
    }
    // A drive letter in a local Windows path is not a URI scheme.
    raw.split_once(':').is_some_and(|(scheme, path)| {
        !(scheme.len() == 1 && scheme.as_bytes()[0].is_ascii_alphabetic() && path.starts_with('/'))
    })
}

// Shared preflight for depth and IGV. Both commands use an explicit local
// reference and index, and must recheck the same files before returning.
pub(super) struct Alignment {
    pub(super) input: PathBuf,
    pub(super) index: PathBuf,
    pub(super) fasta: PathBuf,
    pub(super) header: SamHeader,
    pub(super) dict: Vec<ContigDigest>,
    before: HtsSnapshot,
}
impl Alignment {
    pub(super) async fn open(app: &App, id: &str, reference_id: &str, chrom: &str, end: u64) -> AppResult<Self> {
        let file = files::get(app, id).await?;
        let input = current(app, &file)?;
        let header = file.header.as_ref().ok_or_else(mismatch)?;
        if !header.sequences.iter().any(|r| r.name == chrom && r.length >= end) {
            return Err(mismatch());
        }
        let index = checked_index(app, &input, file.format)?.ok_or_else(|| AppError::new(ErrorCode::IndexRequired))?;
        let reference = references::get(app, reference_id).await?;
        if reference.validation_status != ValidationStatus::Verified {
            return Err(mismatch());
        }
        let fasta = fasta_index(app, &reference.fasta_path)?;
        let fai = PathBuf::from(format!("{}.fai", fasta.display()));
        if fasta != Path::new(&reference.fasta_path) || reference.fai_path.as_deref().map(Path::new) != Some(&fai) {
            return Err(mismatch());
        }
        let before = HtsSnapshot::alignment(app, &input, &index, &fasta)?;
        const MAX_FAI: u64 = 8 << 20;
        if before.fai.size > MAX_FAI {
            return Err(mismatch());
        }
        let dict = references::contigs(app, reference_id).await?;
        // Unlike match_one, this does not persist a file/reference association.
        let report = match_contigs(&header.sequences, &dict);
        if !report.allows_cram_decode()
            || report
                .rows
                .iter()
                .any(|s| s.reference_name.as_ref() != Some(&s.name) || s.reference_length != Some(s.length))
        {
            return Err(mismatch());
        }
        let mut text = String::new();
        let n = tokio::fs::File::open(&fai)
            .await?
            .take(MAX_FAI + 1)
            .read_to_string(&mut text)
            .await
            .map_err(|_| mismatch())?;
        if n as u64 != before.fai.size {
            return Err(mismatch());
        }
        check_fai(&text, &dict, before.fasta.size)?;
        let tools = app.tools().await?;
        let actual = capture(app, tools.view_header(&input)).await?;
        let actual = std::str::from_utf8(&actual).map_err(|_| mismatch())?;
        let parsed = SamHeader::parse(actual);
        // SamHeader keeps the first tag. Reject ambiguous duplicate SM tags,
        // and never trust an old registration if its read groups changed.
        if parsed.sequences != header.sequences
            || parsed.read_groups != header.read_groups
            || actual
                .lines()
                .filter(|s| s.starts_with("@RG\t"))
                .any(|line| line.split('\t').filter(|tag| tag.starts_with("SM:")).nth(1).is_some())
        {
            return Err(AppError::new(ErrorCode::Conflict));
        }
        if file.format == FileFormat::Cram
            && actual
                .lines()
                .filter(|l| l.starts_with("@SQ\t"))
                .flat_map(|l| l.split('\t'))
                .filter_map(|s| s.strip_prefix("UR:"))
                .any(remote_uri)
        {
            return Err(AppError::new(ErrorCode::PathForbidden).with_messages(
                "本地区间查询不允许 CRAM 使用远程参考地址",
                "Local region queries do not allow remote reference URIs in CRAM",
            ));
        }
        Ok(Self {
            input,
            index,
            fasta,
            header: file.header.ok_or_else(mismatch)?,
            dict,
            before,
        })
    }

    pub(super) async fn recheck(&self, app: &App, id: &str, reference_id: &str) -> AppResult<()> {
        let file = files::get(app, id).await?;
        let reference = references::get(app, reference_id).await?;
        if current(app, &file)? != self.input
            || file.header.as_ref() != Some(&self.header)
            || reference.validation_status != ValidationStatus::Verified
            || reference.fasta_path != self.fasta.to_string_lossy()
            || checked_index(app, &self.input, file.format)?.as_ref() != Some(&self.index)
            || HtsSnapshot::alignment(app, &self.input, &self.index, &self.fasta)? != self.before
        {
            return Err(AppError::new(ErrorCode::Conflict));
        }
        Ok(())
    }
}

pub async fn inspect(app: &App, id: &str, q: Region) -> AppResult<Value> {
    inspect_region(app, id, q).await.map_err(private_error)
}

async fn inspect_region(app: &App, id: &str, q: Region) -> AppResult<Value> {
    q.validate()?;
    let _guard = SLOTS.try_acquire().map_err(|_| AppError::new(ErrorCode::Conflict))?;
    let source = Alignment::open(app, id, &q.reference_id, &q.chrom, q.end).await?;
    if sample_scope(&source.header) == "multiple" {
        return Err(AppError::new(ErrorCode::FormatUnsupported).with_messages(
            "文件标有多个样本，请选择单样本比对文件",
            "Multiple sample labels. Choose a single-sample alignment.",
        ));
    }
    let tools = app.tools().await?;
    // -aa emits unused positions, -X pins the checked index. Exclude supplementary
    // records as well as UNMAP, SECONDARY, QCFAIL, DUP. No -J or -s.
    let cmd = tools
        .sam()
        .args(["depth", "-aa", "-G", "0x800", "-X", "--reference"])
        .arg(&source.fasta)
        .arg("-r")
        .arg(format!("{}:{}-{}", q.chrom, q.start, q.end))
        .arg(&source.input)
        .arg(&source.index);
    let raw = capture(app, cmd).await?;
    let result = summarize(&q, &raw)?;
    source.recheck(app, id, &q.reference_id).await?;
    Ok(result)
}

fn summarize(q: &Region, raw: &[u8]) -> AppResult<Value> {
    // The parser must be safe independently of the HTTP handler and tool launch.
    q.validate()?;
    let failed = || {
        AppError::new(ErrorCode::EngineFailed).with_messages(
            "逐位点深度数据不完整，请检查文件和索引",
            "Incomplete per-base depth. Check the file and index.",
        )
    };
    let mut lines = std::str::from_utf8(raw).map_err(|_| failed())?.lines();
    // Grow only as verified rows arrive. No allocation size comes from a coordinate.
    let mut depths = Vec::new();
    for pos in q.start..=q.end {
        let mut cols = lines.next().ok_or_else(failed)?.split('\t');
        if cols.next() != Some(q.chrom.as_str()) || cols.next().and_then(|s| s.parse::<u64>().ok()) != Some(pos) {
            return Err(failed());
        }
        depths.push(cols.next().and_then(|s| s.parse::<u32>().ok()).ok_or_else(failed)?);
        if cols.next().is_some() {
            return Err(failed());
        }
    }
    if lines.next().is_some() {
        return Err(failed());
    }
    let mean = |items: &[u32]| items.iter().map(|&x| u64::from(x)).sum::<u64>() as f64 / items.len() as f64;
    let mut gaps = vec![];
    let mut low_bases = 0;
    let mut zero_bases = 0;
    let mut longest_gap = 0;
    let mut i = 0;
    while i < depths.len() {
        if depths[i] >= q.threshold {
            i += 1;
            continue;
        }
        let start = i;
        while i < depths.len() && depths[i] < q.threshold {
            i += 1;
        }
        let run = &depths[start..i];
        let zeros = run.iter().filter(|&&d| d == 0).count();
        zero_bases += zeros;
        low_bases += run.len();
        longest_gap = longest_gap.max(run.len());
        gaps.push(
            json!({"start":q.start+start as u64,"end":q.start+i as u64-1,"length":run.len(),
        "min_depth":run.iter().min(),"mean_depth":mean(run),"zero_bases":zeros}),
        );
    }
    Ok(
        json!({"chrom":q.chrom,"start":q.start,"end":q.end,"threshold":q.threshold,"length":depths.len(),
        "min_depth":depths.iter().min(),"max_depth":depths.iter().max(),"mean_depth":mean(&depths),
        "zero_bases":zero_bases,"low_bases":low_bases,"longest_gap":longest_gap,"gap_count":gaps.len(),
        "depths":depths,"gaps":gaps}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn scope_distinguishes_missing_and_repeated_labels() {
        for (tags, scope) in [
            ("", "unknown"),
            ("@RG\tID:1\tSM:a\n@RG\tID:2\tSM:a", "single"),
            ("@RG\tID:1\tSM:a\n@RG\tID:2", "unknown"),
            ("@RG\tID:1\tSM:.\n@RG\tID:2\tSM:", "unknown"),
            ("@RG\tID:1\tSM:a\n@RG\tID:2\n@RG\tID:3\tSM:b", "multiple"),
        ] {
            assert_eq!(sample_scope(&SamHeader::parse(tags)), scope);
        }
    }

    #[test]
    fn parser_rejects_invalid_spans_before_processing_depth_rows() {
        let mut q = Region {
            reference_id: String::new(),
            chrom: "chr1".into(),
            start: 1,
            end: 1,
            threshold: 1,
        };
        for (start, end) in [(0, 1), (5, 4), (1, 20_001), (1, u64::MAX), (u64::MAX, u64::MAX)] {
            q.start = start;
            q.end = end;
            assert_eq!(summarize(&q, b"invalid row").unwrap_err().code, ErrorCode::InvalidInput);
        }
        q.start = 1;
        q.end = 20_000;
        let raw = (1..=20_000).map(|i| format!("chr1\t{i}\t2\n")).collect::<String>();
        let answer = summarize(&q, raw.as_bytes()).unwrap();
        assert_eq!(answer["length"], 20_000);
        assert_eq!(answer["depths"].as_array().unwrap().len(), MAX_REGION_BASES);
        assert_eq!(answer["gap_count"], 0);
        q.start = u32::MAX.into();
        q.end = q.start;
        let edge = summarize(&q, b"chr1\t4294967295\t0\n").unwrap();
        assert_eq!(edge["gaps"][0]["end"], u32::MAX);
    }

    #[test]
    fn incomplete_depth_is_not_zero() {
        let q = Region {
            reference_id: String::new(),
            chrom: "chr1".into(),
            start: 3,
            end: 4,
            threshold: 1,
        };
        for raw in [
            "",
            "chr1\t3\t5\n",
            "chr1\t3\t5\nchr1\t3\t2\n",
            "chr1\t3\t5\nchr2\t4\t2\n",
            "chr1\t3\t5\nchr1\t4\t-1\n",
            "chr1\t3\t5\t1\nchr1\t4\t2\n",
            "chr1\t3\t5\nchr1\t4\t2\nchr1\t5\t0\n",
        ] {
            assert!(summarize(&q, raw.as_bytes()).is_err());
        }
        let a = summarize(&q, b"chr1\t3\t5\nchr1\t4\t1\n").unwrap();
        assert_eq!(a["gaps"], json!([]));
        assert_eq!(a["longest_gap"], 0);
    }

    #[test]
    fn index_geometry_and_newlines() {
        let contigs = [ContigDigest {
            name: "chr1".into(),
            length: 8,
            md5: String::new(),
        }];
        for valid in ["chr1\t8\t6\t4\t5\n", "chr1\t8\t7\t4\t6\r\n", "chr1\t8\t6\t8\t8"] {
            assert!(check_fai(valid, &contigs, 17).is_ok());
        }
        for invalid in [
            "chr2\t8\t6\t4\t5",
            "chr1\t7\t6\t4\t5",
            "chr1\t8\t6\t0\t5",
            "chr1\t8\t6\t4\t4",
            "chr1\t8\t8\t4\t6",
            "chr1\t8\t18446744073709551615\t4\t5",
            "chr1\t8\t6\t4\t5\nchr1\t8\t6\t4\t5",
        ] {
            assert!(check_fai(invalid, &contigs, 17).is_err());
        }
    }

    #[test]
    fn block_external_resolvers() {
        for path in [
            "https://invalid.example/ref.fa",
            "s3:object",
            "file://example/ref",
            "//host/fa",
            r"\\host\ref.fa",
            "x##idx##y",
        ] {
            assert!(remote_uri(path));
        }
        for path in ["/home/reference.fa", r"C:\tools\ref.fa"] {
            assert!(!remote_uri(path));
        }
    }
}
