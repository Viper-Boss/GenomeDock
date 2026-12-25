// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Viper-Boss and GenomeDock contributors

pub mod fastp;
pub mod mosdepth;
pub mod plink2;
pub mod seqkit;
pub mod snpeff;

use crate::adapter::ToolAdapter;
use std::sync::Arc;

pub fn builtins() -> Vec<Arc<dyn ToolAdapter>> {
    vec![
        Arc::new(seqkit::SeqkitStats),
        Arc::new(plink2::Plink2Export),
        Arc::new(fastp::FastpQc),
        Arc::new(mosdepth::MosdepthDepth),
        Arc::new(snpeff::SnpeffAnnotate),
    ]
}
