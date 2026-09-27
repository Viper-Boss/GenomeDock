-- SPDX-License-Identifier: AGPL-3.0-only
-- GenomeDock schema v1. Personal genome data is never stored as BLOBs here;
-- only registration metadata, headers and job bookkeeping.

CREATE TABLE files (
    id                     TEXT PRIMARY KEY,
    display_name           TEXT NOT NULL,
    canonical_path         TEXT NOT NULL UNIQUE,
    format                 TEXT NOT NULL,
    format_version         TEXT,
    bgzf                   INTEGER NOT NULL DEFAULT 0,
    gvcf                   INTEGER NOT NULL DEFAULT 0,
    extension_mismatch     INTEGER NOT NULL DEFAULT 0,
    byte_size              INTEGER NOT NULL,
    mtime                  TEXT,
    sort_order             TEXT,
    header_json            TEXT,
    build_guess_json       TEXT,
    declared_depth         REAL,
    declared_depth_source  TEXT,
    computed_depth         REAL,
    computed_depth_job_id  TEXT,
    reference_id           TEXT,
    index_path             TEXT,
    quickcheck_status      TEXT NOT NULL DEFAULT 'not_run',
    sha256                 TEXT,
    stats_json             TEXT,
    created_at             TEXT NOT NULL
);

CREATE TABLE reference_genomes (
    id                 TEXT PRIMARY KEY,
    name               TEXT NOT NULL,
    release_id         TEXT,
    source_uri         TEXT,
    fasta_path         TEXT NOT NULL UNIQUE,
    fai_path           TEXT,
    manifest_json      TEXT,
    seq_count          INTEGER NOT NULL DEFAULT 0,
    total_length       INTEGER NOT NULL DEFAULT 0,
    total_bytes        INTEGER NOT NULL DEFAULT 0,
    validation_status  TEXT NOT NULL DEFAULT 'pending',
    downloaded_at      TEXT,
    license_url        TEXT,
    created_at         TEXT NOT NULL
);

CREATE TABLE reference_contigs (
    id               INTEGER PRIMARY KEY AUTOINCREMENT,
    reference_id     TEXT NOT NULL REFERENCES reference_genomes(id) ON DELETE CASCADE,
    sequence_name    TEXT NOT NULL,
    sequence_length  INTEGER NOT NULL,
    md5              TEXT NOT NULL
);
CREATE INDEX idx_contigs_ref ON reference_contigs(reference_id);
CREATE INDEX idx_contigs_md5 ON reference_contigs(md5);

CREATE TABLE file_reference_matches (
    file_id       TEXT NOT NULL REFERENCES files(id) ON DELETE CASCADE,
    reference_id  TEXT NOT NULL REFERENCES reference_genomes(id) ON DELETE CASCADE,
    match_status  TEXT NOT NULL,
    report_json   TEXT NOT NULL,
    checked_at    TEXT NOT NULL,
    PRIMARY KEY (file_id, reference_id)
);

CREATE TABLE jobs (
    id                  TEXT PRIMARY KEY,
    type                TEXT NOT NULL,
    title               TEXT NOT NULL,
    input_file_id       TEXT,
    input_path          TEXT,
    output_path         TEXT,
    state               TEXT NOT NULL,
    stage               TEXT,
    progress_kind       TEXT NOT NULL DEFAULT 'unsupported',
    progress_value      REAL,
    bytes_written       INTEGER,
    created_at          TEXT NOT NULL,
    started_at          TEXT,
    finished_at         TEXT,
    error_code          TEXT,
    error_message       TEXT,
    params_json         TEXT NOT NULL DEFAULT '{}',
    tool_versions_json  TEXT NOT NULL DEFAULT '{}',
    command_summary     TEXT,
    result_json         TEXT,
    client_request_id   TEXT UNIQUE
);
CREATE INDEX idx_jobs_state ON jobs(state);
CREATE INDEX idx_jobs_created ON jobs(created_at);

CREATE TABLE job_events (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    job_id        TEXT NOT NULL REFERENCES jobs(id) ON DELETE CASCADE,
    time          TEXT NOT NULL,
    old_state     TEXT,
    new_state     TEXT,
    message_code  TEXT NOT NULL,
    detail_json   TEXT
);
CREATE INDEX idx_job_events_job ON job_events(job_id);

CREATE TABLE downloads (
    id                        TEXT PRIMARY KEY,
    aria_gid                  TEXT,
    source_kind               TEXT NOT NULL,
    name                      TEXT NOT NULL,
    source_uri                TEXT NOT NULL,
    url_redacted              TEXT NOT NULL,
    target_dir                TEXT NOT NULL,
    target_path               TEXT,
    status                    TEXT NOT NULL,
    total_bytes               INTEGER,
    completed_bytes           INTEGER NOT NULL DEFAULT 0,
    download_speed            INTEGER NOT NULL DEFAULT 0,
    upload_speed              INTEGER NOT NULL DEFAULT 0,
    connections               INTEGER NOT NULL DEFAULT 0,
    upload_bytes_last_sample  INTEGER NOT NULL DEFAULT 0,
    upload_bytes_lifetime     INTEGER NOT NULL DEFAULT 0,
    checksum_algo             TEXT,
    checksum_expected         TEXT,
    checksum_result           TEXT,
    is_public_resource        INTEGER NOT NULL DEFAULT 1,
    resource_id               TEXT,
    post_action               TEXT,
    quota_paused              INTEGER NOT NULL DEFAULT 0,
    error_message             TEXT,
    created_at                TEXT NOT NULL,
    finished_at               TEXT,
    client_request_id         TEXT UNIQUE
);

CREATE TABLE daily_upload_usage (
    local_date     TEXT PRIMARY KEY,
    timezone       TEXT NOT NULL,
    bytes_sampled  INTEGER NOT NULL DEFAULT 0,
    quota_bytes    INTEGER,
    last_updated   TEXT NOT NULL
);

CREATE TABLE settings (
    key         TEXT PRIMARY KEY,
    json_value  TEXT NOT NULL,
    updated_at  TEXT NOT NULL
);

CREATE TABLE admin_account (
    id             INTEGER PRIMARY KEY CHECK (id = 1),
    username       TEXT NOT NULL,
    password_hash  TEXT NOT NULL,
    created_at     TEXT NOT NULL,
    updated_at     TEXT NOT NULL
);

CREATE TABLE sessions (
    token_hash   TEXT PRIMARY KEY,
    created_at   TEXT NOT NULL,
    expires_at   TEXT NOT NULL,
    last_seen    TEXT NOT NULL,
    user_agent   TEXT
);
