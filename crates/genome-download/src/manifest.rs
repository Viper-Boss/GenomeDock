// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Viper-Boss and GenomeDock contributors

//! Curated catalogue of public reference genomes (embedded at build time).

use genome_core::reference::BuildGuess;
use rust_embed::RustEmbed;
use serde::{Deserialize, Serialize};

#[derive(RustEmbed)]
#[folder = "resources/torrents/"]
#[include = "*.torrent"]
struct Torrents;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Manifest {
    pub schema: u32,
    pub resources: Vec<Resource>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Checksum {
    pub algo: String,
    /// A publisher checksum listing (md5sum format) containing the file.
    pub source_url: Option<String>,
    /// Or a fixed value.
    pub value: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BtInfo {
    pub info_hash: String,
    /// File name under resources/torrents/ (embedded)
    pub torrent_file: String,
    #[serde(default)]
    pub trackers: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Resource {
    pub id: String,
    pub name: String,
    pub build: String,
    pub naming: String,
    pub components: Vec<String>,
    pub provider: String,
    pub release: String,
    pub recommended: bool,
    pub description_zh: String,
    pub description_en: String,
    pub homepage: String,
    pub license_zh: String,
    pub license_en: String,
    pub url: String,
    /// "gzip" | "bgzf" | "none"
    pub compression: String,
    pub checksum: Option<Checksum>,
    pub bt: Option<BtInfo>,
}

impl Resource {
    pub fn file_name(&self) -> String {
        self.url.rsplit('/').next().unwrap_or("reference.fa").to_string()
    }

    /// Embedded .torrent bytes if a deterministic torrent was published.
    pub fn torrent(&self) -> Option<Vec<u8>> {
        let bt = self.bt.as_ref()?;
        let data = Torrents::get(&bt.torrent_file)?.data;
        self.valid_torrent(&data).then(|| data.into_owned())
    }

    // A resource can opt into a single, canonical web seed only. The BT
    // info hash does not cover trackers or URLs. Check both independently.
    fn valid_torrent(&self, data: &[u8]) -> bool {
        use crate::torrent::{decode, inspect, piece_length_for, Bencode};
        let (Some(bt), Some(c)) = (&self.bt, &self.checksum) else {
            return false;
        };
        if !self.url.starts_with("https://")
            || !bt.trackers.is_empty()
            || c.algo != "sha256"
            || !c
                .value
                .as_ref()
                .is_some_and(|v| v.len() == 64 && v.bytes().all(|b| b.is_ascii_hexdigit()))
        {
            return false;
        }
        let Some(Bencode::Dict(fields)) = decode(data) else {
            return false;
        };
        let Some(info @ Bencode::Dict(dict)) = fields.get(b"info".as_slice()) else {
            return false;
        };
        if fields.len() != 3
            || dict.len() != 4
            || fields.get(b"created by".as_slice()) != Some(&Bencode::str("GenomeDock"))
            || fields.get(b"url-list".as_slice()) != Some(&Bencode::List(vec![Bencode::str(&self.url)]))
            || info.get("name").and_then(Bencode::as_str) != Some(&self.file_name())
        {
            return false;
        }
        let Some(len) = info.get("length").and_then(Bencode::as_int).filter(|&n| n > 0) else {
            return false;
        };
        let len = len as u64;
        let piece_len = piece_length_for(len);
        if info.get("piece length").and_then(Bencode::as_int) != Some(piece_len as i64)
            || !info
                .get("pieces")
                .and_then(Bencode::as_bytes)
                .is_some_and(|pieces| pieces.len() as u64 == len.div_ceil(piece_len) * 20)
        {
            return false;
        }
        Bencode::Dict(fields).to_bytes() == data && inspect(data).is_ok_and(|t| t.info_hash == bt.info_hash)
    }
}

pub fn load() -> Manifest {
    serde_json::from_str(include_str!("../resources/manifest.json")).expect("embedded manifest is valid")
}

/// Candidate resources for a file's guessed build. Candidates are *never*
/// considered verified; they must be downloaded and matched by MD5.
pub fn candidates<'a>(m: &'a Manifest, g: &BuildGuess) -> Vec<&'a Resource> {
    if g.build == "unknown" {
        return vec![];
    }
    let mut v: Vec<(&Resource, i32)> = m
        .resources
        .iter()
        .filter(|r| r.build == g.build)
        .map(|r| {
            let mut score = 0;
            if g.naming.as_deref() == Some(r.naming.as_str()) {
                score += 10;
            }
            for c in &g.components {
                if r.components.contains(c) {
                    score += 3;
                } else {
                    score -= 3;
                }
            }
            for c in &r.components {
                if !g.components.contains(c) {
                    score -= 1;
                }
            }
            (r, score)
        })
        .collect();
    v.sort_by_key(|a| std::cmp::Reverse(a.1));
    v.into_iter().map(|(r, _)| r).collect()
}

/// Find `file_name` in an md5sum-style listing ("<hex>  ./name" or "<hex>  name").
pub fn find_checksum(listing: &str, file_name: &str) -> Option<String> {
    listing.lines().find_map(|l| {
        let mut it = l.split_whitespace();
        let sum = it.next()?;
        let name = it.next()?.trim_start_matches('*');
        let name = name.strip_prefix("./").unwrap_or(name);
        (name == file_name && sum.chars().all(|c| c.is_ascii_hexdigit())).then(|| sum.to_ascii_lowercase())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manifest_is_consistent() {
        let m = load();
        assert!(m.resources.len() >= 5);
        let mut ids = std::collections::HashSet::new();
        for r in &m.resources {
            assert!(ids.insert(r.id.clone()), "duplicate id {}", r.id);
            assert!(r.url.starts_with("https://"), "{} must use https", r.id);
            assert!(matches!(r.compression.as_str(), "gzip" | "bgzf" | "none"));
            if let Some(bt) = &r.bt {
                assert!(r.torrent().is_some(), "torrent file missing for {}", bt.info_hash);
            }
        }
    }

    #[test]
    fn only_exact_pinned_web_seeds_can_be_offered() {
        use crate::torrent::{decode, Bencode};
        let mut resources = load().resources.into_iter().filter(|r| r.bt.is_some()).peekable();
        assert!(resources.peek().is_some());
        for r in resources {
            let bytes = r.torrent().unwrap();
            let mut changed = r.clone();
            changed.url = format!("https://example.invalid/{}", r.file_name());
            assert!(!changed.valid_torrent(&bytes));
            let mut changed = r.clone();
            changed.bt.as_mut().unwrap().info_hash = "0".repeat(40);
            assert!(!changed.valid_torrent(&bytes));
            let mut changed = r.clone();
            changed.checksum.as_mut().unwrap().value = None;
            assert!(!changed.valid_torrent(&bytes));
            let Some(Bencode::Dict(mut dict)) = decode(&bytes) else {
                panic!()
            };
            dict.insert(b"announce".to_vec(), Bencode::str("https://example.invalid"));
            assert!(!r.valid_torrent(&Bencode::Dict(dict).to_bytes()));
            assert!(!r.valid_torrent(&bytes[..bytes.len() - 1]));
        }
    }

    #[test]
    fn candidates_rank_by_naming_and_components() {
        let m = load();
        let g = BuildGuess {
            build: "GRCh37".into(),
            naming: Some("ensembl".into()),
            components: vec!["hs37d5".into()],
        };
        let c = candidates(&m, &g);
        assert_eq!(c[0].id, "grch37-hs37d5-1kg");
        let g = BuildGuess {
            build: "GRCh38".into(),
            naming: Some("ucsc".into()),
            components: vec!["alt".into(), "decoy".into(), "hla".into(), "ebv".into()],
        };
        assert_eq!(candidates(&m, &g)[0].id, "grch38-full-plus-decoy-hla-1kg");
        assert!(candidates(
            &m,
            &BuildGuess {
                build: "unknown".into(),
                naming: None,
                components: vec![]
            }
        )
        .is_empty());
    }

    #[test]
    fn checksum_listing() {
        let l = "a1b2c3  ./GCA_x.fna.gz\nffff  ./other\n0a0b *hg19.fa.gz\n";
        assert_eq!(find_checksum(l, "GCA_x.fna.gz").as_deref(), Some("a1b2c3"));
        assert_eq!(find_checksum(l, "hg19.fa.gz").as_deref(), Some("0a0b"));
        assert_eq!(find_checksum(l, "missing"), None);
    }
}
