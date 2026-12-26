// SPDX-License-Identifier: AGPL-3.0-only
//! Local-only genome workflow and bounded locus previews.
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

pub(crate) fn current(app: &App, f: &FileRecord) -> AppResult<PathBuf> {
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
    let path = app.policy.check_existing(Path::new(fasta))?;
    let fai = PathBuf::from(format!("{}.fai", path.display()));
    if fai.is_symlink()
        || !app.policy.check_existing(&fai)?.is_file()
        || path.metadata()?.modified()? > fai.metadata()?.modified()?
    {
        return Err(mismatch());
    }
    Ok(path)
}

fn checked_index(app: &App, p: &Path, format: FileFormat) -> AppResult<Option<PathBuf>> {
    let Some(idx) = files::find_index(p, format) else {
        return Ok(None);
    };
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
