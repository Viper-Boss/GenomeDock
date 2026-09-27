// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Viper-Boss and GenomeDock contributors

//! Download engine for *public* resources only (reference genomes etc.).
//! Personal genome files are never added to BitTorrent in any form.

pub mod aria2;
pub mod manifest;
pub mod quota;
pub mod torrent;
pub mod url_guard;
