// SPDX-License-Identifier: AGPL-3.0-only
//! Local VCF transformations. Each external process sees only fixed-named
//! snapshots in a private staging directory, never paths supplied as options.
pub(crate) mod reads;
pub(crate) mod realign;
use crate::{
    jobs::{self, CreateJobRequest, Ctx, FResult, Fail},
    references, App,
};
use genome_core::{
    fasta::{digest_fasta, ContigDigest},
    format,
    model::{JobKind, JobState, ProgressKind, ValidationStatus},
    AppError, AppResult, ErrorCode,
};
use genome_tools::{
    bcftools,
    engine::{self, EngineInfo, EngineSource},
    manifest, ToolCommand,
};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, HashSet},
    fs::{self, File},
    io::{BufRead, BufReader, BufWriter, Read, Write},
    path::{Path, PathBuf},
};
use tokio_util::sync::CancellationToken;

fn invalid() -> AppError {
    AppError::invalid(
        "请使用完整的序列型 VCF。请先移除旧注释，符号变异、断点和 gVCF 暂不支持",
        "Expected a complete sequence VCF without stale annotations, symbolic variants, breakends or gVCF blocks",
    )
}
fn mismatch() -> AppError {
    AppError::new(ErrorCode::ReferenceMismatch).with_messages(
        "请核对源和目标 FASTA、VCF 的染色体名称与 REF、chain 方向及长度",
        "Check FASTA versions, VCF contig names and REF, chain direction and lengths",
    )
}
fn missing() -> AppError {
    AppError::new(ErrorCode::EngineNotFound).with_messages(
        "请在工具箱安装 Picard 3.5.0 和 Java 17 或更高版本",
        "Install Picard 3.5.0 and Java 17+ in the toolbox",
    )
}
fn failed() -> AppError {
    AppError::new(ErrorCode::EngineFailed).with_messages(
        "输出校验失败，未发布任何文件",
        "Output verification failed. No files were published.",
    )
}

pub(crate) fn picard_info(base: &Path, pkg: &manifest::ToolPackage) -> Option<EngineInfo> {
    let path = engine::managed_active_dir(base, "picard")?.join("picard.jar");
    if !path.is_file() || path.is_symlink() {
        return None;
    }
    // Do not run a JAR for discovery. Check pinned bytes before every execution.
    Some(EngineInfo {
        name: "picard".into(),
        path,
        source: EngineSource::Managed,
        version: Some(pkg.version.clone()),
        ok: true,
        detail: None,
        error: None,
    })
}
async fn runtime(app: &App) -> AppResult<(PathBuf, PathBuf, u64)> {
    let pkg = manifest::find_package("picard").ok_or_else(missing)?;
    let jar = picard_info(&app.cfg.managed_engines_dir(), &pkg).ok_or_else(missing)?;
    let b = app.backends.read().await;
    let j = b.jvm.as_ref().filter(|j| j.ok).ok_or_else(missing)?;
    if j.version
        .as_deref()
        .and_then(|v| v.split('.').next()?.parse::<u32>().ok())
        .unwrap_or(0)
        < 17
    {
        return Err(missing());
    }
    Ok((j.path.clone(), jar.path, b.recommended_jvm_heap_mb))
}

async fn reference(app: &App, id: &str) -> AppResult<PathBuf> {
    let r = references::get(app, id).await?;
    if r.validation_status != ValidationStatus::Verified {
        return Err(mismatch());
    }
    app.policy.check_existing(Path::new(&r.fasta_path))
}

fn destinations(app: &App, out: &Path, lift: bool) -> AppResult<(PathBuf, PathBuf, Option<PathBuf>)> {
    let p = app.policy.check_new_file(out)?;
    let stem = p
        .to_str()
        .and_then(|s| s.strip_suffix(".vcf.gz"))
        .ok_or_else(|| AppError::invalid("请使用 .vcf.gz 后缀", "Expected .vcf.gz suffix"))?;
    let index = app.policy.check_new_file(Path::new(&format!("{stem}.vcf.gz.csi")))?;
    let reject = if lift {
        Some(app.policy.check_new_file(Path::new(&format!("{stem}.rejected.vcf")))?)
    } else {
        None
    };
    for path in [&p, &index].into_iter().chain(reject.iter()) {
        if path.try_exists()? || path.is_symlink() {
            return Err(AppError::new(ErrorCode::OutputExists));
        }
    }
    // A stray tabix index would silently override some consumers' index selection.
    let tbi = PathBuf::from(format!("{stem}.vcf.gz.tbi"));
    if tbi.try_exists()? || tbi.is_symlink() {
        return Err(AppError::new(ErrorCode::OutputExists));
    }
    Ok((p, index, reject))
}
pub(crate) async fn prepare(app: &App, req: &CreateJobRequest, out: &Path, params: &mut Value) -> AppResult<()> {
    crate::vcf::engine(app).await?;
    app.tools().await?;
    let lift = req.kind == JobKind::VcfLiftover;
    destinations(app, out, lift)?;
    let src = req.reference_id.as_deref().ok_or_else(mismatch)?;
    let path = reference(app, src).await?;
    let mut size = path.metadata()?.len().saturating_add(16 << 20);
    params["reference_id"] = json!(src);
    params["create_index"] = json!(true);
    if lift {
        if req.split_alt || req.atomize {
            return Err(invalid());
        }
        let target = req.target_reference_id.as_deref().ok_or_else(mismatch)?;
        let dest = reference(app, target).await?;
        if dest == path {
            return Err(mismatch());
        }
        let chain = match (&req.chain_id, &req.chain_path) {
            (Some(id), None) => {
                params["chain_id"] = json!(id);
                crate::chains::lookup(id)?.cached(app)?
            }
            (None, Some(path)) => {
                let local = app.policy.check_existing(Path::new(path))?;
                params["chain_path"] = json!(local);
                local
            }
            _ => return Err(mismatch()),
        };
        let name = chain.to_string_lossy().to_ascii_lowercase();
        if !chain.is_file() || !(name.ends_with(".chain") || name.ends_with(".chain.gz")) {
            return Err(mismatch());
        }
        runtime(app).await?;
        size = size
            .saturating_add(128 << 20)
            .saturating_add(dest.metadata()?.len())
            .saturating_add(chain.metadata()?.len());
        params["target_reference_id"] = json!(target);
    } else {
        if req.target_reference_id.is_some() || req.chain_path.is_some() || req.chain_id.is_some() {
            return Err(invalid());
        }
        params["split_alt"] = json!(req.split_alt);
        params["atomize"] = json!(req.atomize);
    }
    params["staging_bytes"] = json!(size);
    Ok(())
}

fn check(cancel: &CancellationToken) -> AppResult<()> {
    if cancel.is_cancelled() {
        Err(AppError::new(ErrorCode::JobInterrupted))
    } else {
        Ok(())
    }
}
fn snapshot(src: &Path, dst: &Path, cancel: &CancellationToken) -> AppResult<String> {
    let mut f = File::open(src)?;
    let before = f.metadata()?;
    if !before.is_file() {
        return Err(invalid());
    }
    let mut out = File::create_new(dst)?;
    let mut hash = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        check(cancel)?;
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hash.update(&buf[..n]);
        out.write_all(&buf[..n])?;
    }
    let after = f.metadata()?;
    if before.len() != out.metadata()?.len()
        || before.len() != after.len()
        || before.modified().ok() != after.modified().ok()
    {
        return Err(invalid());
    }
    Ok(hex::encode(hash.finalize()))
}
type Map = HashMap<String, ContigDigest>;
#[derive(Clone)]
struct Reference {
    path: PathBuf,
    rows: Map,
    sha: String,
    build: Option<&'static str>,
}
async fn stage_ref(ctx: &Ctx, dir: &Path, which: &str) -> FResult<Reference> {
    let id = ctx.param_str(which).ok_or_else(mismatch)?;
    let src = reference(&ctx.app, &id).await?;
    let expected = references::contigs(&ctx.app, &id).await?;
    let path = dir.join(format!("{which}.fa"));
    let token = ctx.cancel.clone();
    ctx.stage("FASTA · M5", ProgressKind::Unsupported, None).await;
    let r = tokio::task::spawn_blocking(move || -> AppResult<_> {
        let sha = snapshot(&src, &path, &token)?;
        let actual = digest_fasta(BufReader::new(File::open(&path)?), |_| !token.is_cancelled())?;
        if actual.is_empty() || actual != expected {
            return Err(mismatch());
        }
        let mut dict = BufWriter::new(File::create_new(path.with_extension("dict"))?);
        writeln!(dict, "@HD\tVN:1.6\tSO:unsorted")?;
        let mut rows = Map::new();
        let mut build = None;
        for r in actual {
            if r.name.is_empty() || r.name.bytes().any(|b| !b.is_ascii_graphic() || b",<>\"".contains(&b)) {
                return Err(mismatch());
            }
            writeln!(dict, "@SQ\tSN:{}\tLN:{}\tM5:{}", r.name, r.length, r.md5)?;
            if let Some(assembly) = genome_core::dictionary::primary_assembly(&r) {
                if build.is_some_and(|b| b != assembly) {
                    return Err(mismatch());
                }
                build = Some(assembly);
            }
            if rows.insert(r.name.clone(), r).is_some() {
                return Err(mismatch());
            }
        }
        dict.flush()?;
        Ok(Reference { path, rows, sha, build })
    })
    .await
    .map_err(AppError::internal)?;
    ctx.check_cancel()?;
    let r = r?;
    ctx.run_tools(
        vec![ctx.app.tools().await?.faidx(&r.path)],
        "FASTA · faidx",
        None,
        vec![],
    )
    .await?;
    Ok(r)
}
fn reader(p: &Path) -> AppResult<BufReader<Box<dyn Read>>> {
    let mut raw = BufReader::new(File::open(p)?);
    let head = raw.fill_buf()?;
    if format::is_bgzf(head) && !format::has_bgzf_eof(p)? {
        return Err(invalid());
    }
    let r: Box<dyn Read> = if head.starts_with(&[31, 139]) {
        Box::new(flate2::read::MultiGzDecoder::new(raw))
    } else {
        Box::new(raw)
    };
    Ok(BufReader::with_capacity(128 << 10, r))
}
fn line(r: &mut impl BufRead, buf: &mut String) -> AppResult<bool> {
    buf.clear();
    let n = r.take(8 << 20).read_line(buf)?;
    if n == 0 {
        return Ok(false);
    }
    if n >= 8 << 20 || !buf.ends_with('\n') || buf.contains('\0') {
        return Err(invalid());
    }
    Ok(true)
}

pub(crate) fn field<'a>(header: &'a str, key: &str) -> Option<&'a str> {
    header.trim_end_matches('>').split(',').find_map(|p| {
        let (k, v) = p.trim().split_once('=')?;
        k.eq_ignore_ascii_case(key).then_some(v.trim_matches('"'))
    })
}
fn stale(s: &str) -> bool {
    s.starts_with("GD_CV")
        || matches!(
            s,
            "CSQ"
                | "ANN"
                | "EFF"
                | "CLNSIG"
                | "CLNREVSTAT"
                | "CLNDN"
                | "SVTYPE"
                | "END"
                | "OriginalContig"
                | "OriginalStart"
                | "OriginalAlleles"
        )
}
#[derive(Default)]
struct Stats {
    records: u64,
    samples: String,
    contigs: HashSet<String>,
}
/// Validate before starting an external parser. Never pass old annotations or
/// absolute FASTA URIs on to the target assembly. Retain sample order exactly.
fn scan(
    input: &Path,
    source: Option<&Reference>,
    header_out: Option<(&Path, &Reference)>,
    cancel: &CancellationToken,
) -> AppResult<Stats> {
    let mut r = reader(input)?;
    let mut writer = header_out
        .map(|(p, reference)| Ok::<_, AppError>((BufWriter::new(File::create_new(p)?), reference)))
        .transpose()?;
    let mut stats = Stats::default();
    let mut columns = 0;
    let mut first = true;
    let mut names = HashSet::new();
    let mut buf = String::new();
    while line(&mut r, &mut buf)? {
        check(cancel)?;
        let row = buf.trim_end_matches(['\n', '\r']);
        if first != row.starts_with("##fileformat=VCFv4.") {
            return Err(invalid());
        }
        first = false;
        if columns == 0 && row.starts_with("##") {
            if let Some(reference) = source {
                if row
                    .strip_prefix("##GenomeDockReference=")
                    .is_some_and(|s| s != reference.sha)
                {
                    return Err(mismatch());
                }
                if row.starts_with("##GenomeDockClinVar=")
                    || row
                        .strip_prefix("##INFO=<")
                        .and_then(|v| field(v, "ID"))
                        .is_some_and(|s| s != "END" && s != "SVTYPE" && stale(s))
                {
                    return Err(invalid());
                }
                if let Some(build) = reference.build {
                    if row.starts_with("##reference=") || row.starts_with("##assembly=") {
                        crate::clinvar::batch::check_build(row, build)?;
                    }
                }
                if let Some(v) = row.strip_prefix("##contig=<") {
                    let name = field(v, "ID").ok_or_else(invalid)?;
                    let seq = reference.rows.get(name).ok_or_else(mismatch)?;
                    if !names.insert(name.to_owned())
                        || field(v, "length").is_some_and(|s| s.parse().ok() != Some(seq.length))
                        || ["md5", "M5"]
                            .iter()
                            .any(|k| field(v, k).is_some_and(|s| !s.eq_ignore_ascii_case(&seq.md5)))
                    {
                        return Err(mismatch());
                    }
                    if let (Some(build), Some(value)) = (reference.build, field(v, "assembly")) {
                        crate::clinvar::batch::check_build(value, build)?;
                    }
                }
            }
            if row.starts_with("##contig=")
                || row.starts_with("##reference=")
                || row.starts_with("##assembly=")
                || row.starts_with("##GenomeDockReference=")
            {
                continue;
            }
        } else if columns == 0 {
            let h: Vec<_> = row.split('\t').collect();
            if !h.starts_with(&["#CHROM", "POS", "ID", "REF", "ALT", "QUAL", "FILTER", "INFO"])
                || h.len() != 8 && (h.len() < 10 || h[8] != "FORMAT")
            {
                return Err(invalid());
            }
            columns = h.len();
            stats.samples = h[8..].join("\t");
            if let Some((w, reference)) = &mut writer {
                // A digest match on a subset is not proof of a complete build.
                writeln!(w, "##GenomeDockReference={}", reference.sha)?;
                for l in BufReader::new(File::open(reference.path.with_extension("dict"))?)
                    .lines()
                    .skip(1)
                {
                    let l = l?;
                    let name = l
                        .split('\t')
                        .nth(1)
                        .and_then(|s| s.strip_prefix("SN:"))
                        .ok_or_else(mismatch)?;
                    let seq = reference.rows.get(name).ok_or_else(mismatch)?;
                    writeln!(w, "##contig=<ID={},length={},md5={}>", seq.name, seq.length, seq.md5)?;
                }
            }
        } else {
            if row.starts_with('#') || row.split('\t').count() != columns || row.split('\t').any(str::is_empty) {
                return Err(invalid());
            }
            let mut fields = row.split('\t');
            let chrom = fields.next().ok_or_else(invalid)?;
            let pos = fields
                .next()
                .and_then(|s| s.parse::<u64>().ok())
                .filter(|n| *n > 0)
                .ok_or_else(invalid)?;
            let reference = fields.nth(1).ok_or_else(invalid)?;
            let alt = fields.next().ok_or_else(invalid)?;
            let info = fields.nth(2).ok_or_else(invalid)?;
            if let Some(src) = source {
                let len = src.rows.get(chrom).ok_or_else(mismatch)?.length;
                if pos > len || reference.len() as u64 > len - pos + 1 {
                    return Err(mismatch());
                }
                let dna = |a: &str| !a.is_empty() && a.len() <= 10000 && a.bytes().all(|b| b"ACGTacgt".contains(&b));
                if !dna(reference)
                    || alt.split(',').any(|a| !dna(a) || a.eq_ignore_ascii_case(reference))
                    || info.split(';').any(|p| stale(p.split('=').next().unwrap_or_default()))
                {
                    return Err(invalid());
                }
                if !stats.contigs.contains(chrom) {
                    stats.contigs.insert(chrom.to_owned());
                }
            }
            stats.records += 1;
        }
        if let Some((w, _)) = &mut writer {
            writeln!(w, "{row}")?;
        }
    }
    if columns == 0 {
        return Err(invalid());
    }
    if let Some((mut w, _)) = writer {
        w.flush()?;
    }
    Ok(stats)
}

// The Ensembl archives include alternate patches. Limit the managed preset
// to primary-to-primary blocks, never silently infer names from lengths.
// Unmapped intervals remain Picard rejects. Local chains retain strict validation.
fn primary_chain(
    m: crate::chains::Mapping,
    input: &Path,
    out: &Path,
    src: &Reference,
    dst: &Reference,
    used: &HashSet<String>,
    cancel: &CancellationToken,
) -> AppResult<()> {
    if src.build != Some(m.from) || dst.build != Some(m.to) {
        return Err(mismatch());
    }
    let aliases = |reference: &Reference, build: &str| -> AppResult<HashMap<String, String>> {
        let mut map = HashMap::new();
        for row in reference.rows.values() {
            if !genome_core::dictionary::matches_primary(build, row) {
                continue;
            }
            let name = if row.name == "chrM" {
                "MT"
            } else {
                row.name.strip_prefix("chr").unwrap_or(&row.name)
            };
            if map.insert(name.to_owned(), row.name.clone()).is_some() {
                return Err(mismatch());
            }
        }
        Ok(map)
    };
    let from = aliases(src, m.from)?;
    let to = aliases(dst, m.to)?;
    let mut covered = HashSet::new();
    let mut r = reader(input)?;
    let mut w = BufWriter::new(File::create_new(out)?);
    let mut buf = String::new();
    let mut include = false;
    while line(&mut r, &mut buf)? {
        check(cancel)?;
        let s = buf.trim();
        if s.starts_with("chain ") {
            let mut fields: Vec<_> = s.split_whitespace().collect();
            if fields.len() != 13 {
                return Err(mismatch());
            }
            include = false;
            if let (Some(a), Some(b)) = (from.get(fields[2]), to.get(fields[7])) {
                fields[2] = a;
                fields[7] = b;
                covered.insert(a.clone());
                include = true;
                writeln!(w, "{}", fields.join(" "))?;
            }
        } else if include {
            writeln!(w, "{s}")?;
        }
    }
    if !used.is_subset(&covered) {
        return Err(AppError::new(ErrorCode::ReferenceMismatch).with_messages(
            "内置映射仅支持两端 M5 匹配的主染色体，请检查版本、非主染色体或改选本地映射",
            "Built-in chains require verified primary chromosomes on both sides. Check builds or choose a local chain",
        ));
    }
    w.flush()?;
    Ok(())
}

fn chain(
    input: &Path,
    out: &Path,
    src: &Reference,
    dst: &Reference,
    used: &HashSet<String>,
    cancel: &CancellationToken,
) -> AppResult<()> {
    let mut r = reader(input)?;
    let mut writer = BufWriter::new(File::create_new(out)?);
    let mut buf = String::new();
    let mut any = false;
    let mut pending = false;
    let mut remaining = [0u64; 2];
    let mut bytes = 0;
    while line(&mut r, &mut buf)? {
        check(cancel)?;
        bytes += buf.len();
        if bytes > 512 << 20 {
            return Err(mismatch());
        }
        let s = buf.trim();
        if s.starts_with('#') {
            continue;
        }
        if !s.is_empty() {
            let f: Vec<_> = s.split_whitespace().collect();
            if f[0] == "chain" {
                if pending || f.len() != 13 || f[4] != "+" || !matches!(f[9], "+" | "-") {
                    return Err(mismatch());
                }
                let matches = |r: &Reference, n: usize| {
                    r.rows
                        .get(f[n])
                        .is_some_and(|v| Some(v.length) == f[n + 1].parse().ok())
                };
                if !matches(src, 2) || !matches(dst, 7) {
                    return Err(mismatch());
                }
                let number = |idx: usize| f[idx].parse::<u64>().map_err(|_| mismatch());
                for (i, offset) in [3, 8].into_iter().enumerate() {
                    let (start, end) = (number(offset + 2)?, number(offset + 3)?);
                    if start >= end || end > number(offset)? {
                        return Err(mismatch());
                    }
                    remaining[i] = end - start;
                }
                any |= used.contains(f[2]);
                pending = true;
            } else {
                if !pending || !matches!(f.len(), 1 | 3) {
                    return Err(mismatch());
                }
                let size = f[0].parse::<u64>().map_err(|_| mismatch())?;
                if size == 0 {
                    return Err(mismatch());
                }
                pending = f.len() == 3;
                for (i, left) in remaining.iter_mut().enumerate() {
                    let gap = if pending {
                        f[i + 1].parse::<u64>().map_err(|_| mismatch())?
                    } else {
                        0
                    };
                    *left = left
                        .checked_sub(size)
                        .and_then(|v| v.checked_sub(gap))
                        .ok_or_else(mismatch)?;
                    if pending == (*left == 0) {
                        return Err(mismatch());
                    }
                }
            }
        }
        writeln!(writer, "{s}")?;
    }
    writer.flush()?;
    if !any || pending {
        return Err(mismatch());
    }
    Ok(())
}

async fn run(ctx: &Ctx, cmd: ToolCommand, stage: &str) -> FResult<()> {
    ctx.check_cancel()?;
    ctx.run_tools(vec![cmd], stage, None, vec![]).await?;
    Ok(())
}
fn norm(engine: &Path, reference: &Reference) -> ToolCommand {
    ToolCommand::new(engine)
        .args(["norm", "--no-version", "-c", "e", "-f"])
        .arg(&reference.path)
}
async fn validate_ref(ctx: &Ctx, engine: &Path, reference: &Reference, input: &Path, tmp: &Path) -> FResult<()> {
    // -N disables the REF check in some BCFtools releases. Normalize into
    // a disposable BCF and discard it; keep original positions for Picard.
    let check = tmp.join("check.bcf");
    let cmd = norm(engine, reference).args(["-Ob", "-o"]).arg(&check).arg(input);
    match run(ctx, cmd, "REF · bcftools").await {
        Err(Fail::Error(e)) if e.code == ErrorCode::EngineFailed => return Err(mismatch().into()),
        other => other?,
    }
    fs::remove_file(check)?;
    Ok(())
}
async fn lift(ctx: &Ctx, stage: &Path) -> FResult<()> {
    let (java, jar, heap) = runtime(&ctx.app).await?;
    // Never execute code from an output directory (it may be on a NAS).
    let private = tempfile::tempdir_in(ctx.app.cfg.private_dir())?;
    let verified = genome_core::paths::canonical(private.path())?.join("picard.jar");
    // Barclay ClassFinder splits the JAR URL at the first exclamation mark.
    if verified.to_string_lossy().contains('!') {
        return Err(AppError::invalid(
            "Picard 无法从含叹号的应用数据目录加载，请更换数据目录",
            "Picard cannot load from a data directory containing an exclamation mark. Choose a different directory.",
        )
        .into());
    }
    let copy = verified.clone();
    let token = ctx.cancel.clone();
    let actual = tokio::task::spawn_blocking(move || snapshot(&jar, &copy, &token))
        .await
        .map_err(AppError::internal)??;
    let pkg = manifest::find_package("picard").ok_or_else(missing)?;
    if pkg.artifact_for_current_platform().and_then(|a| a.checksum.as_deref()) != Some(actual.as_str()) {
        return Err(AppError::new(ErrorCode::ChecksumFailed).into());
    }
    let cmd = ToolCommand::new(java)
        .current_dir(stage)
        .arg(format!("-Xmx{heap}m"))
        .args(["-Djava.awt.headless=true", "-Djava.io.tmpdir=.", "-jar"])
        .arg(verified)
        .args([
            "LiftoverVcf",
            "I=input.vcf",
            "O=lift.vcf",
            "R=target_reference_id.fa",
            "CHAIN=mapping.chain",
            "REJECT=rejected.vcf",
            "LIFTOVER_MIN_MATCH=1.0",
            "RECOVER_SWAPPED_REF_ALT=false",
            "WRITE_ORIGINAL_POSITION=true",
            "WRITE_ORIGINAL_ALLELES=true",
            "CREATE_INDEX=false",
            "MAX_RECORDS_IN_RAM=50000",
            "TMP_DIR=.",
            "VERBOSITY=ERROR",
            "QUIET=true",
        ]);
    run(ctx, cmd, "Picard · LiftoverVcf").await
}

pub(crate) async fn execute(ctx: &Ctx, input: PathBuf) -> FResult<Value> {
    let app = &ctx.app;
    let _lock = app.tool_lock.read().await;
    let lifting = ctx.job.kind == JobKind::VcfLiftover;
    let engine = crate::vcf::engine(app).await?;
    let (out, index, reject) = destinations(
        app,
        Path::new(ctx.job.output_path.as_deref().ok_or_else(invalid)?),
        lifting,
    )?;
    let parent = out.parent().ok_or_else(invalid)?;
    jobs::check_space(
        app,
        parent,
        ctx.job.params["estimated_output_bytes"].as_u64().unwrap_or(0),
    )
    .await?;
    let mut builder = tempfile::Builder::new();
    builder.prefix(".vcf-part-");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        builder.permissions(fs::Permissions::from_mode(0o700));
    }
    let dir = builder.tempdir_in(parent)?;
    let stage = dir.path();
    let src = stage_ref(ctx, stage, "reference_id").await?;
    let dst = if lifting {
        Some(stage_ref(ctx, stage, "target_reference_id").await?)
    } else {
        None
    };
    if let Some(t) = &dst {
        if t.rows == src.rows || (src.build.is_some() && src.build == t.build) {
            return Err(mismatch().into());
        }
    }
    let managed = ctx
        .param_str("chain_id")
        .map(|s| crate::chains::lookup(&s))
        .transpose()?;
    let chain_path = if let Some(m) = managed {
        Some(m.cached(app)?)
    } else {
        ctx.param_str("chain_path")
            .map(|s| app.policy.check_existing(Path::new(&s)))
            .transpose()?
    };
    ctx.stage("VCF · preflight", ProgressKind::Unsupported, None).await;
    let p = stage.to_owned();
    let token = ctx.cancel.clone();
    let prepared = tokio::task::spawn_blocking(move || -> AppResult<_> {
        let original = p.join("snapshot.vcf");
        let hash = snapshot(&input, &original, &token)?;
        let stats = scan(&original, Some(&src), Some((&p.join("input.vcf"), &src)), &token)?;
        if stats.records == 0 {
            return Err(invalid());
        }
        fs::remove_file(original)?;
        let chain_hash = if let (Some(path), Some(t)) = (chain_path, &dst) {
            let raw = p.join("snapshot.chain");
            let digest = snapshot(&path, &raw, &token)?;
            let selected = if let Some(m) = managed {
                if digest != m.sha {
                    return Err(mismatch());
                }
                let primary = p.join("primary.chain");
                primary_chain(m, &raw, &primary, &src, t, &stats.contigs, &token)?;
                primary
            } else {
                raw
            };
            chain(&selected, &p.join("mapping.chain"), &src, t, &stats.contigs, &token)?;
            Some(digest)
        } else {
            None
        };
        Ok((src, dst, stats, hash, chain_hash))
    })
    .await
    .map_err(AppError::internal)?;
    ctx.check_cancel()?;
    let (src, dst, stats, hash, chain_hash) = prepared?;
    let original = stage.join("input.vcf");
    validate_ref(ctx, &engine, &src, &original, stage).await?;
    let mut rejected = 0;
    let mut accepted = stats.records;
    let part = stage.join("result.vcf.gz");
    let ipart = stage.join("result.vcf.gz.csi");
    let rpart = stage.join("rejected.vcf");
    let reference = dst.as_ref().unwrap_or(&src);
    let mut cmd = norm(&engine, reference);
    let mut record = json!({
        "input_sha256": hash,
        "source_sha256": src.sha,
        "source_build_hint": src.build,
        "target_sha256": reference.sha,
        "target_build_hint": reference.build,
        "chain_sha256": chain_hash,
        "chain_id": managed.map(|m|m.id),
        "input_records": stats.records,
        "split_alt": ctx.flag("split_alt"),
        "atomize": ctx.flag("atomize"),
        "tool_id": "BCFtools",
        "bcftools": app.engines.read().await.bcftools.version
    });
    let vcf = if lifting {
        lift(ctx, stage).await?;
        let p = stage.to_owned();
        let target = dst.clone();
        let token = ctx.cancel.clone();
        let res = tokio::task::spawn_blocking(move || -> AppResult<_> {
            let good = scan(
                &p.join("lift.vcf"),
                None,
                Some((&p.join("target.vcf"), &target.ok_or_else(mismatch)?)),
                &token,
            )?;
            let bad = scan(&p.join("rejected.vcf"), None, None, &token)?;
            Ok((good, bad))
        })
        .await
        .map_err(AppError::internal)?;
        ctx.check_cancel()?;
        let (good, bad) = res?;
        if good.records + bad.records != stats.records || good.samples != stats.samples || bad.samples != stats.samples
        {
            return Err(failed().into());
        }
        rejected = bad.records;
        accepted = good.records;
        record["tool_id"] = json!("Picard 3.5.0 · BCFtools");
        record["java"] = json!(app.backends.read().await.jvm.as_ref().and_then(|j| j.version.clone()));
        stage.join("target.vcf")
    } else {
        if ctx.flag("split_alt") {
            cmd = cmd.args(["-m", "-any", "--multi-overlaps", "."]);
        }
        if ctx.flag("atomize") {
            cmd = cmd.args(["-a", "--atom-overlaps", "."]);
        }
        original
    };
    let raw = stage.join("norm.bcf");
    run(ctx, cmd.args(["-Ob", "-o"]).arg(&raw).arg(&vcf), "bcftools · norm").await?;
    run(
        ctx,
        ToolCommand::new(&engine)
            .args(["sort", "-T"])
            .arg(stage.join("sort"))
            .args(["-Oz", "-o"])
            .arg(&part)
            .arg(&raw),
        "bcftools · sort",
    )
    .await?;
    ctx.set_state(JobState::Verifying, "verifying").await?;
    ctx.check_cancel()?;
    if !format::has_bgzf_eof(&part)? {
        return Err(failed().into());
    }
    validate_ref(ctx, &engine, reference, &part, stage).await?;
    run(ctx, bcftools::index(&engine, &part, &ipart), "CSI").await?;
    let p = part.clone();
    let token = ctx.cancel.clone();
    let result = tokio::task::spawn_blocking(move || scan(&p, None, None, &token))
        .await
        .map_err(AppError::internal)?;
    ctx.check_cancel()?;
    let final_stats = result?;
    if final_stats.samples != stats.samples
        || final_stats.records < accepted
        || (!ctx.flag("split_alt") && !ctx.flag("atomize") && final_stats.records != accepted)
        || ipart.metadata()?.len() == 0
    {
        return Err(failed().into());
    }
    record["output_records"] = json!(final_stats.records);
    record["rejected_records"] = json!(rejected);
    record["bytes"] = json!(part.metadata()?.len());
    let mut batch = vec![(ipart.as_path(), index.as_path())];
    if let Some(path) = &reject {
        batch.push((&rpart, path));
    }
    batch.push((&part, &out));
    for (file, _) in &batch {
        File::options().write(true).open(file)?.sync_all()?;
    }
    ctx.check_cancel()?;
    jobs::publish_batch(&batch)?;
    if let Ok(f) = crate::files::register(app, &out.to_string_lossy(), true).await {
        record["output_file_id"] = json!(f.id);
    }
    if let Some(path) = reject {
        if let Ok(f) = crate::files::register(app, &path.to_string_lossy(), true).await {
            record["rejected_file_id"] = json!(f.id);
        }
    }
    app.emit(crate::events::Event::FilesChanged);
    Ok(record)
}

#[cfg(test)]
mod mapping_tests {
    use super::*;
    fn reference_for(build: &'static str) -> Reference {
        let text = if build == "GRCh37" {
            include_str!("../../genome-core/src/assembly19.tsv")
        } else {
            include_str!("../../genome-core/src/assembly38.tsv")
        };
        let rows = text
            .lines()
            .skip(1)
            .take(25)
            .map(|l| {
                let mut c = l.split('\t');
                let name = c.next().unwrap().to_string();
                (
                    name.clone(),
                    ContigDigest {
                        name,
                        length: c.next().unwrap().parse().unwrap(),
                        md5: c.next().unwrap().into(),
                    },
                )
            })
            .collect();
        Reference {
            path: PathBuf::new(),
            rows,
            sha: String::new(),
            build: Some(build),
        }
    }
    #[test]
    fn primary_chains_require_both_digests_and_direction() {
        for id in ["GRCh37_to_GRCh38", "GRCh38_to_GRCh37"] {
            let m = crate::chains::lookup(id).unwrap();
            let src = reference_for(m.from);
            let mut dst = reference_for(m.to);
            let name = if m.from == "GRCh37" { "1" } else { "chr1" };
            let other = if name == "1" { "chr1" } else { "1" };
            let used = HashSet::from([name.to_owned()]);
            let tmp = tempfile::tempdir().unwrap();
            let p = tmp.path();
            let cancel = CancellationToken::new();
            let raw = p.join("original.chain");
            let selected = p.join("selected.chain");
            let expected = if let Some(root) = std::env::var_os("GD_TEST_ENSEMBL") {
                let bytes = fs::read(Path::new(&root).join(format!("{}.chain.gz", m.id))).unwrap();
                assert_eq!(hex::encode(Sha256::digest(&bytes)), m.sha);
                fs::write(&raw, bytes).unwrap();
                if name == "1" {
                    638
                } else {
                    3258
                }
            } else {
                let x = src.rows[name].length;
                let y = dst.rows[other].length;
                fs::write(
                    &raw,
                    format!(
                        "chain 1 1 {x} + 0 10 1 {y} + 0 10 2\n10\n\nchain 1 PATCH 55 + 0 10 PATCH 55 + 0 10 3\n10\n\n"
                    ),
                )
                .unwrap();
                1
            };
            primary_chain(m, &raw, &selected, &src, &dst, &used, &cancel).unwrap();
            chain(&selected, &p.join("checked.chain"), &src, &dst, &used, &cancel).unwrap();
            assert_eq!(
                fs::read_to_string(&selected).unwrap().matches("chain ").count(),
                expected
            );
            assert!(primary_chain(m, &raw, &p.join("wrong"), &dst, &src, &used, &cancel).is_err());
            dst.rows.get_mut(other).unwrap().md5 = "0".repeat(32);
            assert!(primary_chain(m, &raw, &p.join("bad"), &src, &dst, &used, &cancel).is_err());
        }
    }
}
