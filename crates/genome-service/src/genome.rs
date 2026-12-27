// SPDX-License-Identifier: AGPL-3.0-only
//! Local-only genome workflow and bounded locus previews.
pub mod coverage;
pub mod explore;
pub mod frequencies;
pub mod height_models;
pub mod kinship;
pub mod personal;
pub mod recombination;
pub mod traits;
mod window;
use crate::{
    files,
    jobs::{self, CreateJobRequest},
    references,
    workflows::StartWorkflowRequest,
    App,
};
use genome_core::{
    format::FileFormat,
    model::{FileRecord, JobKind},
    AppError, AppResult, ErrorCode,
};
use genome_storage::workflows::NewWorkflowStep;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
pub use window::{window, Window};

pub const TEMPLATE: &str = "genome_qc";

// HTSlib treats ##idx## as an index selector even inside an otherwise
// legitimate local filename. Only pass absolute, unambiguous paths to it.
pub(crate) fn local_hts_path(path: &Path) -> AppResult<()> {
    let name = path.to_string_lossy();
    #[cfg(windows)]
    let local = matches!(path.components().next(), Some(std::path::Component::Prefix(p))
        if matches!(p.kind(), std::path::Prefix::Disk(_) | std::path::Prefix::VerbatimDisk(_)));
    #[cfg(not(windows))]
    let local = !name.starts_with("//");
    if !path.is_absolute() || !local || name.contains("##idx##") || path.to_str().is_none() {
        return Err(AppError::new(ErrorCode::PathForbidden).with_messages(
            "请选择不含 HTSlib 索引分隔符的本地文件",
            "Choose a local file without HTSlib's index delimiter",
        ));
    }
    Ok(())
}

// Request-local consistency check only. No paths, timestamps or identifiers are
// serialized or logged. This is not a content digest or an authenticity check.
#[derive(PartialEq, Eq)]
struct FileStamp {
    path: PathBuf,
    size: u64,
    modified: std::time::SystemTime,
    #[cfg(unix)]
    identity: (u64, u64, i64, i64),
    #[cfg(windows)]
    created: u64,
}

impl FileStamp {
    fn read(app: &App, path: &Path) -> AppResult<Self> {
        local_hts_path(path)?;
        if path.is_symlink() || app.policy.check_existing(path)? != path {
            return Err(AppError::new(ErrorCode::PathForbidden));
        }
        let m = path.symlink_metadata()?;
        if !m.is_file() || m.len() == 0 {
            return Err(AppError::new(ErrorCode::Conflict));
        }
        #[cfg(unix)]
        use std::os::unix::fs::MetadataExt;
        #[cfg(windows)]
        use std::os::windows::fs::MetadataExt;
        Ok(Self {
            path: path.to_owned(),
            size: m.len(),
            modified: m.modified()?,
            #[cfg(unix)]
            identity: (m.dev(), m.ino(), m.ctime(), m.ctime_nsec()),
            #[cfg(windows)]
            created: m.creation_time(),
        })
    }
}

#[derive(PartialEq, Eq)]
pub(super) struct HtsSnapshot {
    input: FileStamp,
    indexes: Vec<FileStamp>,
    fasta: FileStamp,
    fai: FileStamp,
}

impl HtsSnapshot {
    fn new(app: &App, input: FileStamp, indexes: Vec<FileStamp>, fasta: &Path) -> AppResult<Self> {
        let fai_path = PathBuf::from(format!("{}.fai", fasta.display()));
        let fasta = FileStamp::read(app, fasta)?;
        let fai = FileStamp::read(app, &fai_path)?;
        if indexes.is_empty() {
            return Err(AppError::new(ErrorCode::IndexRequired));
        }
        if indexes.iter().any(|i| i.modified < input.modified) || fai.modified < fasta.modified {
            return Err(mismatch());
        }
        Ok(Self {
            input,
            indexes,
            fasta,
            fai,
        })
    }

    pub(super) fn vcf(app: &App, vcf: &Path, fasta: &Path) -> AppResult<Self> {
        let input = FileStamp::read(app, vcf)?;
        let indexes = vcf_indexes(app, &input)?;
        Self::new(app, input, indexes, fasta)
    }

    fn alignment(app: &App, input: &Path, index: &Path, fasta: &Path) -> AppResult<Self> {
        Self::new(
            app,
            FileStamp::read(app, input)?,
            vec![FileStamp::read(app, index)?],
            fasta,
        )
    }
}

pub(crate) fn current(app: &App, f: &FileRecord) -> AppResult<PathBuf> {
    local_hts_path(Path::new(&f.path))?;
    let p = app.policy.check_existing(Path::new(&f.path))?;
    let m = p.metadata()?;
    if !matches!(f.format, FileFormat::Bam | FileFormat::Cram)
        || !m.is_file()
        || m.len() != f.byte_size
        || files::mtime(&m) != f.mtime
        || p != Path::new(&f.path)
    {
        return Err(AppError::new(ErrorCode::Conflict)
            .with_messages("文件发生变化，请重新登记", "File changed. Register it again."));
    }
    Ok(p)
}

fn mismatch() -> AppError {
    AppError::new(ErrorCode::ReferenceMismatch).with_messages(
        "参考序列名称、长度和 M5 必须逐条匹配",
        "Reference names, lengths and M5 must match exactly",
    )
}

async fn exact(app: &App, f: &FileRecord, id: &str) -> AppResult<PathBuf> {
    let r = references::get(app, id).await?;
    let rep = references::match_one(app, &f.id, id).await?;
    if !rep.allows_cram_decode()
        || rep
            .rows
            .iter()
            .any(|s| s.reference_name.as_ref() != Some(&s.name) || s.reference_length != Some(s.length))
    {
        return Err(mismatch());
    }
    fasta_index(app, &r.fasta_path)
}

fn fasta_index(app: &App, fasta: &str) -> AppResult<PathBuf> {
    let registered = Path::new(fasta);
    local_hts_path(registered)?;
    let path = app.policy.check_existing(registered)?;
    if path != registered || registered.is_symlink() || !path.is_file() || path.metadata()?.len() == 0 {
        return Err(mismatch());
    }
    let fai = PathBuf::from(format!("{}.fai", path.display()));
    if fai.is_symlink()
        || app.policy.check_existing(&fai)? != fai
        || !fai.is_file()
        || fai.metadata()?.len() == 0
        || path.metadata()?.modified()? > fai.metadata()?.modified()?
    {
        return Err(mismatch());
    }
    Ok(path)
}

// bcftools may open CSI even when find_index would select TBI.
// Validate every existing sibling, including dangling symlinks.
fn vcf_indexes(app: &App, input: &FileStamp) -> AppResult<Vec<FileStamp>> {
    let mut indexes = Vec::new();
    for ext in [".tbi", ".csi"] {
        let candidate = PathBuf::from(format!("{}{ext}", input.path.display()));
        if candidate.is_symlink() {
            return Err(mismatch());
        }
        if candidate.try_exists()? {
            let index =
                FileStamp::read(app, &candidate)
                    .map_err(|e| if e.code == ErrorCode::Conflict { mismatch() } else { e })?;
            if index.modified < input.modified {
                return Err(mismatch());
            }
            indexes.push(index);
        }
    }
    Ok(indexes)
}

fn checked_index(app: &App, p: &Path, format: FileFormat) -> AppResult<Option<PathBuf>> {
    local_hts_path(p)?;
    if format == FileFormat::VcfGz {
        return Ok(vcf_indexes(app, &FileStamp::read(app, p)?)?
            .into_iter()
            .next()
            .map(|i| i.path));
    }
    let Some(idx) = files::find_index(p, format) else {
        return Ok(None);
    };
    local_hts_path(&idx)?;
    if idx.is_symlink()
        || app.policy.check_existing(&idx)? != idx
        || idx.metadata()?.len() == 0
        || idx.metadata()?.modified()? < p.metadata()?.modified()?
    {
        return Err(AppError::new(ErrorCode::Conflict).with_messages(
            "索引异常或早于数据文件，请检查后重建",
            "Check and rebuild the stale or invalid index",
        ));
    }
    Ok(Some(idx))
}

#[test]
fn hts_paths_are_absolute_and_unambiguous() {
    let dir = std::env::temp_dir();
    assert!(local_hts_path(&dir.join("研究 #1 (sample).vcf.gz")).is_ok());
    #[cfg(windows)]
    for path in [
        r"C:\Local Data\chr1.vcf.gz",
        r"\\?\C:\Local Data\chr1.vcf.gz",
        "D:/研究数据/chr1.gz",
    ] {
        assert!(local_hts_path(Path::new(path)).is_ok());
    }
    assert!(local_hts_path(&dir.join("folder##idx##suffix").join("chr1.fa")).is_err());
    for path in [
        "a.vcf.gz",
        "https://example.invalid/file",
        "//host/share/a.fa",
        r"\\host\share\a.bam",
    ] {
        assert!(local_hts_path(Path::new(path)).is_err());
    }
}

#[tokio::test]
async fn snapshot_rechecks_all_sidecars_and_scope() {
    use crate::config::{AppConfig, Mode};
    use std::fs;
    let root = tempfile::tempdir().unwrap();
    let app = App::start(AppConfig {
        mode: Mode::Server,
        data_dir: root.path().join("private"),
        public_dir: root.path().join("authorized"),
        engine_dirs: vec![],
        allowed_roots: vec![],
        allow_private_downloads: false,
        platform_label: "test".into(),
        usage_optout_markers: vec![],
    })
    .await
    .unwrap();
    app.set_offline(true).await.unwrap();
    let dir = genome_core::paths::canonical(&app.cfg.public_dir).unwrap();
    // Synthetic metadata only. No HTS process is needed for this check.
    let vcf = dir.join("sample.vcf.gz");
    let fasta = dir.join("ref.fa");
    let fai = dir.join("ref.fa.fai");
    let tbi = dir.join("sample.vcf.gz.tbi");
    let csi = dir.join("sample.vcf.gz.csi");
    for p in [&vcf, &fasta, &fai, &tbi] {
        fs::write(p, b"test").unwrap();
    }
    let read = || HtsSnapshot::vcf(&app, &vcf, &fasta).unwrap();
    let before = read();
    assert!(before == read());
    fs::write(&csi, b"second").unwrap();
    assert!(before != read());
    for p in [&tbi, &csi, &fai] {
        let before = read();
        fs::write(p, b"changed-size").unwrap();
        assert!(before != read());
    }
    let outside = root.path().join("outside.vcf.gz");
    fs::write(&outside, b"test").unwrap();
    assert!(matches!(HtsSnapshot::vcf(&app,&outside,&fasta),Err(e) if e.code==ErrorCode::PathForbidden));
    let stale = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000_000);
    fs::File::options()
        .write(true)
        .open(&csi)
        .unwrap()
        .set_modified(stale)
        .unwrap();
    assert!(HtsSnapshot::vcf(&app, &vcf, &fasta).is_err());
    app.stop().await;
}

pub async fn preview(app: &App, req: &StartWorkflowRequest) -> AppResult<Value> {
    Ok(prepare(app, req).await?.0)
}

pub(crate) async fn prepare(app: &App, req: &StartWorkflowRequest) -> AppResult<(Value, Vec<NewWorkflowStep>)> {
    let f = files::get(app, &req.file_id).await?;
    let path = current(app, &f)?;
    let realign = req.target_reference_id.is_some();
    if !realign && f.sort_order.as_deref() != Some("coordinate") {
        return Err(AppError::invalid("请先按坐标排序", "Coordinate sorting required"));
    }
    let mut source = req.reference_id.clone().or_else(|| f.reference_id.clone());
    if source.is_none() {
        let mut hits = references::auto_match(app, &f.id)
            .await?
            .into_iter()
            .filter(|m| m.report.allows_cram_decode());
        if let (Some(hit), None) = (hits.next(), hits.next()) {
            source = Some(hit.reference_id);
        }
    }
    if let Some(id) = &source {
        exact(app, &f, id).await?;
    } else if realign || f.format == FileFormat::Cram {
        return Err(AppError::new(ErrorCode::ReferenceMissing));
    }
    app.tools().await?;
    let mut steps = vec![];
    let mut push = |tool: &str, label: &str, params: Value| {
        steps.push(NewWorkflowStep {
            tool_id: tool.to_owned(),
            label: label.to_owned(),
            params,
        })
    };
    push("quickcheck", "结构检查", json!({}));
    let mut summary = json!({"bytes":0,"checkpoint_bytes":0,"reference_id":source,"input_bytes":f.byte_size});
    let mut output = path;
    let mut qc_ref = source.clone();
    if let Some(target) = &req.target_reference_id {
        let plan = jobs::plan(
            app,
            &CreateJobRequest {
                kind: JobKind::Realign,
                file_id: Some(f.id.clone()),
                reference_id: source.clone(),
                target_reference_id: Some(target.clone()),
                resumable: req.resumable,
                output_dir: req.output_dir.clone(),
                ..Default::default()
            },
        )
        .await?;
        let bases = references::get(app, target).await?.total_length;
        summary["resources"] = json!(crate::transform::realign::resources::Plan::preview(app, bases, u32::MAX).await?);
        summary["bytes"] = plan.params["estimated_output_bytes"].clone();
        summary["checkpoint_bytes"] = json!(plan.params["checkpoint_bytes"].as_u64().unwrap_or(0));
        output = plan.output_path.ok_or_else(mismatch)?.into();
        qc_ref = Some(target.clone());
        push(
            "realign",
            "重新比对并建立 CSI",
            json!({"reference_id":source,"target_reference_id":target,"resumable":req.resumable}),
        );
    } else if checked_index(app, &output, f.format)?.is_none() {
        jobs::plan(
            app,
            &CreateJobRequest {
                kind: JobKind::Index,
                file_id: Some(f.id.clone()),
                ..Default::default()
            },
        )
        .await?;
        summary["bytes"] = json!((f.byte_size / 20).max(1 << 20));
        push("index", "建立索引", json!({}));
    }
    for (id, name) in [
        ("flagstat", "比对与重复标记"),
        ("stats", "读段与深度分布"),
        ("coverage", "逐染色体覆盖度"),
    ] {
        push(id, name, json!({"reference_id":qc_ref}));
    }
    summary["available"] = json!(output.parent().and_then(crate::volume_space).map(|s| s.1));
    summary["steps"] = json!(steps.iter().map(|s| &s.tool_id).collect::<Vec<_>>());
    Ok((summary, steps))
}
