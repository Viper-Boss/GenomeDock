// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Viper-Boss and GenomeDock contributors

//! Server-sent events pushed to connected UIs.

use serde::Serialize;

#[allow(clippy::large_enum_variant)] // short-lived broadcast values
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", content = "data", rename_all = "snake_case")]
pub enum Event {
    JobUpdated(genome_core::model::Job),
    FilesChanged,
    ReferencesChanged,
    DownloadsUpdated(serde_json::Value),
    Monitor(crate::monitor::MonitorSample),
    MonitorIdle,
    UsageStats(serde_json::Value),
    EnginesChanged,
    WorkflowUpdated(serde_json::Value),
}

impl Event {
    pub fn name(&self) -> &'static str {
        match self {
            Event::JobUpdated(_) => "job_updated",
            Event::FilesChanged => "files_changed",
            Event::ReferencesChanged => "references_changed",
            Event::DownloadsUpdated(_) => "downloads_updated",
            Event::Monitor(_) => "monitor",
            Event::MonitorIdle => "monitor_idle",
            Event::UsageStats(_) => "usage_stats",
            Event::EnginesChanged => "engines_changed",
            Event::WorkflowUpdated(_) => "workflow_updated",
        }
    }
}
