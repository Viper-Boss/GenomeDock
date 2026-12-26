// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Viper-Boss and GenomeDock contributors

//! Schema-driven `ToolAdapter` plugin framework. Each external bioinformatics
//! tool lives in its own module under `adapters/`, declaring its inputs,
//! parameters, staged outputs and structured output parser.

use crate::backend::ToolTier;
use crate::runner::ToolCommand;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ParamKind {
    Boolean,
    Integer,
    Number,
    String,
    Select,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SelectOption {
    pub value: String,
    pub label_zh: String,
    pub label_en: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ParamSpec {
    pub key: String,
    pub label_zh: String,
    pub label_en: String,
    pub description_zh: Option<String>,
    pub description_en: Option<String>,
    pub kind: ParamKind,
    pub required: bool,
    pub default: Value,
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub options: Vec<SelectOption>,
    pub placeholder: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SecondInputSpec {
    pub label_zh: String,
    pub label_en: String,
    pub formats: Vec<String>,
    pub required: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolDescriptor {
    pub id: String,
    pub package_id: String,
    pub name: String,
    pub tier: ToolTier,
    pub category: String,
    pub description_zh: String,
    pub description_en: String,
    pub input_formats: Vec<String>,
    pub second_input: Option<SecondInputSpec>,
    pub output_summary_zh: String,
    pub output_summary_en: String,
    pub produces_html_report: bool,
    pub cost: String,
    pub params: Vec<ParamSpec>,
}

#[derive(Debug, Clone)]
pub struct StagedOutput {
    pub part_path: PathBuf,
    pub final_path: PathBuf,
    /// When true, the finalized file is registered in the `files` registry.
    pub register_file: bool,
    /// When true, the finalized file is registered in `job_reports` as an HTML report.
    pub is_html_report: bool,
    pub label: String,
}

#[derive(Debug, Clone)]
pub struct ToolExecutionPlan {
    pub commands: Vec<ToolCommand>,
    pub staged_outputs: Vec<StagedOutput>,
    /// Temporary prefix files (e.g. `plink2 --out <prefix>` or `mosdepth <prefix>`)
    /// mapped from `(part_path, final_path)` after execution if names are determined dynamically.
    pub temp_paths: Vec<PathBuf>,
    pub progress_input: Option<PathBuf>,
    pub note_zh: Option<String>,
    pub note_en: Option<String>,
}

pub struct AdapterInput {
    pub input_path: PathBuf,
    pub input_name: String,
    pub input_format: String,
    pub second_input_path: Option<PathBuf>,
    pub second_input_name: Option<String>,
    pub output_dir: PathBuf,
    pub job_short_id: String,
    pub threads: u32,
}

pub struct AdapterContext {
    pub engine_path: PathBuf,
    /// Optional JVM executable for `ToolTier::Jvm` adapters.
    pub java_path: Option<PathBuf>,
    pub max_jvm_heap_mb: u64,
}

pub trait ToolAdapter: Send + Sync {
    fn descriptor(&self) -> ToolDescriptor;
    fn validate(&self, input: &AdapterInput, params: &Value) -> Result<(), String>;
    fn build_plan(
        &self,
        ctx: &AdapterContext,
        input: &AdapterInput,
        params: &Value,
    ) -> Result<ToolExecutionPlan, String>;
    fn parse_output(&self, stdout: &[u8], stderr_tail: &[String], plan: &ToolExecutionPlan) -> Value;
}

pub struct AdapterRegistry {
    adapters: HashMap<String, Arc<dyn ToolAdapter>>,
    order: Vec<String>,
}

impl AdapterRegistry {
    pub fn with_builtins() -> Self {
        let mut reg = Self {
            adapters: HashMap::new(),
            order: Vec::new(),
        };
        for a in crate::adapters::builtins() {
            let id = a.descriptor().id;
            reg.order.push(id.clone());
            reg.adapters.insert(id, a);
        }
        reg
    }

    pub fn get(&self, id: &str) -> Option<Arc<dyn ToolAdapter>> {
        self.adapters.get(id).cloned()
    }

    pub fn descriptors(&self) -> Vec<ToolDescriptor> {
        self.order
            .iter()
            .filter_map(|id| self.adapters.get(id).map(|a| a.descriptor()))
            .collect()
    }
}

/// Strip common genome extensions to build clean output stems.
pub fn strip_genome_stem(name: &str) -> String {
    let lower = name.to_ascii_lowercase();
    for ext in [
        ".fastq.gz",
        ".fq.gz",
        ".vcf.gz",
        ".gvcf.gz",
        ".fa.gz",
        ".fasta.gz",
        ".fna.gz",
        ".bed.gz",
        ".cram",
        ".bam",
        ".sam",
        ".vcf",
        ".gvcf",
        ".fastq",
        ".fq",
        ".fasta",
        ".fa",
        ".fna",
        ".bed",
        ".gz",
    ] {
        if lower.ends_with(ext) {
            return name[..name.len() - ext.len()].to_string();
        }
    }
    name.to_string()
}

pub fn part_keep_ext(dir: &Path, job_short: &str, final_name: &str) -> PathBuf {
    dir.join(format!(".{job_short}.part.{final_name}"))
}

pub fn get_bool(params: &Value, key: &str, default: bool) -> bool {
    params.get(key).and_then(Value::as_bool).unwrap_or(default)
}

pub fn get_u64(params: &Value, key: &str, default: u64) -> u64 {
    params.get(key).and_then(Value::as_u64).unwrap_or(default)
}

pub fn get_f64(params: &Value, key: &str, default: f64) -> f64 {
    params.get(key).and_then(Value::as_f64).unwrap_or(default)
}

pub fn get_str<'a>(params: &'a Value, key: &str, default: &'a str) -> &'a str {
    params.get(key).and_then(Value::as_str).unwrap_or(default)
}

/// Strict identifier check for database names / prefixes (no shell or path chars).
pub fn is_safe_token(s: &str, max_len: usize) -> bool {
    !s.is_empty()
        && s.len() <= max_len
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
}
