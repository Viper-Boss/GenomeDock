// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Viper-Boss and GenomeDock contributors

//! SeqKit `stats` adapter (MIT, native Win64/Linux/macOS single binary).

use crate::adapter::{
    get_bool, AdapterContext, AdapterInput, ParamKind, ParamSpec, ToolAdapter, ToolDescriptor, ToolExecutionPlan,
};
use crate::backend::ToolTier;
use crate::runner::ToolCommand;
use serde_json::{json, Value};

pub struct SeqkitStats;

impl ToolAdapter for SeqkitStats {
    fn descriptor(&self) -> ToolDescriptor {
        ToolDescriptor {
            id: "seqkit_stats".into(),
            package_id: "seqkit".into(),
            name: "SeqKit Stats".into(),
            tier: ToolTier::Native,
            category: "qc".into(),
            description_zh: "快速统计 FASTA / FASTQ 序列数、总碱基数、N50、GC% 和 Q20/Q30。".into(),
            description_en: "Fast FASTA/FASTQ statistics: read count, total bases, N50, GC% and Q20/Q30.".into(),
            input_formats: vec!["fastq".into(), "fastq_gz".into(), "fasta".into(), "fasta_gz".into()],
            second_input: None,
            output_summary_zh: "结构化 JSON 统计表（不复制原文件）".into(),
            output_summary_en: "Structured JSON statistics table (no copy)".into(),
            produces_html_report: false,
            cost: "low".into(),
            params: vec![ParamSpec {
                key: "all_metrics".into(),
                label_zh: "计算全部指标（Q20/Q30/N50/GC）".into(),
                label_en: "All metrics (Q20/Q30/N50/GC)".into(),
                description_zh: Some("包含四分位长度、Q20、Q30、N50 与 GC 含量".into()),
                description_en: Some("Includes quartiles, Q20, Q30, N50 and GC%".into()),
                kind: ParamKind::Boolean,
                required: false,
                default: json!(true),
                min: None,
                max: None,
                options: vec![],
                placeholder: None,
            }],
        }
    }

    fn validate(&self, input: &AdapterInput, _params: &Value) -> Result<(), String> {
        if !matches!(input.input_format.as_str(), "fastq" | "fastq_gz" | "fasta" | "fasta_gz") {
            return Err(format!("SeqKit stats does not support format {}", input.input_format));
        }
        Ok(())
    }

    fn build_plan(
        &self,
        ctx: &AdapterContext,
        input: &AdapterInput,
        params: &Value,
    ) -> Result<ToolExecutionPlan, String> {
        let mut cmd = ToolCommand::new(&ctx.engine_path)
            .arg("stats")
            .arg("-T")
            .args(["-j", &input.threads.max(1).to_string()]);
        if get_bool(params, "all_metrics", true) {
            cmd = cmd.arg("-a");
        }
        cmd = cmd.arg(&input.input_path);
        Ok(ToolExecutionPlan {
            commands: vec![cmd],
            staged_outputs: vec![],
            temp_paths: vec![],
            progress_input: Some(input.input_path.clone()),
            note_zh: None,
            note_en: None,
        })
    }

    fn parse_output(&self, stdout: &[u8], _stderr_tail: &[String], _plan: &ToolExecutionPlan) -> Value {
        let text = String::from_utf8_lossy(stdout);
        let mut lines = text.lines().filter(|l| !l.trim().is_empty());
        let Some(header_line) = lines.next() else {
            return json!({"raw": text.trim()});
        };
        let headers: Vec<&str> = header_line.split('\t').collect();
        let mut rows = Vec::new();
        for line in lines {
            let cols: Vec<&str> = line.split('\t').collect();
            let mut obj = serde_json::Map::new();
            for (h, v) in headers.iter().zip(cols.iter()) {
                if *h == "file" {
                    continue;
                }
                let val = v
                    .replace(',', "")
                    .parse::<f64>()
                    .map(Value::from)
                    .unwrap_or_else(|_| Value::String(v.to_string()));
                obj.insert((*h).to_string(), val);
            }
            rows.push(Value::Object(obj));
        }
        json!({"rows": rows})
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn builds_and_parses_seqkit_stats() {
        let a = SeqkitStats;
        let inp = AdapterInput {
            input_path: PathBuf::from("/d/r1.fastq.gz"),
            input_name: "r1.fastq.gz".into(),
            input_format: "fastq_gz".into(),
            second_input_path: None,
            second_input_name: None,
            output_dir: PathBuf::from("/d"),
            job_short_id: "12345678".into(),
            threads: 4,
        };
        let ctx = AdapterContext {
            engine_path: PathBuf::from("seqkit"),
            java_path: None,
            max_jvm_heap_mb: 2048,
        };
        a.validate(&inp, &json!({})).unwrap();
        let plan = a.build_plan(&ctx, &inp, &json!({"all_metrics": true})).unwrap();
        assert!(plan.commands[0].args.iter().any(|x| x == "-a"));
        let parsed = a.parse_output(
            b"file\tformat\ttype\tnum_seqs\tsum_len\tGC(%)\n/d/r1.fastq.gz\tFASTQ\tDNA\t1000\t150000\t42.5\n",
            &[],
            &plan,
        );
        assert_eq!(parsed["rows"][0]["num_seqs"], 1000.0);
        assert_eq!(parsed["rows"][0]["GC(%)"], 42.5);
        assert!(parsed["rows"][0].get("file").is_none());
    }
}
