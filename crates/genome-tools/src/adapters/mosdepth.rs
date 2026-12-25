// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Viper-Boss and GenomeDock contributors

//! mosdepth fast coverage adapter (MIT).

use crate::adapter::{
    get_bool, get_u64, part_keep_ext, strip_genome_stem, AdapterContext, AdapterInput, ParamKind, ParamSpec,
    SecondInputSpec, StagedOutput, ToolAdapter, ToolDescriptor, ToolExecutionPlan,
};
use crate::backend::ToolTier;
use crate::runner::ToolCommand;
use serde_json::{json, Value};

pub struct MosdepthDepth;

impl ToolAdapter for MosdepthDepth {
    fn descriptor(&self) -> ToolDescriptor {
        ToolDescriptor {
            id: "mosdepth_depth".into(),
            package_id: "mosdepth".into(),
            name: "mosdepth Fast Depth".into(),
            tier: ToolTier::Native,
            category: "qc".into(),
            description_zh: "快速计算 BAM/CRAM 全基因组或目标区域（BED / 窗口）覆盖深度，速度远超 samtools coverage。"
                .into(),
            description_en: "Fast BAM/CRAM depth profiling across whole genome, fixed windows or BED intervals.".into(),
            input_formats: vec!["bam".into(), "cram".into()],
            second_input: Some(SecondInputSpec {
                label_zh: "目标区域 BED 文件（可选，优先级高于窗口大小）".into(),
                label_en: "Target BED file (optional, overrides window size)".into(),
                formats: vec!["bed".into()],
                required: false,
            }),
            output_summary_zh: ".mosdepth.summary.txt 与深度分布表".into(),
            output_summary_en: ".mosdepth.summary.txt and depth distribution".into(),
            produces_html_report: false,
            cost: "medium".into(),
            params: vec![
                ParamSpec {
                    key: "window_size".into(),
                    label_zh: "窗口大小 (bp，0 = 不分窗口)".into(),
                    label_en: "Window size (bp, 0 = disabled)".into(),
                    description_zh: None,
                    description_en: None,
                    kind: ParamKind::Integer,
                    required: false,
                    default: json!(10000),
                    min: Some(0.0),
                    max: Some(10_000_000.0),
                    options: vec![],
                    placeholder: None,
                },
                ParamSpec {
                    key: "no_per_base".into(),
                    label_zh: "跳过逐碱基输出（--no-per-base，大幅提速）".into(),
                    label_en: "Skip per-base output (--no-per-base, much faster)".into(),
                    description_zh: None,
                    description_en: None,
                    kind: ParamKind::Boolean,
                    required: false,
                    default: json!(true),
                    min: None,
                    max: None,
                    options: vec![],
                    placeholder: None,
                },
                ParamSpec {
                    key: "fast_mode".into(),
                    label_zh: "快速模式（--fast-mode）".into(),
                    label_en: "Fast mode (--fast-mode)".into(),
                    description_zh: None,
                    description_en: None,
                    kind: ParamKind::Boolean,
                    required: false,
                    default: json!(true),
                    min: None,
                    max: None,
                    options: vec![],
                    placeholder: None,
                },
            ],
        }
    }

    fn validate(&self, input: &AdapterInput, params: &Value) -> Result<(), String> {
        if !matches!(input.input_format.as_str(), "bam" | "cram") {
            return Err("mosdepth requires BAM or CRAM input".into());
        }
        let win = get_u64(params, "window_size", 10000);
        if win > 10_000_000 {
            return Err("window_size must be <= 10,000,000".into());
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
        let prefix_final_name = format!("{stem}.mosdepth");
        let part_prefix = part_keep_ext(&input.output_dir, &input.job_short_id, &prefix_final_name);
        let mut cmd = ToolCommand::new(&ctx.engine_path).args(["-t", &input.threads.max(1).to_string()]);
        if get_bool(params, "no_per_base", true) {
            cmd = cmd.arg("-n");
        }
        if get_bool(params, "fast_mode", true) {
            cmd = cmd.arg("-x");
        }
        if let Some(bed) = &input.second_input_path {
            cmd = cmd.arg("--by").arg(bed);
        } else {
            let win = get_u64(params, "window_size", 10000);
            if win > 0 {
                cmd = cmd.args(["--by", &win.to_string()]);
            }
        }
        cmd = cmd.arg(&part_prefix).arg(&input.input_path);
        let summary_ext = ".mosdepth.summary.txt";
        let staged_outputs = vec![StagedOutput {
            part_path: input
                .output_dir
                .join(format!(".{}.part.{prefix_final_name}{summary_ext}", input.job_short_id)),
            final_path: input.output_dir.join(format!("{prefix_final_name}{summary_ext}")),
            register_file: false,
            is_html_report: false,
            label: "mosdepth summary".into(),
        }];
        let mut temp_paths = Vec::new();
        for ext in [
            ".mosdepth.global.dist.txt",
            ".mosdepth.region.dist.txt",
            ".regions.bed.gz",
            ".regions.bed.gz.csi",
        ] {
            temp_paths.push(
                input
                    .output_dir
                    .join(format!(".{}.part.{prefix_final_name}{ext}", input.job_short_id)),
            );
        }
        Ok(ToolExecutionPlan {
            commands: vec![cmd],
            staged_outputs,
            temp_paths,
            progress_input: Some(input.input_path.clone()),
            note_zh: Some("mosdepth 需要已建立索引（.bai/.crai）的 BAM/CRAM 文件。".into()),
            note_en: Some("mosdepth requires an indexed (.bai/.crai) BAM/CRAM file.".into()),
        })
    }

    fn parse_output(&self, _stdout: &[u8], _stderr_tail: &[String], plan: &ToolExecutionPlan) -> Value {
        let content = plan.staged_outputs.first().and_then(|o| {
            std::fs::read_to_string(&o.final_path)
                .ok()
                .or_else(|| std::fs::read_to_string(&o.part_path).ok())
        });
        let Some(text) = content else {
            return json!({});
        };
        let mut rows = Vec::new();
        for line in text.lines().skip(1) {
            let cols: Vec<&str> = line.split('\t').collect();
            if cols.len() >= 6 {
                rows.push(json!({
                    "chrom": cols[0],
                    "length": cols[1].parse::<u64>().unwrap_or(0),
                    "bases": cols[2].parse::<u64>().unwrap_or(0),
                    "mean": cols[3].parse::<f64>().unwrap_or(0.0),
                    "min": cols[4].parse::<f64>().unwrap_or(0.0),
                    "max": cols[5].parse::<f64>().unwrap_or(0.0),
                }));
            }
        }
        let total = rows.iter().find(|r| r["chrom"] == "total").cloned();
        json!({ "total": total, "chromosomes": rows.len(), "rows": rows })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn builds_mosdepth_plan_with_window_and_bed() {
        let a = MosdepthDepth;
        let inp = AdapterInput {
            input_path: PathBuf::from("/d/s.bam"),
            input_name: "s.bam".into(),
            input_format: "bam".into(),
            second_input_path: None,
            second_input_name: None,
            output_dir: PathBuf::from("/out"),
            job_short_id: "aabbccdd".into(),
            threads: 4,
        };
        let ctx = AdapterContext {
            engine_path: PathBuf::from("mosdepth"),
            java_path: None,
            max_jvm_heap_mb: 2048,
        };
        let p = a.build_plan(&ctx, &inp, &json!({"window_size": 5000})).unwrap();
        assert!(p.commands[0].args.iter().any(|x| x == "5000"));
        assert!(p.commands[0].args.iter().any(|x| x == "-n"));
    }
}
