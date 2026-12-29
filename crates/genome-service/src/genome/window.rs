// SPDX-License-Identifier: AGPL-3.0-only
//! Bounded, local IGV snapshots without file paths, raw names or tags.
use super::*;
use base64::{engine::general_purpose::STANDARD, Engine};
use genome_tools::{bcftools, ToolCommand};
use std::{io::Write, time::Duration};
use tokio::sync::Semaphore;
pub(super) static SLOTS: Semaphore = Semaphore::const_new(2);

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Window {
    pub reference_id: String,
    pub chrom: String,
    pub start: u64,
    pub end: u64,
    pub gene_index: Option<String>,
    pub vcf_id: Option<String>,
}
fn invalid() -> AppError {
    AppError::invalid(
        "请选择有效的染色体及区间（1–20000 bp）",
        "Choose a valid region (1–20,000 bp)",
    )
}
pub(super) fn dense() -> AppError {
    AppError::invalid("区域过密，请缩小区间", "Dense region. Select a smaller interval.")
}
pub(super) async fn capture(app: &App, cmd: ToolCommand) -> AppResult<Vec<u8>> {
    let failed = || {
        AppError::new(ErrorCode::EngineFailed)
            .with_messages("无法读取区间，请核对索引和参考", "Check the local reference and index")
    };
    let out = tokio::time::timeout(
        Duration::from_secs(25),
        genome_tools::run(vec![cmd], app.shutdown.child_token(), vec![], |_| {}),
    )
    .await
    .map_err(|_| failed())?
    .map_err(|_| failed())?;
    if !out.success() {
        return Err(failed());
    }
    if out.stdout.len() > 8 << 20 {
        return Err(dense());
    }
    Ok(out.stdout)
}
pub(super) fn safe_name(s: &str) -> bool {
    s.len() <= 100
        && s.as_bytes().first().is_some_and(u8::is_ascii_alphanumeric)
        && s.bytes().all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b))
        && !s.eq_ignore_ascii_case("all")
}
fn write_reads(out: &mut impl Write, raw: &[u8], chrom: &str, length: u64) -> AppResult<usize> {
    writeln!(out, "@HD\tVN:1.6\tSO:coordinate\n@SQ\tSN:{chrom}\tLN:{length}")?;
    let mut count = 0;
    for line in std::str::from_utf8(raw).map_err(|_| invalid())?.lines() {
        let cols: Vec<_> = line.split('\t').take(11).collect();
        count += 1;
        if count > 5000 {
            return Err(dense());
        }
        if cols.len() != 11
            || cols[2] != chrom
            || !cols[5].bytes().all(|b| b.is_ascii_digit() || b"MIDNSHP=X".contains(&b))
            || !cols[9].bytes().all(|b| b.is_ascii_alphabetic() || b"=*".contains(&b))
            || cols[9].len() > 10000
        {
            return Err(invalid());
        }
        let flag = cols[1].parse::<u16>().map_err(|_| invalid())? & 16;
        let pos = cols[3].parse::<u64>().map_err(|_| invalid())?;
        let mapq = cols[4].parse::<u8>().map_err(|_| invalid())?;
        writeln!(
            out,
            "r{count}\t{flag}\t{chrom}\t{pos}\t{mapq}\t{}\t*\t0\t0\t{}\t{}",
            cols[5], cols[9], cols[10]
        )?;
    }
    Ok(count)
}

pub(super) async fn vcf_source(app: &App, id: &str) -> AppResult<(PathBuf, PathBuf, Vec<u8>)> {
    let v = files::get(app, id).await?;
    local_hts_path(Path::new(&v.path))?;
    let p = app.policy.check_existing(Path::new(&v.path))?;
    let metadata = p.metadata()?;
    if p != Path::new(&v.path)
        || !metadata.is_file()
        || metadata.len() == 0
        || files::mtime(&metadata) != v.mtime
        || metadata.len() != v.byte_size
    {
        return Err(mismatch());
    }
    if v.format != FileFormat::VcfGz || !v.bgzf || checked_index(app, &p, v.format)?.is_none() {
        return Err(AppError::invalid("需要已建索引的 BGZF VCF", "Use an indexed BGZF VCF"));
    }
    let engine = crate::vcf::engine(app).await?;
    let header = capture(app, bcftools::view_header(&engine, &p)).await?;
    Ok((engine, p, header))
}
// Still refused, but most callers never write MD5s to VCF headers. Say so
// instead of claiming that the reference is a different one.
fn unverifiable() -> AppError {
    AppError::new(ErrorCode::ReferenceMismatch).with_messages(
        "VCF 文件头缺少序列 MD5 或长度，无法确认参考版本。若染色体名称与参考一致，且 REF、ALT 都是明确的碱基，可先在「VCF 工作台」用同一参考运行「变异归一化」，再选用生成的副本。否则请向提供方索取文件头带 MD5 的 VCF",
        "The VCF header lacks sequence MD5s or lengths, so its reference cannot be confirmed. If contig names match the reference and all REF and ALT alleles are plain bases, run Normalize variants in the VCF workbench with the same reference, then use the new copy. Otherwise ask the provider for a VCF with MD5s in its header",
    )
}
// Parse once for the chromosome map, even for very large dictionaries.
pub(super) struct VcfHeader<'a> {
    contigs: std::collections::HashMap<&'a str, Option<&'a str>>,
    compatible: [bool; 2],
}
impl<'a> VcfHeader<'a> {
    pub(super) fn parse(header: &'a [u8]) -> AppResult<Self> {
        let mut compatible = [true; 2];
        let mut contigs = std::collections::HashMap::new();
        for l in std::str::from_utf8(header).map_err(|_| mismatch())?.lines() {
            let label = if l.starts_with("##reference=") || l.starts_with("##assembly=") {
                Some(l)
            } else if let Some(contig) = l.strip_prefix("##contig=<") {
                let id = crate::transform::field(contig, "ID").ok_or_else(mismatch)?;
                contigs.entry(id).and_modify(|v| *v = None).or_insert(Some(contig));
                crate::transform::field(contig, "assembly")
            } else {
                None
            };
            if let Some(label) = label {
                for (i, a) in ["GRCh37", "GRCh38"].into_iter().enumerate() {
                    compatible[i] &= crate::clinvar::batch::check_build(label, a).is_ok()
                }
            }
        }
        Ok(Self { contigs, compatible })
    }
    pub(super) fn check(&self, chr: &str, md5: &str, length: u64) -> AppResult<()> {
        let digest = genome_core::fasta::ContigDigest {
            name: chr.into(),
            length,
            md5: md5.into(),
        };
        if let Some(a) = genome_core::dictionary::primary_assembly(&digest) {
            if !self.compatible[usize::from(a == "GRCh38")] {
                return Err(mismatch());
            }
        }
        if self.contigs.is_empty() {
            return Err(unverifiable());
        }
        let line = self.contigs.get(chr).copied().flatten().ok_or_else(mismatch)?;
        let size = crate::transform::field(line, "length");
        let digests: Vec<_> = ["md5", "M5"]
            .into_iter()
            .filter_map(|key| crate::transform::field(line, key))
            .collect();
        if size.is_some_and(|v| v.parse().ok() != Some(length)) || !digests.iter().all(|s| s.eq_ignore_ascii_case(md5))
        {
            return Err(mismatch());
        }
        if size.is_none() || digests.is_empty() {
            return Err(unverifiable());
        }
        Ok(())
    }
}
#[test]
fn contradictory_dictionary_is_rejected() {
    let line = "##contig=<ID=chr1,length=42,md5=abc>";
    for text in [format!("{line}\n{line}"), line.replace('>', ",M5=other>")] {
        assert!(VcfHeader::parse(text.as_bytes())
            .unwrap()
            .check("chr1", "abc", 42)
            .is_err())
    }
}
#[test]
fn a_missing_digest_is_refused_with_a_way_forward() {
    let message = |line: &str| {
        VcfHeader::parse(line.as_bytes())
            .unwrap()
            .check("chr1", "abc", 42)
            .unwrap_err()
            .message_en
    };
    assert!(message("##contig=<ID=chr1,length=42>").contains("Normalize variants"));
    // A wrong length or digest is a real conflict. Normalizing cannot fix it.
    assert_eq!(message("##contig=<ID=chr1,length=41>"), mismatch().message_en);
    assert_eq!(message("##contig=<ID=chr1,length=42,md5=abd>"), mismatch().message_en);
    assert_eq!(message("##contig=<ID=chr1,md5=abd>"), mismatch().message_en);
    assert_eq!(message("##contig=<ID=1,length=42>"), mismatch().message_en);
    assert!(message("##contig=<ID=chr1,md5=abc>").contains("Normalize variants"));
    assert!(message("##source=caller").contains("Normalize variants"));
}
async fn variants(
    app: &App,
    id: &str,
    region: &str,
    req: &Window,
    md5: &str,
    length: u64,
    seq: &str,
) -> AppResult<Value> {
    let (_, _, header) = vcf_source(app, id).await?;
    VcfHeader::parse(&header)?.check(&req.chrom, md5, length)?;
    let options = bcftools::VcfOptions {
        region: region.into(),
        ..Default::default()
    };
    let result = crate::vcf::query(app, id, crate::vcf::QueryRequest { options, limit: 200 })
        .await
        .map_err(|_| mismatch())?;
    if !result.indexed || result.has_more {
        return Err(dense());
    }
    let mut rows = vec![];
    let mut omitted = 0;
    for v in result.rows {
        if v.chromosome != req.chrom
            || v.position < req.start
            || v.position > req.end
            || v.reference.is_empty()
            || v.alternate.is_empty()
            || v.reference.len() > 100
            || v.alternate.len() > 100
            || !v.alternate.bytes().all(|b| b"ACGTN,".contains(&b))
            || !v.reference.bytes().all(|b| b"ACGTN".contains(&b))
            || v.position + v.reference.len() as u64 > req.end + 1
        {
            omitted += 1;
            continue;
        }
        let offset = (v.position - req.start) as usize;
        if seq.get(offset..offset + v.reference.len()) != Some(v.reference.as_str()) {
            return Err(mismatch());
        }
        rows.push(json!({"chr":req.chrom,"start":v.position-1,"end":v.position-1+v.reference.len() as u64,"name":format!("{}→{}",v.reference,v.alternate)}));
    }
    Ok(json!({"features":rows,"omitted":omitted}))
}

// Send the redacted snapshot directly to the encoder. No path containing
// read bases needs cleanup if the app exits while the child is running.
async fn encode_bam(app: &App, sam: &[u8]) -> AppResult<Vec<u8>> {
    use genome_tools::runner::{hide_console, ProcessTreeGuard};
    use std::process::Stdio;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let failed = || AppError::new(ErrorCode::EngineFailed);
    let template = app.tools().await?.sam();
    let mut command = tokio::process::Command::new(template.program);
    command
        .args(["view", "--no-PG", "-b", "-"])
        .envs(template.envs)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    #[cfg(unix)]
    command.process_group(0);
    hide_console(&mut command);
    let guard = ProcessTreeGuard::new();
    let mut child = command.spawn().map_err(|_| failed())?;
    if let Some(pid) = child.id() {
        guard.assign(pid);
    }
    let mut stdin = child.stdin.take().ok_or_else(failed)?;
    let mut stdout = child.stdout.take().ok_or_else(failed)?.take((8 << 20) + 1);
    let mut bam = Vec::new();
    let encode = async {
        let write = async move { stdin.write_all(sam).await };
        tokio::try_join!(write, stdout.read_to_end(&mut bam)).map_err(|_| failed())?;
        if bam.len() > 8 << 20 {
            return Err(dense());
        }
        if !child.wait().await.map_err(|_| failed())?.success() || bam.is_empty() {
            return Err(failed());
        }
        Ok(bam)
    };
    tokio::select! {
        _=app.shutdown.cancelled()=>Err(failed()),
        output=tokio::time::timeout(Duration::from_secs(25),encode)=>output.map_err(|_|failed())?,
    }
}

pub async fn window(app: &App, id: &str, req: Window) -> AppResult<Value> {
    let _slot = SLOTS.try_acquire().map_err(|_| AppError::new(ErrorCode::Conflict))?;
    if !safe_name(&req.chrom)
        || req.start == 0
        || req.end < req.start
        || req.end - req.start >= 20000
        || req.end > u32::MAX as u64
    {
        return Err(invalid());
    }
    let source = coverage::Alignment::open(app, id, &req.reference_id, &req.chrom, req.end).await?;
    let row = source
        .header
        .sequences
        .iter()
        .find(|r| r.name == req.chrom)
        .ok_or_else(invalid)?;
    let md5 = row.md5.as_deref().ok_or_else(mismatch)?;
    let vcf = if let Some(id) = &req.vcf_id {
        let file = files::get(app, id).await?;
        Some(HtsSnapshot::vcf(app, Path::new(&file.path), &source.fasta)?)
    } else {
        None
    };
    let tools = app.tools().await?;
    let region = format!("{}:{}-{}", req.chrom, req.start, req.end);
    let raw = capture(app, tools.sam().arg("faidx").arg(&source.fasta).arg(&region)).await?;
    let seq = std::str::from_utf8(&raw)
        .map_err(|_| mismatch())?
        .lines()
        .skip(1)
        .collect::<String>()
        .to_ascii_uppercase();
    if seq.len() as u64 != req.end - req.start + 1 || !seq.bytes().all(|b| b.is_ascii_uppercase()) {
        return Err(mismatch());
    }
    let dict = &source.dict;
    let assembly = crate::genes::assembly(dict).filter(|a| {
        dict.iter()
            .any(|r| r.name == req.chrom && genome_core::dictionary::matches_primary(a, r))
    });
    let genes = if let Some(id) = &req.gene_index {
        crate::genes::track(
            app,
            id.clone(),
            req.reference_id.clone(),
            req.chrom.clone(),
            req.start,
            req.end,
        )
        .await?
    } else {
        Value::Null
    };
    let track = if let Some(v) = &req.vcf_id {
        variants(app, v, &region, &req, md5, row.length, &seq).await?
    } else {
        Value::Null
    };
    let cmd = tools
        .sam()
        .args(["view", "--no-PG", "-F", "0xF04", "-X", "-T"])
        .arg(&source.fasta)
        .arg(&source.input)
        .arg(&source.index)
        .arg(&region);
    let raw = capture(app, cmd).await?;
    let mut sam = Vec::new();
    let count = write_reads(&mut sam, &raw, &req.chrom, row.length)?;
    let bam = encode_bam(app, &sam).await?;
    if let (Some(before), Some(v)) = (vcf, &req.vcf_id) {
        let file = files::get(app, v).await?;
        if HtsSnapshot::vcf(app, Path::new(&file.path), &source.fasta)? != before {
            return Err(AppError::new(ErrorCode::Conflict));
        }
    }
    source.recheck(app, id, &req.reference_id).await?;
    let reference = format!(">{region} @len={}\n{seq}\n", row.length);
    Ok(
        json!({"locus":region,"reads":count,"bam":STANDARD.encode(bam),"fasta":STANDARD.encode(reference),"variants":track,"assembly":assembly,"genes":genes}),
    )
}

#[test]
fn strip_names_and_tags() {
    let mut out = vec![];
    write_reads(
        &mut out,
        b"secret\t83\tchr1\t12\t60\t3M\t*\t0\t0\tACC\tIII\tRG:Z:private\n",
        "chr1",
        100,
    )
    .unwrap();
    let data = String::from_utf8(out).unwrap();
    assert!(data.contains("r1\t16\tchr1") && !data.contains("secret") && !data.contains("private"));
    for name in ["..", "-f", "chrX:1", "file/chr1", "all", "chr1,chr2", "<script>"] {
        assert!(!safe_name(name))
    }
}
