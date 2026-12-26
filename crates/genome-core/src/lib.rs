// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Viper-Boss and GenomeDock contributors

//! GenomeDock core: domain types and pure business rules shared by the
//! desktop (Tauri) and NAS/server (Axum) front doors.

pub mod dictionary;
pub mod error;
pub mod fasta;
pub mod format;
pub mod header;
pub mod model;
pub mod paths;
pub mod reference;
pub mod units;

pub use error::{AppError, AppResult, ErrorCode};

/// Application version (workspace version).
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
/// Where the corresponding source code is published (AGPL §13).
pub const SOURCE_URL: &str = "https://github.com/Viper-Boss/GenomeDock";
