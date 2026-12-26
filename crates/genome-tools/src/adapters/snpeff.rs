// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Viper-Boss and GenomeDock contributors

//! SnpEff variant annotation adapter (MIT, Tier 2 JVM via managed JRE 21).

use crate::adapter::{
    get_bool, get_str, is_safe_token, part_keep_ext, strip_genome_stem, AdapterContext, AdapterInput, ParamKind,
    ParamSpec, StagedOutput, ToolAdapter, ToolDescriptor, ToolExecutionPlan,
};
use crate::backend::{jvm_command, ToolTier};
use serde_json::{json, Value};

pub struct SnpeffAnnotate;

impl ToolAdapter for SnpeffAnnotate {
    fn descriptor(&self) -> ToolDescriptor {
        ToolDescriptor {
            id: "snpeff_annotate".into(),
            package_id: "snpeff".into(),
            name: "SnpEff Variant Annotation".into(),
            tier: ToolTier::Jvm,
            category: "annotate".into(),
            description_zh:
                "使用托管的 JRE 21 在本地离线为 VCF 添加基因名与突变影响（HIGH/MODERATE/LOW）注释，并生成 HTML 报告。"
                    .into(),
            description_en:
                "Local offline VCF gene and impact annotation via managed JRE 21, with HTML summary report.".into(),
            input_formats: vec!["vcf".into(), "vcf_gz".into()],
            second_input: None,
            output_summary_zh: "注释后 VCF + HTML 摘要报告".into(),
            output_summary_en: "Annotated VCF + HTML summary report".into(),
            produces_html_report: true,
            cost: "high".into(),
            params: vec![
                ParamSpec {
                    key: "genome_db".into(),
                    label_zh: "SnpEff 基因组数据库名".into(),
                    label_en: "SnpEff genome database".into(),
                    description_zh: Some("如 GRCh38.105 或 GRCh37.75（需先下载对应本地数据库）".into()),
                    description_en: Some("e.g. GRCh38.105 or GRCh37.75 (database must be installed locally)".into()),
                    kind: ParamKind::String,
                    required: true,
                    default: json!("GRCh38.105"),
                    min: None,
                    max: None,
                    options: vec![],
                    placeholder: Some("GRCh38.105".into()),
                },
                ParamSpec {
                    key: "canonical_only".into(),
                    label_zh: "仅使用规范转录本（-canon）".into(),
                    label_en: "Canonical transcripts only (-canon)".into(),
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
                    key: "no_flanking".into(),
                    label_zh: "跳过上下游区域注释（-no-upstream -no-downstream）".into(),
                    label_en: "Skip upstream/downstream annotations".into(),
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
        if !matches!(input.input_format.as_str(), "vcf" | "vcf_gz") {
            return Err("SnpEff requires VCF or VCF.gz input".into());
        }
        let db = get_str(params, "genome_db", "GRCh38.105").trim();
        if db.starts_with(['-', '.']) || db.contains("..") || !is_safe_token(db, 64) {
            return Err("invalid genome_db name (alphanumeric, _, -, . only)".into());
        }
        Ok(())
    }

    fn build_plan(
        &self,
        ctx: &AdapterContext,
        input: &AdapterInput,
        params: &Value,
    ) -> Result<ToolExecutionPlan, String> {
        let java = ctx
            .java_path
            .as_deref()
            .ok_or_else(|| "JRE 21 is required to run SnpEff".to_string())?;
        let db = get_str(params, "genome_db", "GRCh38.105").trim();
        let stem = strip_genome_stem(&input.input_name);
        let vcf_name = format!("{stem}.snpeff.vcf");
        let vcf_part = part_keep_ext(&input.output_dir, &input.job_short_id, &vcf_name);
        let vcf_final = input.output_dir.join(&vcf_name);

        let html_name = format!("{stem}.snpeff.html");
        let html_part = part_keep_ext(&input.output_dir, &input.job_short_id, &html_name);
        let html_final = input.output_dir.join(&html_name);

        let mut cmd = jvm_command(java, &ctx.engine_path, ctx.max_jvm_heap_mb).args(["ann", "-noDownload", "-noLog"]);
        if get_bool(params, "canonical_only", true) {
            cmd = cmd.arg("-canon");
        }
        if get_bool(params, "no_flanking", false) {
            cmd = cmd.args(["-no-upstream", "-no-downstream"]);
        }
        cmd = cmd
            .arg("-stats")
            .arg(&html_part)
            .arg(db)
            .arg(&input.input_path)
            .stdout_to(&vcf_part);

        let staged_outputs = vec![
            StagedOutput {
                part_path: vcf_part,
                final_path: vcf_final,
                register_file: true,
                is_html_report: false,
                label: "Annotated VCF".into(),
            },
            StagedOutput {
                part_path: html_part,
                final_path: html_final,
                register_file: false,
                is_html_report: true,
                label: format!("SnpEff Report · {stem}"),
            },
        ];
        Ok(ToolExecutionPlan {
            commands: vec![cmd],
            staged_outputs,
            temp_paths: vec![],
            progress_input: Some(input.input_path.clone()),
            note_zh: Some("所有变异注释都在本地 JRE 中离线完成，不上传任何基因数据。".into()),
            note_en: Some("All annotation runs offline in your local JRE; no genome data is uploaded.".into()),
        })
    }

    fn parse_output(&self, _stdout: &[u8], stderr_tail: &[String], plan: &ToolExecutionPlan) -> Value {
        json!({
            "outputs": plan.staged_outputs.iter().map(|s| s.final_path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()).collect::<Vec<_>>(),
            "messages": stderr_tail,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn validates_db_name_and_builds_jvm_plan() {
        let a = SnpeffAnnotate;
        let inp = AdapterInput {
            input_path: PathBuf::from("/d/s.vcf.gz"),
            input_name: "s.vcf.gz".into(),
            input_format: "vcf_gz".into(),
            second_input_path: None,
            second_input_name: None,
            output_dir: PathBuf::from("/out"),
            job_short_id: "deadbeef".into(),
            threads: 2,
        };
        let ctx = AdapterContext {
            engine_path: PathBuf::from("/e/snpEff.jar"),
            java_path: Some(PathBuf::from("/e/java")),
            max_jvm_heap_mb: 4096,
        };
        assert!(a.validate(&inp, &json!({"genome_db": "../evil"})).is_err());
        assert!(a.validate(&inp, &json!({"genome_db": "GRCh38.105"})).is_ok());
        let p = a.build_plan(&ctx, &inp, &json!({"genome_db": "GRCh38.105"})).unwrap();
        assert!(p.commands[0].args.iter().any(|x| x == "-Xmx4096m"));
        assert!(p.commands[0].stdout_file.is_some());
        assert!(p.staged_outputs.iter().any(|o| o.is_html_report));
    }
}
