// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Viper-Boss and GenomeDock contributors

//! Unified error type. Every error that reaches the UI carries a stable
//! machine-readable code plus Chinese and English messages. `detail` must
//! never contain full private paths, sample names or variant text.

use serde::Serialize;
use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ErrorCode {
    ReferenceMismatch,
    ReferenceMissing,
    DiskSpaceLow,
    PathForbidden,
    PathTooLong,
    FormatUnsupported,
    IndexRequired,
    EngineNotFound,
    EngineFailed,
    DownloadQuotaReached,
    ChecksumFailed,
    JobInterrupted,
    OutputExists,
    SameFile,
    NotFound,
    InvalidInput,
    Conflict,
    InUse,
    Unauthorized,
    Forbidden,
    RateLimited,
    Internal,
}

impl ErrorCode {
    pub fn as_str(self) -> &'static str {
        match self {
            ErrorCode::ReferenceMismatch => "REFERENCE_MISMATCH",
            ErrorCode::ReferenceMissing => "REFERENCE_MISSING",
            ErrorCode::DiskSpaceLow => "DISK_SPACE_LOW",
            ErrorCode::PathForbidden => "PATH_FORBIDDEN",
            ErrorCode::PathTooLong => "PATH_TOO_LONG",
            ErrorCode::FormatUnsupported => "FORMAT_UNSUPPORTED",
            ErrorCode::IndexRequired => "INDEX_REQUIRED",
            ErrorCode::EngineNotFound => "ENGINE_NOT_FOUND",
            ErrorCode::EngineFailed => "ENGINE_FAILED",
            ErrorCode::DownloadQuotaReached => "DOWNLOAD_QUOTA_REACHED",
            ErrorCode::ChecksumFailed => "CHECKSUM_FAILED",
            ErrorCode::JobInterrupted => "JOB_INTERRUPTED",
            ErrorCode::OutputExists => "OUTPUT_EXISTS",
            ErrorCode::SameFile => "SAME_FILE",
            ErrorCode::NotFound => "NOT_FOUND",
            ErrorCode::InvalidInput => "INVALID_INPUT",
            ErrorCode::Conflict => "CONFLICT",
            ErrorCode::InUse => "IN_USE",
            ErrorCode::Unauthorized => "UNAUTHORIZED",
            ErrorCode::Forbidden => "FORBIDDEN",
            ErrorCode::RateLimited => "RATE_LIMITED",
            ErrorCode::Internal => "INTERNAL",
        }
    }

    /// Whether retrying the same request might succeed without user changes.
    pub fn retryable(self) -> bool {
        matches!(
            self,
            ErrorCode::EngineFailed | ErrorCode::JobInterrupted | ErrorCode::Internal | ErrorCode::RateLimited
        )
    }

    /// HTTP status used by the API adapter.
    pub fn http_status(self) -> u16 {
        match self {
            ErrorCode::NotFound => 404,
            ErrorCode::Unauthorized => 401,
            ErrorCode::Forbidden | ErrorCode::PathForbidden => 403,
            ErrorCode::Conflict | ErrorCode::OutputExists | ErrorCode::InUse => 409,
            ErrorCode::RateLimited => 429,
            ErrorCode::Internal | ErrorCode::EngineFailed => 500,
            ErrorCode::EngineNotFound => 503,
            _ => 422,
        }
    }

    fn default_messages(self) -> (&'static str, &'static str) {
        match self {
            ErrorCode::ReferenceMismatch => (
                "参考序列 MD5 不一致，请勿强制转换",
                "Reference sequence MD5 mismatch; do not force the conversion",
            ),
            ErrorCode::ReferenceMissing => (
                "尚未确认该文件使用的参考序列",
                "The reference sequence used by this file has not been confirmed",
            ),
            ErrorCode::DiskSpaceLow => (
                "预计剩余空间不足，建议更换输出目录",
                "Estimated free space is insufficient; choose another output directory",
            ),
            ErrorCode::PathForbidden => (
                "该路径不在已授权的目录内",
                "This path is outside the authorized directories",
            ),
            ErrorCode::PathTooLong => (
                "输出路径过长，请选择层级较浅的目录或缩短文件名，为临时文件和索引留出空间",
                "Output path too long. Choose a shorter folder or file name to leave room for temporary files and indexes.",
            ),
            ErrorCode::FormatUnsupported => (
                "不支持的文件格式或该格式不适用于此操作",
                "Unsupported file format for this operation",
            ),
            ErrorCode::IndexRequired => ("需要先创建索引", "An index is required first"),
            ErrorCode::EngineNotFound => (
                "未找到所需的处理引擎（samtools/aria2），请在“系统设置 → 工具引擎”中检查",
                "Required engine (samtools/aria2) not found; check Settings → Engines",
            ),
            ErrorCode::EngineFailed => ("处理引擎执行失败", "The processing engine failed"),
            ErrorCode::DownloadQuotaReached => (
                "今日 BT 上传额度已用尽，相关 BT 任务已暂停",
                "Today's BT upload quota is used up; BT tasks are paused",
            ),
            ErrorCode::ChecksumFailed => ("校验值不一致", "Checksum verification failed"),
            ErrorCode::JobInterrupted => (
                "任务在运行中被中断，可重新执行",
                "The job was interrupted and can be restarted",
            ),
            ErrorCode::OutputExists => (
                "输出文件已存在，默认不覆盖",
                "Output file already exists and will not be overwritten",
            ),
            ErrorCode::SameFile => (
                "输入与输出不能是同一个文件",
                "Input and output must not be the same file",
            ),
            ErrorCode::NotFound => ("未找到对应记录", "Record not found"),
            ErrorCode::InvalidInput => ("输入参数无效", "Invalid input"),
            ErrorCode::Conflict => ("操作冲突", "Conflicting operation"),
            ErrorCode::InUse => ("该项目正在被引用，无法删除", "Item is in use and cannot be removed"),
            ErrorCode::Unauthorized => ("需要登录", "Authentication required"),
            ErrorCode::Forbidden => ("无权执行此操作", "Forbidden"),
            ErrorCode::RateLimited => ("尝试次数过多，请稍后再试", "Too many attempts, try again later"),
            ErrorCode::Internal => ("内部错误", "Internal error"),
        }
    }
}

impl fmt::Display for ErrorCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct AppError {
    pub code: ErrorCode,
    pub message_zh: String,
    pub message_en: String,
    pub retryable: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub job_id: Option<String>,
    /// Sanitized, human readable detail. Never a full private path.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

impl AppError {
    pub fn new(code: ErrorCode) -> Self {
        let (zh, en) = code.default_messages();
        Self {
            code,
            message_zh: zh.to_string(),
            message_en: en.to_string(),
            retryable: code.retryable(),
            job_id: None,
            detail: None,
        }
    }

    pub fn with_messages(mut self, zh: impl Into<String>, en: impl Into<String>) -> Self {
        self.message_zh = zh.into();
        self.message_en = en.into();
        self
    }

    pub fn with_detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = Some(detail.into());
        self
    }

    pub fn with_job(mut self, job_id: impl Into<String>) -> Self {
        self.job_id = Some(job_id.into());
        self
    }

    pub fn invalid(zh: impl Into<String>, en: impl Into<String>) -> Self {
        Self::new(ErrorCode::InvalidInput).with_messages(zh, en)
    }

    pub fn not_found() -> Self {
        Self::new(ErrorCode::NotFound)
    }

    pub fn internal(detail: impl fmt::Display) -> Self {
        Self::new(ErrorCode::Internal).with_detail(detail.to_string())
    }
}

impl fmt::Display for AppError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.code, self.message_en)?;
        if let Some(d) = &self.detail {
            write!(f, " ({d})")?;
        }
        Ok(())
    }
}

impl std::error::Error for AppError {}

impl From<std::io::Error> for AppError {
    fn from(e: std::io::Error) -> Self {
        match e.kind() {
            std::io::ErrorKind::NotFound => {
                AppError::new(ErrorCode::NotFound).with_messages("文件或目录不存在", "File or directory not found")
            }
            std::io::ErrorKind::PermissionDenied => AppError::new(ErrorCode::PathForbidden)
                .with_messages("没有读取或写入该路径的权限", "Permission denied for this path"),
            _ => AppError::internal(e),
        }
    }
}

impl From<serde_json::Error> for AppError {
    fn from(e: serde_json::Error) -> Self {
        AppError::internal(e)
    }
}

pub type AppResult<T> = Result<T, AppError>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn error_serializes_with_code() {
        let e = AppError::new(ErrorCode::ReferenceMismatch).with_detail("chr1");
        let v = serde_json::to_value(&e).unwrap();
        assert_eq!(v["code"], "REFERENCE_MISMATCH");
        assert_eq!(v["retryable"], false);
        assert_eq!(v["detail"], "chr1");
        assert!(v.get("job_id").is_none());
    }
}
