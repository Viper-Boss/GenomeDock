// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Viper-Boss and GenomeDock contributors

//! fastp FASTQ QC/filtering adapter (MIT). Generates cleaned FASTQ + interactive HTML report.

use crate::adapter::{
    get_bool, get_u64, part_keep_ext, strip_genome_stem, AdapterContext, AdapterInput, ParamKind, ParamSpec,
    SecondInputSpec, StagedOutput, ToolAdapter, ToolDescriptor, ToolExecutionPlan,
};
use crate::backend::ToolTier;
use crate::runner::ToolCommand;
use serde_json::{json, Value};

pub struct FastpQc;

impl ToolAdapter for FastpQc {
    fn descriptor(&self) -> ToolDescriptor {
        ToolDescriptor {
            id: "fastp_qc".into(),
            package_id: "fastp".into(),
            name: "fastp FASTQ QC & Filter".into(),
            tier: ToolTier::Native,
            category: "qc".into(),
            description_zh: "FASTQ 自动去接头、低质量过滤，并生成可交互单文件 HTML 质控报告。".into(),
            description_en: "FASTQ adapter trimming, quality filtering and interactive single-file HTML QC report."
                .into(),
            input_formats: vec!["fastq".into(), "fastq_gz".into()],
            second_input: Some(SecondInputSpec {
                label_zh: "R2 配对文件（可选，双端测序）".into(),
                label_en: "R2 mate file (optional, paired-end)".into(),
                formats: vec!["fastq".into(), "fastq_gz".into()],
                required: false,
            }),
            output_summary_zh: "质控后 FASTQ.gz + HTML 交互质控报告 + JSON 摘要".into(),
            output_summary_en: "Cleaned FASTQ.gz + HTML QC report + JSON summary".into(),
            produces_html_report: true,
            cost: "high".into(),
            params: vec![
                ParamSpec {
                    key: "qualified_quality_phred".into(),
                    label_zh: "最低碱基质量值 (Q)".into(),
                    label_en: "Minimum base quality (Q)".into(),
                    description_zh: None,
                    description_en: None,
                    kind: ParamKind::Integer,
                    required: false,
                    default: json!(15),
                    min: Some(0.0),
                    max: Some(40.0),
                    options: vec![],
                    placeholder: None,
                },
                ParamSpec {
                    key: "length_required".into(),
                    label_zh: "最短保留读长 (bp)".into(),
                    label_en: "Minimum read length (bp)".into(),
                    description_zh: None,
                    description_en: None,
                    kind: ParamKind::Integer,
                    required: false,
                    default: json!(30),
                    min: Some(1.0),
                    max: Some(10000.0),
                    options: vec![],
                    placeholder: None,
                },
                ParamSpec {
                    key: "dedup".into(),
                    label_zh: "去除重复读段（--dedup）".into(),
                    label_en: "Deduplicate reads (--dedup)".into(),
                    description_zh: None,
                    description_en: None,
                    kind: ParamKind::Boolean,
                    required: false,
                    default: json!(false),
                    min: None,
                    max: None,
                    options: vec![],
                    placeholder: None,
                },
            ],
        }
    }

    fn validate(&self, input: &AdapterInput, params: &Value) -> Result<(), String> {
        if !matches!(input.input_format.as_str(), "fastq" | "fastq_gz") {
            return Err("fastp requires FASTQ or FASTQ.gz input".into());
        }
        let q = get_u64(params, "qualified_quality_phred", 15);
        if q > 40 {
            return Err("qualified_quality_phred must be 0–40".into());
        }
        let l = get_u64(params, "length_required", 30);
        if !(1..=10000).contains(&l) {
            return Err("length_required must be 1–10000".into());
        }
        Ok(())
    }

    fn build_plan(
        &self,
        ctx: &AdapterContext,
        input: &AdapterInput,
        params: &Value,
    ) -> Result<ToolExecutionPlan, String> {
        let stem = strip_genome_stem(&input.input_name);
        let r1_name = format!("{stem}.clean.fastq.gz");
        let r1_part = part_keep_ext(&input.output_dir, &input.job_short_id, &r1_name);
        let r1_final = input.output_dir.join(&r1_name);

        let html_name = format!("{stem}.fastp.html");
        let html_part = part_keep_ext(&input.output_dir, &input.job_short_id, &html_name);
        let html_final = input.output_dir.join(&html_name);

        let json_name = format!("{stem}.fastp.json");
        let json_part = part_keep_ext(&input.output_dir, &input.job_short_id, &json_name);
        let json_final = input.output_dir.join(&json_name);

        let mut cmd = ToolCommand::new(&ctx.engine_path)
            .arg("-i")
            .arg(&input.input_path)
            .arg("-o")
            .arg(&r1_part);

        let mut staged_outputs = vec![StagedOutput {
            part_path: r1_part,
            final_path: r1_final,
            register_file: true,
            is_html_report: false,
            label: "Cleaned R1".into(),
        }];

        if let (Some(r2_in), Some(r2_in_name)) = (&input.second_input_path, &input.second_input_name) {
            let r2_stem = strip_genome_stem(r2_in_name);
            let r2_name = format!("{r2_stem}.clean.fastq.gz");
            let r2_part = part_keep_ext(&input.output_dir, &input.job_short_id, &r2_name);
            let r2_final = input.output_dir.join(&r2_name);
            cmd = cmd
                .arg("-I")
                .arg(r2_in)
                .arg("-O")
                .arg(&r2_part)
                .arg("--detect_adapter_for_pe");
            staged_outputs.push(StagedOutput {
                part_path: r2_part,
                final_path: r2_final,
                register_file: true,
                is_html_report: false,
                label: "Cleaned R2".into(),
            });
        }

        cmd = cmd
            .arg("-h")
            .arg(&html_part)
            .arg("-j")
            .arg(&json_part)
            .args(["-w", &input.threads.clamp(1, 16).to_string()])
            .args(["-q", &get_u64(params, "qualified_quality_phred", 15).to_string()])
            .args(["-l", &get_u64(params, "length_required", 30).to_string()]);
        if get_bool(params, "dedup", false) {
            cmd = cmd.arg("--dedup");
        }

        staged_outputs.push(StagedOutput {
            part_path: html_part,
            final_path: html_final,
            register_file: false,
            is_html_report: true,
            label: format!("fastp QC Report · {stem}"),
        });
        staged_outputs.push(StagedOutput {
            part_path: json_part,
            final_path: json_final,
            register_file: false,
            is_html_report: false,
            label: "fastp JSON summary".into(),
        });

        Ok(ToolExecutionPlan {
            commands: vec![cmd],
            staged_outputs,
            temp_paths: vec![],
            progress_input: Some(input.input_path.clone()),
            note_zh: None,
            note_en: None,
        })
    }

    fn parse_output(&self, _stdout: &[u8], _stderr_tail: &[String], plan: &ToolExecutionPlan) -> Value {
        let summary = plan
            .staged_outputs
            .iter()
            .find(|o| o.final_path.extension().and_then(|e| e.to_str()) == Some("json"))
            .and_then(|o| {
                std::fs::read_to_string(&o.final_path)
                    .ok()
                    .or_else(|| std::fs::read_to_string(&o.part_path).ok())
            })
            .and_then(|t| serde_json::from_str::<Value>(&t).ok())
            .and_then(|v| v.get("summary").cloned());
        json!({ "summary": summary })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn builds_paired_fastp_plan() {
        let a = FastpQc;
        let inp = AdapterInput {
            input_path: PathBuf::from("/d/s_R1.fastq.gz"),
            input_name: "s_R1.fastq.gz".into(),
            input_format: "fastq_gz".into(),
            second_input_path: Some(PathBuf::from("/d/s_R2.fastq.gz")),
            second_input_name: Some("s_R2.fastq.gz".into()),
            output_dir: PathBuf::from("/out"),
            job_short_id: "11223344".into(),
            threads: 4,
        };
        let ctx = AdapterContext {
            engine_path: PathBuf::from("fastp"),
            java_path: None,
            max_jvm_heap_mb: 2048,
        };
        a.validate(&inp, &json!({"qualified_quality_phred": 20})).unwrap();
        assert!(a.validate(&inp, &json!({"qualified_quality_phred": 99})).is_err());
        let p = a.build_plan(&ctx, &inp, &json!({"dedup": true})).unwrap();
        assert!(p.commands[0].args.iter().any(|x| x == "--detect_adapter_for_pe"));
        assert!(p.commands[0].args.iter().any(|x| x == "--dedup"));
        assert!(p.staged_outputs.iter().any(|o| o.is_html_report));
    }
}
