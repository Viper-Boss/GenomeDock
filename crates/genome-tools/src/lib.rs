// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Viper-Boss and GenomeDock contributors

//! Controlled adapters for external bioinformatics engines. GenomeDock never
//! re-implements CRAM/BAM/VCF codecs; it orchestrates pinned, checksummed
//! Samtools/HTSlib builds through the fixed templates in [`samtools`].

pub mod adapter;
pub mod adapters;
pub mod archive;
pub mod backend;
pub mod bcftools;
pub mod engine;
pub mod manifest;
pub mod runner;
pub mod samtools;
pub mod testdata;

pub use runner::{run, RunError, RunOutput, ToolCommand};
pub use tokio_util::sync::CancellationToken;
