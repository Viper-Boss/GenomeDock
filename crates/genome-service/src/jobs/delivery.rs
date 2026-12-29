// SPDX-License-Identifier: AGPL-3.0-only
//! Local checks bind the queued job to the same file before and after the read.
use super::*;
use crate::files::{mtime, registered_path, registration_changed};
use same_file::Handle;
use sha2::{Digest, Sha256};
use std::fs::File;

// Reuse the reference importer's change detector. Persist only the digest
// in the private retry record, never the volume or file identifiers.
pub(super) fn version(_file: &File, meta: &std::fs::Metadata) -> AppResult<String> {
    #[cfg(unix)]
    let identity = {
        use std::os::unix::fs::MetadataExt;
        (meta.dev(), meta.ino(), meta.ctime(), meta.ctime_nsec())
    };
    #[cfg(windows)]
    let identity = {
        let info = winapi_util::file::information(_file)?;
        (info.volume_serial_number(), info.file_index())
    };
    #[cfg(not(any(unix, windows)))]
    let identity = ();
    let stamp = format!("{identity:?} {:?} {}", meta.modified()?, meta.len());
    Ok(hex::encode(Sha256::digest(stamp)))
}

pub(super) struct Input {
    handle: Handle,
    version: String,
}

impl Input {
    pub(super) fn open(ctx: &Ctx, f: &FileRecord) -> AppResult<Self> {
        let path = registered_path(&ctx.app, Path::new(&f.path))?;
        let file = File::open(path)?;
        let meta = file.metadata()?;
        let version = version(&file, &meta)?;
        if !meta.is_file()
            || meta.len() != f.byte_size
            || mtime(&meta) != f.mtime
            || ctx.job.params["source_version"].as_str() != Some(&version)
        {
            return Err(registration_changed());
        }
        Ok(Self {
            handle: Handle::from_file(file)?,
            version,
        })
    }

    pub(super) fn reader(&self) -> AppResult<File> {
        Ok(self.handle.as_file().try_clone()?)
    }

    pub(super) fn verify(self, ctx: &Ctx, f: &FileRecord) -> AppResult<()> {
        let other = Self::open(ctx, f)?;
        if self.handle != other.handle || self.version != other.version {
            return Err(registration_changed());
        }
        Ok(())
    }
}

pub(super) fn digest_result(value: &str) -> Value {
    json!({"sha256": value,
        "note_zh": "仅计算文件摘要，未判断数据质量。",
        "note_en": "File digest only. Data quality was not assessed."})
}

pub(super) fn quick_result(passed: bool, code: Option<i64>) -> Value {
    let mut result = json!({"passed": passed,
        "note_zh": "基本结构检查，不代表整份文件完全无损",
        "note_en": "Basic structure only. Whole-file integrity was not verified."});
    if let Some(value) = code {
        result["exit_code"] = json!(value);
    }
    result
}

fn check_result(kind: JobKind, value: Value) -> Option<Value> {
    match kind {
        JobKind::Sha256 => {
            let digest = value["sha256"].as_str()?;
            (digest.len() == 64 && digest.bytes().all(|b| b.is_ascii_hexdigit())).then(|| digest_result(digest))
        }
        JobKind::Quickcheck => {
            let passed = value["passed"].as_bool()?;
            let code = match value.get("exit_code") {
                Some(v) => Some(v.as_i64()?),
                None => None,
            };
            if code.is_some_and(|n| (n == 0) != passed) {
                return None;
            }
            Some(quick_result(passed, code))
        }
        _ => None,
    }
}

pub(super) fn identifier(value: &str) -> bool {
    (1..=128).contains(&value.len())
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}

// Legacy retry requests, tool output and errors can contain paths. Rebuild
// the public status instead of attempting to redact arbitrary free text.
pub(super) fn public_check(job: &mut Job) {
    job.title = kind_title(job.kind).to_owned();
    job.input_redacted = None;
    job.output_redacted = None;
    job.output_path = None;
    job.command_summary = None;
    job.tool_versions = Value::Null;
    job.stage = job
        .stage
        .take()
        .filter(|s| matches!(s.as_str(), "hashing" | "quickcheck" | "done"));
    job.input_file_id = job.input_file_id.take().filter(|id| identifier(id));
    let request = &job.params["request"];
    let file = request["file_id"]
        .as_str()
        .filter(|s| Some(*s) == job.input_file_id.as_deref());
    let kind = request["kind"].as_str().filter(|s| *s == job.kind.as_str());
    let key = request["client_request_id"].as_str().filter(|s| identifier(s));
    let legacy = job.params.get("source_version").is_none();
    job.params = json!({"request":{"kind":kind, "file_id":file, "client_request_id":key}});
    job.result = if job.state == JobState::Completed && job.error_code.is_none() {
        job.result.take().and_then(|value| check_result(job.kind, value))
    } else {
        None
    };
    super::public_error(job);
    match job.error_code.as_deref() {
        Some("CONFLICT") => {
            let error = registration_changed();
            job.error_message = Some(format!("{} / {}", error.message_zh, error.message_en));
        }
        Some("JOB_INTERRUPTED") if legacy => {
            job.error_message = Some("旧版检查缺少文件快照，请核对原件后重试。 / An earlier check lacks a file snapshot. Review the original and retry.".into());
        }
        _ => {}
    }
}
