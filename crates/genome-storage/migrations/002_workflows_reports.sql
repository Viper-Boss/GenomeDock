-- SPDX-License-Identifier: AGPL-3.0-only
-- GenomeDock schema v2: multi-step workflows and job HTML reports.

CREATE TABLE workflows (
    id                    TEXT PRIMARY KEY,
    template_id           TEXT NOT NULL,
    title                 TEXT NOT NULL,
    state                 TEXT NOT NULL,
    input_file_id         TEXT,
    output_dir            TEXT,
    cleanup_intermediates INTEGER NOT NULL DEFAULT 0,
    created_at            TEXT NOT NULL,
    finished_at           TEXT,
    error_message         TEXT
);
CREATE INDEX idx_workflows_created ON workflows(created_at);

CREATE TABLE workflow_steps (
    id              INTEGER PRIMARY KEY AUTOINCREMENT,
    workflow_id     TEXT NOT NULL REFERENCES workflows(id) ON DELETE CASCADE,
    step_index      INTEGER NOT NULL,
    tool_id         TEXT NOT NULL,
    label           TEXT NOT NULL,
    job_id          TEXT,
    state           TEXT NOT NULL,
    output_file_id  TEXT,
    error_message   TEXT,
    params_json     TEXT NOT NULL DEFAULT '{}'
);
CREATE INDEX idx_workflow_steps_wf ON workflow_steps(workflow_id);

CREATE TABLE job_reports (
    id          TEXT PRIMARY KEY,
    job_id      TEXT NOT NULL REFERENCES jobs(id) ON DELETE CASCADE,
    tool_id     TEXT NOT NULL,
    title       TEXT NOT NULL,
    path        TEXT NOT NULL,
    byte_size   INTEGER NOT NULL,
    created_at  TEXT NOT NULL
);
CREATE INDEX idx_job_reports_job ON job_reports(job_id);
