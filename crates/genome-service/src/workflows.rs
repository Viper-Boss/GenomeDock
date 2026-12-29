// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Viper-Boss and GenomeDock contributors

//! Lightweight multi-step bioinformatics workflow orchestrator built on top of
//! the persistent `jobs` state machine. Supports step chaining, cancellation
//! and resuming from the failed step without re-running completed steps.

use crate::events::Event;
use crate::jobs::{self, CreateJobRequest};
use crate::tools::{self, RunToolRequest};
use crate::App;
use genome_core::model::{Job, JobKind, JobState, WorkflowRecord, WorkflowState};
use genome_core::{AppError, AppResult, ErrorCode};
use genome_storage::workflows::{self as store, NewWorkflow, NewWorkflowStep};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::Duration;

#[derive(Debug, Clone, Serialize)]
pub struct WorkflowTemplateStep {
    pub tool_id: String,
    pub label_zh: String,
    pub label_en: String,
    pub default_params: Value,
}

#[derive(Debug, Clone, Serialize)]
pub struct WorkflowTemplate {
    pub id: String,
    pub name_zh: String,
    pub name_en: String,
    pub description_zh: String,
    pub description_en: String,
    pub input_formats: Vec<String>,
    pub steps: Vec<WorkflowTemplateStep>,
}

pub fn templates() -> Vec<WorkflowTemplate> {
    vec![
        WorkflowTemplate {
            id: "fastq_qc_stats".into(),
            name_zh: "FASTQ 质控 + 过滤后统计".into(),
            name_en: "FASTQ QC + post-filter stats".into(),
            description_zh: "先用 fastp 去接头过滤并生成 HTML 报告，再自动衔接 SeqKit 统计清洗后的数据。".into(),
            description_en: "Run fastp trimming/QC (HTML report), then chain SeqKit stats on the cleaned reads.".into(),
            input_formats: vec!["fastq".into(), "fastq_gz".into()],
            steps: vec![
                WorkflowTemplateStep {
                    tool_id: "fastp_qc".into(),
                    label_zh: "fastp 质控与过滤".into(),
                    label_en: "fastp QC & filter".into(),
                    default_params: json!({"qualified_quality_phred": 15, "length_required": 30, "dedup": false}),
                },
                WorkflowTemplateStep {
                    tool_id: "seqkit_stats".into(),
                    label_zh: "SeqKit 质控后统计".into(),
                    label_en: "SeqKit stats".into(),
                    default_params: json!({"all_metrics": true}),
                },
            ],
        },
        WorkflowTemplate {
            id: "vcf_to_23andme".into(),
            name_zh: "VCF → 23andMe 芯片格式".into(),
            name_en: "VCF → 23andMe raw format".into(),
            description_zh: "先汇总 VCF 全文件统计，再通过 PLINK 2 导出双等位 ACGT SNP 为 23andMe 文本格式。".into(),
            description_en: "Compute BCFtools stats, then export biallelic ACGT SNPs to 23andMe format via PLINK 2."
                .into(),
            input_formats: vec!["vcf".into(), "vcf_gz".into()],
            steps: vec![
                WorkflowTemplateStep {
                    tool_id: "vcf_stats".into(),
                    label_zh: "BCFtools 全文件统计".into(),
                    label_en: "BCFtools stats".into(),
                    default_params: json!({}),
                },
                WorkflowTemplateStep {
                    tool_id: "plink2_export".into(),
                    label_zh: "PLINK 2 导出 23andMe".into(),
                    label_en: "PLINK 2 export 23andMe".into(),
                    default_params: json!({"export_format": "23andme", "snps_only": true, "biallelic_only": true, "allow_extra_chr": true, "min_maf": 0.0}),
                },
            ],
        },
        WorkflowTemplate {
            id: "vcf_stats_annotate".into(),
            name_zh: "VCF 统计 + SnpEff 本地注释".into(),
            name_en: "VCF stats + SnpEff annotation".into(),
            description_zh: "先统计变异概况，再调用托管 JRE 21 + SnpEff 本地离线生成注释 VCF 与 HTML 报告。".into(),
            description_en: "Run BCFtools stats, then annotate variants offline with SnpEff and managed JRE 21.".into(),
            input_formats: vec!["vcf".into(), "vcf_gz".into()],
            steps: vec![
                WorkflowTemplateStep {
                    tool_id: "vcf_stats".into(),
                    label_zh: "BCFtools 全文件统计".into(),
                    label_en: "BCFtools stats".into(),
                    default_params: json!({}),
                },
                WorkflowTemplateStep {
                    tool_id: "snpeff_annotate".into(),
                    label_zh: "SnpEff 本地变异注释".into(),
                    label_en: "SnpEff annotation".into(),
                    default_params: json!({"genome_db": "GRCh38.105", "canonical_only": true, "no_flanking": false}),
                },
            ],
        },
        WorkflowTemplate {
            id: "bam_depth_profile".into(),
            name_zh: "BAM/CRAM 质控 + mosdepth 快速覆盖度".into(),
            name_en: "BAM/CRAM flagstat + mosdepth depth".into(),
            description_zh: "运行 samtools flagstat 统计比对率，并用 mosdepth 快速计算 10 kb 窗口深度分布。".into(),
            description_en: "Compute samtools flagstat, then profile 10 kb window coverage with mosdepth.".into(),
            input_formats: vec!["bam".into(), "cram".into()],
            steps: vec![
                WorkflowTemplateStep {
                    tool_id: "flagstat".into(),
                    label_zh: "Samtools Flagstat".into(),
                    label_en: "Samtools flagstat".into(),
                    default_params: json!({}),
                },
                WorkflowTemplateStep {
                    tool_id: "mosdepth_depth".into(),
                    label_zh: "mosdepth 快速覆盖度".into(),
                    label_en: "mosdepth depth".into(),
                    default_params: json!({"window_size": 10000, "no_per_base": true, "fast_mode": true}),
                },
            ],
        },
    ]
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct StartWorkflowRequest {
    pub template_id: String,
    pub file_id: String,
    pub output_dir: Option<String>,
    pub cleanup_intermediates: bool,
    pub reference_id: Option<String>,
    pub target_reference_id: Option<String>,
    pub resumable: bool,
    pub confirm_realign: bool,
}

pub async fn list(app: &App) -> AppResult<Vec<WorkflowRecord>> {
    app.db.call(|c| store::list(c, 50)).await
}

pub async fn get(app: &App, id: &str) -> AppResult<WorkflowRecord> {
    let id = id.to_string();
    app.db
        .call(move |c| store::get(c, &id))
        .await?
        .ok_or_else(AppError::not_found)
}

async fn emit_wf(app: &App, id: &str) {
    if let Ok(wf) = get(app, id).await {
        if let Ok(v) = serde_json::to_value(wf) {
            app.emit(Event::WorkflowUpdated(v));
        }
    }
}

pub async fn start(app: &Arc<App>, req: StartWorkflowRequest) -> AppResult<WorkflowRecord> {
    if req.template_id == crate::genome::TEMPLATE {
        if req.target_reference_id.is_some() && !req.confirm_realign {
            return Err(AppError::invalid(
                "请确认重新比对风险",
                "Confirm realignment risks first",
            ));
        }
        let (_, steps) = crate::genome::prepare(app, &req).await?;
        let f = crate::files::get(app, &req.file_id).await?;
        return launch(
            app,
            NewWorkflow {
                template_id: req.template_id,
                title: format!("WGS · {}", f.display_name),
                input_file_id: Some(f.id),
                output_dir: req.output_dir,
                cleanup_intermediates: false,
                steps,
            },
        )
        .await;
    }
    let tpl = templates()
        .into_iter()
        .find(|t| t.id == req.template_id)
        .ok_or_else(|| AppError::invalid("未知的流水线模板", "Unknown workflow template"))?;
    let f = crate::files::get(app, &req.file_id).await?;
    if !tpl.input_formats.iter().any(|x| x == f.format.as_str()) {
        return Err(AppError::new(ErrorCode::FormatUnsupported).with_detail(f.format.as_str()));
    }
    let out_dir = match req.output_dir.as_deref().filter(|d| !d.trim().is_empty()) {
        Some(d) => Some(
            app.policy
                .check_existing(std::path::Path::new(d.trim()))?
                .to_string_lossy()
                .to_string(),
        ),
        None => None,
    };
    let nw = NewWorkflow {
        template_id: tpl.id,
        title: format!("{} · {}", tpl.name_zh, f.display_name),
        input_file_id: Some(f.id),
        output_dir: out_dir,
        cleanup_intermediates: req.cleanup_intermediates,
        steps: tpl
            .steps
            .into_iter()
            .map(|s| NewWorkflowStep {
                tool_id: s.tool_id,
                label: s.label_zh,
                params: s.default_params,
            })
            .collect(),
    };
    launch(app, nw).await
}
async fn launch(app: &Arc<App>, nw: NewWorkflow) -> AppResult<WorkflowRecord> {
    let owner = app.clone();
    let wf = app
        .db
        .call(move |c| {
            let wf = store::insert(c, &nw)?;
            spawn_runner(owner, wf.id.clone());
            Ok(wf)
        })
        .await?;
    emit_wf(app, &wf.id).await;
    Ok(wf)
}

// A cancellation must either prevent submission or see its job ID. Do not
// hold a database lock across planning, or delay unrelated workflows.
fn handoff(id: &str) -> Arc<tokio::sync::Mutex<()>> {
    use std::collections::HashMap;
    use std::sync::{LazyLock, Mutex, Weak};
    type Gate = tokio::sync::Mutex<()>;
    static GATES: LazyLock<Mutex<HashMap<String, Weak<Gate>>>> = LazyLock::new(Mutex::default);
    let mut gates = GATES.lock().unwrap_or_else(|e| e.into_inner());
    gates.retain(|_, gate| gate.strong_count() > 0);
    if let Some(gate) = gates.get(id).and_then(Weak::upgrade) {
        return gate;
    }
    let gate = Arc::new(Gate::new(()));
    gates.insert(id.to_owned(), Arc::downgrade(&gate));
    gate
}

async fn stop_child(app: &App, id: &str) -> AppResult<()> {
    match jobs::cancel(app, id).await {
        Ok(_) => Ok(()),
        Err(e) => {
            let state = jobs::get(app, id).await?.state;
            if state.is_terminal() || matches!(state, JobState::CancelRequested | JobState::Cancelling) {
                Ok(())
            } else {
                Err(e)
            }
        }
    }
}

pub async fn cancel(app: &App, id: &str) -> AppResult<WorkflowRecord> {
    let _guard = handoff(id).lock_owned().await;
    let wid = id.to_string();
    let wf = app
        .db
        .call(move |c| {
            let tx = c.transaction().map_err(AppError::internal)?;
            let wf = store::get(&tx, &wid)?.ok_or_else(AppError::not_found)?;
            if !matches!(wf.state, WorkflowState::Pending | WorkflowState::Running) {
                return Err(AppError::new(ErrorCode::Conflict));
            }
            store::set_state(&tx, &wid, WorkflowState::Cancelled, Some("cancelled by user"))?;
            for s in &wf.steps {
                if s.state == WorkflowState::Running {
                    store::update_step(&tx, s.id, WorkflowState::Cancelled, None, None, None)?;
                }
            }
            tx.commit().map_err(AppError::internal)?;
            Ok(wf)
        })
        .await?;
    for s in &wf.steps {
        if s.state == WorkflowState::Running {
            if let Some(jid) = &s.job_id {
                stop_child(app, jid).await?;
            }
        }
    }
    emit_wf(app, id).await;
    get(app, id).await
}

pub async fn resume(app: &Arc<App>, id: &str) -> AppResult<WorkflowRecord> {
    let _guard = handoff(id).lock_owned().await;
    let wf = get(app, id).await?;
    if !matches!(wf.state, WorkflowState::Failed | WorkflowState::Cancelled) {
        return Err(AppError::new(ErrorCode::Conflict).with_messages(
            "只有失败或已取消的流水线可以继续运行",
            "Only failed or cancelled workflows can be resumed",
        ));
    }
    if app
        .workflow_tasks
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(id)
        .is_some_and(|task| !task.is_finished())
    {
        return Err(AppError::new(ErrorCode::Conflict)
            .with_messages("上次运行仍在退出，请稍后继续", "Previous runner is still stopping"));
    }
    for step in &wf.steps {
        if let Some(job) = &step.job_id {
            if !jobs::get(app, job).await?.state.is_terminal() {
                return Err(AppError::new(ErrorCode::Conflict));
            }
        }
    }
    let wid = id.to_string();
    let owner = app.clone();
    app.db
        .call(move |c| {
            store::reset_workflow_for_resume(c, &wid)?;
            spawn_runner(owner, wid);
            Ok(())
        })
        .await?;
    emit_wf(app, id).await;
    get(app, id).await
}

async fn submit_step_job(
    app: &Arc<App>,
    tool_id: &str,
    input_file_id: &str,
    output_dir: Option<String>,
    params: Value,
) -> AppResult<Job> {
    match tool_id {
        "vcf_stats" => {
            jobs::create(
                app,
                CreateJobRequest {
                    kind: JobKind::VcfStats,
                    file_id: Some(input_file_id.to_string()),
                    ..Default::default()
                },
            )
            .await
        }
        "quickcheck" | "realign" | "flagstat" | "stats" | "coverage" | "index" => {
            let kind = match tool_id {
                "quickcheck" => JobKind::Quickcheck,
                "realign" => JobKind::Realign,
                "flagstat" => JobKind::Flagstat,
                "stats" => JobKind::Stats,
                "coverage" => JobKind::Coverage,
                _ => JobKind::Index,
            };
            let req = CreateJobRequest {
                kind,
                file_id: Some(input_file_id.to_string()),
                output_dir,
                reference_id: params["reference_id"].as_str().map(String::from),
                target_reference_id: params["target_reference_id"].as_str().map(String::from),
                resumable: params["resumable"].as_bool().unwrap_or(false),
                ..Default::default()
            };
            jobs::create(app, req).await
        }
        _ => {
            tools::run(
                app,
                tool_id,
                RunToolRequest {
                    file_id: input_file_id.to_string(),
                    output_dir,
                    params,
                    ..Default::default()
                },
            )
            .await
        }
    }
}

async fn launch_step(
    app: &Arc<App>,
    step: &genome_core::model::WorkflowStepRecord,
    input: &str,
    dir: Option<String>,
    genome: bool,
) -> AppResult<Job> {
    if genome {
        let f = crate::files::get(app, input).await?;
        crate::genome::current(app, &f)?;
        if let Some(id) = &step.job_id {
            let old = jobs::get(app, id).await?;
            if old.input_file_id.as_deref() != Some(input) {
                return Err(AppError::new(ErrorCode::Conflict));
            }
            if old.state == JobState::Completed && old.kind != JobKind::Quickcheck {
                return Ok(old);
            }
            if old.kind == JobKind::Realign && old.params["checkpoint_id"].is_string() {
                return jobs::retry(app, id).await;
            }
        }
    }
    submit_step_job(app, &step.tool_id, input, dir, step.params.clone()).await
}

fn spawn_runner(app: Arc<App>, wf_id: String) {
    let owner = app.clone();
    let mut tasks = owner.workflow_tasks.lock().unwrap_or_else(|e| e.into_inner());
    tasks.retain(|_, job| !job.is_finished());
    if tasks.contains_key(&wf_id) {
        return;
    }
    let key = wf_id.clone();
    let handle = tokio::spawn(async move {
        run(&app, &wf_id).await;
    });
    tasks.insert(key, handle);
}

async fn run(app: &Arc<App>, id: &str) {
    if let Err(error) = run_steps(app, id).await {
        // Never publish success if recording a step failed. Persist the
        // failure independently, since the step write itself may still fail.
        tracing::warn!(code = %error.code.as_str(), "workflow step failed");
        let wid = id.to_owned();
        let result = app
            .db
            .call(move |c| {
                let wf = store::get(c, &wid)?.ok_or_else(AppError::not_found)?;
                if !matches!(wf.state, WorkflowState::Running | WorkflowState::Pending) {
                    return Ok(());
                }
                let msg = "无法确认步骤状态或输出登记，请检查任务 / Check step status and registered outputs";
                store::set_state(c, &wid, WorkflowState::Failed, Some(msg))?;
                for step in wf.steps {
                    if step.state == WorkflowState::Running {
                        store::update_step(c, step.id, WorkflowState::Failed, None, None, Some(msg))?;
                    }
                }
                Ok(())
            })
            .await;
        if let Err(error) = result {
            tracing::error!(code = %error.code.as_str(), "could not record workflow failure");
        }
    }
    emit_wf(app, id).await;
}

async fn run_steps(app: &Arc<App>, id: &str) -> AppResult<()> {
    let wid = id.to_owned();
    let wf = app
        .db
        .call(move |c| {
            let wf = store::get(c, &wid)?.ok_or_else(AppError::not_found)?;
            if wf.state != WorkflowState::Pending {
                return Ok(None);
            }
            store::set_state(c, &wid, WorkflowState::Running, None)?;
            Ok(Some(wf))
        })
        .await?;
    let Some(wf) = wf else { return Ok(()) };
    emit_wf(app, id).await;
    let mut current_input = wf.input_file_id;
    for step in wf.steps {
        if step.state == WorkflowState::Completed {
            if let Some(out_id) = step.output_file_id {
                current_input = Some(out_id);
            }
            continue;
        }
        let sid = step.id;
        let job = {
            let _guard = handoff(id).lock_owned().await;
            if get(app, id).await?.state != WorkflowState::Running || app.shutdown.is_cancelled() {
                return Ok(());
            }
            let input = current_input.as_deref().ok_or_else(AppError::not_found)?;
            let job = match launch_step(
                app,
                &step,
                input,
                wf.output_dir.clone(),
                wf.template_id == crate::genome::TEMPLATE,
            )
            .await
            {
                Ok(job) => job,
                Err(e) => {
                    let msg = format!("{} / {}", e.message_zh, e.message_en);
                    return finish_step(app, id, sid, WorkflowState::Failed, None, Some(msg)).await;
                }
            };
            let jid = job.id.clone();
            if let Err(err) = app
                .db
                .call(move |c| store::update_step(c, sid, WorkflowState::Running, Some(&jid), None, None))
                .await
            {
                if !job.state.is_terminal() {
                    stop_child(app, &job.id).await?;
                }
                return Err(err);
            }
            job
        };
        emit_wf(app, id).await;
        let final_job = loop {
            if app.shutdown.is_cancelled() {
                return Ok(());
            }
            if get(app, id).await?.state != WorkflowState::Running {
                // Covers a disconnect after the cancellation commit.
                stop_child(app, &job.id).await?;
                return Ok(());
            }
            let latest = jobs::get(app, &job.id).await?;
            if latest.state.is_terminal() {
                break latest;
            }
            tokio::time::sleep(Duration::from_millis(500)).await;
        };
        let out = final_job
            .result
            .as_ref()
            .and_then(|v| v["output_file_id"].as_str())
            .map(String::from);
        let missing = final_job.kind == JobKind::Realign && out.is_none();
        let failed_check = final_job.kind == JobKind::Quickcheck
            && final_job.result.as_ref().and_then(|v| v["passed"].as_bool()) != Some(true);
        if final_job.state != JobState::Completed || missing || failed_check {
            let message = if final_job.state != JobState::Completed {
                final_job
                    .error_message
                    .unwrap_or_else(|| format!("step ended in state {}", final_job.state))
            } else if missing {
                "无法登记比对输出 / Missing registered alignment".into()
            } else {
                "文件结构检查未通过 / Structural check failed".into()
            };
            let state = if final_job.state == JobState::Cancelled {
                WorkflowState::Cancelled
            } else {
                WorkflowState::Failed
            };
            return finish_step(app, id, sid, state, None, Some(message)).await;
        }
        finish_step(app, id, sid, WorkflowState::Completed, out.clone(), None).await?;
        if let Some(oid) = out {
            current_input = Some(oid);
        }
        emit_wf(app, id).await;
    }
    let wid = id.to_owned();
    app.db
        .call(move |c| {
            let tx = c.transaction().map_err(AppError::internal)?;
            let wf = store::get(&tx, &wid)?.ok_or_else(AppError::not_found)?;
            if wf.state != WorkflowState::Running {
                return Ok(());
            }
            if wf.steps.is_empty() || wf.steps.iter().any(|s| s.state != WorkflowState::Completed) {
                return Err(AppError::new(ErrorCode::Conflict));
            }
            store::set_state(&tx, &wid, WorkflowState::Completed, None)?;
            tx.commit().map_err(AppError::internal)
        })
        .await
}

async fn finish_step(
    app: &App,
    id: &str,
    sid: i64,
    state: WorkflowState,
    output: Option<String>,
    message: Option<String>,
) -> AppResult<()> {
    let wid = id.to_owned();
    app.db
        .call(move |c| {
            let tx = c.transaction().map_err(AppError::internal)?;
            let wf = store::get(&tx, &wid)?.ok_or_else(AppError::not_found)?;
            if wf.state != WorkflowState::Running {
                return Ok(());
            }
            store::update_step(&tx, sid, state, None, output.as_deref(), message.as_deref())?;
            if state != WorkflowState::Completed {
                store::set_state(&tx, &wid, state, message.as_deref())?;
            }
            tx.commit().map_err(AppError::internal)
        })
        .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{AppConfig, Mode};
    use genome_core::{format::FileFormat, model::ProgressKind};
    use genome_storage::{files, jobs as queue};

    async fn offline_app(root: &std::path::Path) -> AppResult<Arc<App>> {
        let cfg = AppConfig {
            mode: Mode::Server,
            data_dir: root.join("data"),
            public_dir: root.join("public"),
            engine_dirs: vec![],
            allowed_roots: vec![],
            allow_private_downloads: false,
            platform_label: "test".into(),
            usage_optout_markers: vec![],
        };
        cfg.ensure_dirs()?;
        genome_storage::Db::open(&cfg.db_path())?.with(|c| genome_storage::settings::set(c, "offline", &true))?;
        App::start(cfg).await
    }

    fn workflow(input: Option<String>) -> NewWorkflow {
        NewWorkflow {
            template_id: crate::genome::TEMPLATE.into(),
            title: "QC".into(),
            input_file_id: input,
            output_dir: None,
            cleanup_intermediates: false,
            steps: ["realign", "stats"]
                .into_iter()
                .map(|tool| NewWorkflowStep {
                    tool_id: tool.into(),
                    label: tool.into(),
                    params: json!({}),
                })
                .collect(),
        }
    }

    #[tokio::test]
    async fn completed_child_with_missing_registration_never_advances_the_workflow() -> AppResult<()> {
        // Simulate resuming a previous run after registration was removed.
        // No tools are launched, only the synthetic metadata is inspected.
        let tmp = tempfile::tempdir()?;
        let app = offline_app(tmp.path()).await?;
        let path = app.cfg.public_dir.join("test.bam");
        std::fs::write(&path, b"fixture")?;
        let meta = path.metadata()?;
        let wf = app.db.with(|c| {
            let file = files::insert(
                c,
                &files::NewFile {
                    display_name: "test.bam".into(),
                    canonical_path: genome_core::paths::canonical(&path)?.to_string_lossy().into_owned(),
                    format: FileFormat::Bam,
                    format_version: None,
                    bgzf: false,
                    gvcf: false,
                    extension_mismatch: false,
                    byte_size: meta.len(),
                    mtime: crate::files::mtime(&meta),
                    header: None,
                    build_guess: None,
                    declared_depth: None,
                    declared_depth_source: None,
                    index_path: None,
                },
            )?;
            let wf = store::insert(c, &workflow(Some(file.id.clone())))?;
            let (job, _) = queue::enqueue(
                c,
                &queue::NewJob {
                    kind: JobKind::Realign,
                    title: "test".into(),
                    input_file_id: Some(file.id),
                    input_path: None,
                    output_path: None,
                    params: json!({}),
                    progress_kind: ProgressKind::Unsupported,
                    client_request_id: None,
                },
            )?;
            queue::transition(c, &job.id, JobState::Running, "running", None)?;
            queue::set_result(c, &job.id, &json!({"output_file_id":"missing"}))?;
            queue::transition(c, &job.id, JobState::Completed, "completed", None)?;
            store::update_step(c, wf.steps[0].id, WorkflowState::Pending, Some(&job.id), None, None)?;
            Ok(wf)
        })?;
        run(&app, &wf.id).await;
        let failed = get(&app, &wf.id).await?;
        assert_eq!(failed.state, WorkflowState::Failed);
        assert_eq!(failed.steps[0].state, WorkflowState::Failed);
        assert!(failed.steps[0].output_file_id.is_none());
        assert_eq!(failed.steps[1].state, WorkflowState::Pending);
        assert_eq!(jobs::list(&app, "all", 1, 10).await?.1, 1);
        app.stop().await;
        Ok(())
    }

    #[tokio::test]
    async fn cancelled_steps_stay_cancelled_and_failed_cancel_writes_roll_back() -> AppResult<()> {
        let tmp = tempfile::tempdir()?;
        let app = offline_app(tmp.path()).await?;
        let wf = app.db.with(|c| {
            let wf = store::insert(c, &workflow(None))?;
            store::set_state(c, &wf.id, WorkflowState::Running, None)?;
            store::update_step(c, wf.steps[0].id, WorkflowState::Running, None, None, None)?;
            c.execute_batch(
                "CREATE TEMP TRIGGER reject_cancel BEFORE UPDATE ON workflow_steps
                WHEN NEW.state='cancelled' BEGIN SELECT RAISE(ABORT,'simulated'); END;",
            )
            .unwrap();
            Ok(wf)
        })?;
        assert!(cancel(&app, &wf.id).await.is_err());
        assert_eq!(get(&app, &wf.id).await?.state, WorkflowState::Running);
        app.db.with(|c| {
            c.execute_batch("DROP TRIGGER reject_cancel")
                .map_err(AppError::internal)
        })?;
        cancel(&app, &wf.id).await?;
        finish_step(&app, &wf.id, wf.steps[0].id, WorkflowState::Completed, None, None).await?;
        run(&app, &wf.id).await;
        let cancelled = get(&app, &wf.id).await?;
        assert_eq!(cancelled.state, WorkflowState::Cancelled);
        assert_eq!(cancelled.steps[0].state, WorkflowState::Cancelled);
        assert_eq!(cancelled.steps[1].state, WorkflowState::Pending);
        assert_eq!(jobs::list(&app, "all", 1, 10).await?.1, 0);
        app.stop().await;
        Ok(())
    }
}
