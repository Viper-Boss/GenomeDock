// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Viper-Boss and GenomeDock contributors

//! PLINK 2 export/filter adapter (GPL-3.0, native Win64/Linux/macOS binary).
//! Primary personal-WGS use case: convert VCF/VCF.gz to 23andMe, BED or PGEN.

use crate::adapter::{
    get_bool, get_f64, get_str, part_keep_ext, strip_genome_stem, AdapterContext, AdapterInput, ParamKind, ParamSpec,
    SelectOption, StagedOutput, ToolAdapter, ToolDescriptor, ToolExecutionPlan,
};
use crate::backend::ToolTier;
use crate::runner::ToolCommand;
use serde_json::{json, Value};

pub struct Plink2Export;

impl ToolAdapter for Plink2Export {
    fn descriptor(&self) -> ToolDescriptor {
        ToolDescriptor {
            id: "plink2_export".into(),
            package_id: "plink2".into(),
            name: "PLINK 2 Export & Filter".into(),
            tier: ToolTier::Native,
            category: "convert".into(),
            description_zh: "将 VCF / VCF.gz 转换为 23andMe 芯片格式、PLINK BED/PGEN 二进制格式或过滤后的 VCF.gz。"
                .into(),
            description_en: "Convert VCF/VCF.gz to 23andMe, PLINK BED/PGEN binary format, or filtered VCF.gz.".into(),
            input_formats: vec!["vcf".into(), "vcf_gz".into()],
            second_input: None,
            output_summary_zh: ".txt (23andMe) / .bed+.bim+.fam / .pgen+.pvar+.psam / .vcf.gz".into(),
            output_summary_en: ".txt (23andMe) / .bed+.bim+.fam / .pgen+.pvar+.psam / .vcf.gz".into(),
            produces_html_report: false,
            cost: "medium".into(),
            params: vec![
                ParamSpec {
                    key: "export_format".into(),
                    label_zh: "输出格式".into(),
                    label_en: "Output format".into(),
                    description_zh: Some("23andMe 适合导入第三方家系/健康研究平台".into()),
                    description_en: Some("23andMe is widely accepted by consumer genealogy tools".into()),
                    kind: ParamKind::Select,
                    required: true,
                    default: json!("23andme"),
                    min: None,
                    max: None,
                    options: vec![
                        SelectOption {
                            value: "23andme".into(),
                            label_zh: "23andMe 文本格式 (.txt)".into(),
                            label_en: "23andMe text (.txt)".into(),
                        },
                        SelectOption {
                            value: "bed".into(),
                            label_zh: "PLINK 1 二进制 (.bed/.bim/.fam)".into(),
                            label_en: "PLINK 1 binary (.bed/.bim/.fam)".into(),
                        },
                        SelectOption {
                            value: "pgen".into(),
                            label_zh: "PLINK 2 二进制 (.pgen/.pvar/.psam)".into(),
                            label_en: "PLINK 2 binary (.pgen/.pvar/.psam)".into(),
                        },
                        SelectOption {
                            value: "vcf".into(),
                            label_zh: "过滤后 BGZF VCF (.vcf.gz)".into(),
                            label_en: "Filtered BGZF VCF (.vcf.gz)".into(),
                        },
                    ],
                    placeholder: None,
                },
                ParamSpec {
                    key: "snps_only".into(),
                    label_zh: "仅保留标准 ACGT SNP".into(),
                    label_en: "Keep ACGT SNPs only".into(),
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
                    key: "biallelic_only".into(),
                    label_zh: "仅保留双等位位点（--max-alleles 2）".into(),
                    label_en: "Biallelic sites only (--max-alleles 2)".into(),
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
                    key: "allow_extra_chr".into(),
                    label_zh: "允许非标准染色体名（如 chrUn / alt）".into(),
                    label_en: "Allow extra chromosome names".into(),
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
                    key: "min_maf".into(),
                    label_zh: "最小等位基因频率 MAF（0 = 不过滤）".into(),
                    label_en: "Minimum MAF (0 = disabled)".into(),
                    description_zh: None,
                    description_en: None,
                    kind: ParamKind::Number,
                    required: false,
                    default: json!(0.0),
                    min: Some(0.0),
                    max: Some(0.5),
                    options: vec![],
                    placeholder: None,
                },
            ],
        }
    }

    fn validate(&self, input: &AdapterInput, params: &Value) -> Result<(), String> {
        if !matches!(input.input_format.as_str(), "vcf" | "vcf_gz") {
            return Err("PLINK 2 export requires VCF or VCF.gz input".into());
        }
        let fmt = get_str(params, "export_format", "23andme");
        if !matches!(fmt, "23andme" | "bed" | "pgen" | "vcf") {
            return Err(format!("unsupported export_format: {fmt}"));
        }
        let maf = get_f64(params, "min_maf", 0.0);
        if !maf.is_finite() || !(0.0..=0.5).contains(&maf) {
            return Err("min_maf must be between 0 and 0.5".into());
        }
        Ok(())
    }

    fn build_plan(
        &self,
        ctx: &AdapterContext,
        input: &AdapterInput,
        params: &Value,
    ) -> Result<ToolExecutionPlan, String> {
        let fmt = get_str(params, "export_format", "23andme");
        let stem = strip_genome_stem(&input.input_name);
        let final_base = format!("{stem}.plink2");
        let part_prefix = part_keep_ext(&input.output_dir, &input.job_short_id, &final_base);
        let mut cmd = ToolCommand::new(&ctx.engine_path)
            .arg("--vcf")
            .arg(&input.input_path)
            .args(["--threads", &input.threads.max(1).to_string()]);
        if get_bool(params, "snps_only", true) {
            cmd = cmd.args(["--snps-only", "just-acgt"]);
        }
        if get_bool(params, "biallelic_only", true) {
            cmd = cmd.args(["--max-alleles", "2"]);
        }
        if get_bool(params, "allow_extra_chr", true) {
            cmd = cmd.arg("--allow-extra-chr");
        }
        let maf = get_f64(params, "min_maf", 0.0);
        if maf > 0.0 {
            cmd = cmd.args(["--maf", &format!("{maf}")]);
        }
        let (flags, exts): (Vec<&str>, Vec<(&str, bool)>) = match fmt {
            "23andme" => (vec!["--export", "23andme"], vec![(".txt", false)]),
            "bed" => (
                vec!["--make-bed"],
                vec![(".bed", false), (".bim", false), (".fam", false)],
            ),
            "pgen" => (
                vec!["--make-pgen"],
                vec![(".pgen", false), (".pvar", false), (".psam", false)],
            ),
            _ => (vec!["--export", "vcf", "bgz"], vec![(".vcf.gz", true)]),
        };
        cmd = cmd.args(flags).arg("--out").arg(&part_prefix);
        let staged_outputs = exts
            .into_iter()
            .map(|(ext, reg)| StagedOutput {
                part_path: input
                    .output_dir
                    .join(format!(".{}.part.{final_base}{ext}", input.job_short_id)),
                final_path: input.output_dir.join(format!("{final_base}{ext}")),
                register_file: reg,
                is_html_report: false,
                label: format!("PLINK 2 {fmt}"),
            })
            .collect();
        let temp_paths = vec![input
            .output_dir
            .join(format!(".{}.part.{final_base}.log", input.job_short_id))];
        Ok(ToolExecutionPlan {
            commands: vec![cmd],
            staged_outputs,
            temp_paths,
            progress_input: Some(input.input_path.clone()),
            note_zh: Some("23andMe 等导出格式仅用于个人数据转换，不用于医疗诊断。".into()),
            note_en: Some("Exported formats are for personal data conversion only, not medical diagnosis.".into()),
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
    fn validates_and_builds_23andme_export() {
        let a = Plink2Export;
        let inp = AdapterInput {
            input_path: PathBuf::from("/d/s.vcf.gz"),
            input_name: "s.vcf.gz".into(),
            input_format: "vcf_gz".into(),
            second_input_path: None,
            second_input_name: None,
            output_dir: PathBuf::from("/out"),
            job_short_id: "abcdef12".into(),
            threads: 4,
        };
        let ctx = AdapterContext {
            engine_path: PathBuf::from("plink2"),
            java_path: None,
            max_jvm_heap_mb: 2048,
        };
        assert!(a.validate(&inp, &json!({"export_format": "evil"})).is_err());
        assert!(a.validate(&inp, &json!({"min_maf": 0.9})).is_err());
        let p = a.build_plan(&ctx, &inp, &json!({"export_format": "23andme"})).unwrap();
        assert!(p.commands[0].args.iter().any(|x| x == "23andme"));
        assert_eq!(p.staged_outputs.len(), 1);
        assert!(p.staged_outputs[0].final_path.ends_with("s.plink2.txt"));
    }
}
