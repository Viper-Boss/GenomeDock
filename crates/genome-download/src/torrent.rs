// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Viper-Boss and GenomeDock contributors

//! Minimal bencode plus *deterministic* single-file torrent creation.
//!
//! Why deterministic: the info dictionary contains only `length`, `name`,
//! `piece length` and `pieces` (no dates, no comments), and the piece size
//! is a fixed function of the file size. Anyone who hashes the same
//! verified public file gets the same info-hash, so every GenomeDock user
//! who downloaded a reference joins the same swarm. Web seeds (BEP 19,
//! `url-list`, outside the info dict) point at the official HTTPS source, so
//! a download still works with zero peers and gets faster as more users
//! seed.
//!
//! Torrents are only ever created for files inside the public-resources
//! directory — never for personal genome data (enforced by the caller).

use sha1::{Digest, Sha1};
use std::collections::BTreeMap;
use std::io::{self, Read};
use std::path::Path;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Bencode {
    Int(i64),
    Bytes(Vec<u8>),
    List(Vec<Bencode>),
    Dict(BTreeMap<Vec<u8>, Bencode>),
}

impl Bencode {
    pub fn str(s: &str) -> Bencode {
        Bencode::Bytes(s.as_bytes().to_vec())
    }

    pub fn encode(&self, out: &mut Vec<u8>) {
        match self {
            Bencode::Int(i) => out.extend_from_slice(format!("i{i}e").as_bytes()),
            Bencode::Bytes(b) => {
                out.extend_from_slice(format!("{}:", b.len()).as_bytes());
                out.extend_from_slice(b);
            }
            Bencode::List(l) => {
                out.push(b'l');
                for v in l {
                    v.encode(out);
                }
                out.push(b'e');
            }
            Bencode::Dict(d) => {
                // BTreeMap iterates keys in sorted (raw byte) order, as required.
                out.push(b'd');
                for (k, v) in d {
                    Bencode::Bytes(k.clone()).encode(out);
                    v.encode(out);
                }
                out.push(b'e');
            }
        }
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let mut v = Vec::new();
        self.encode(&mut v);
        v
    }

    pub fn get(&self, key: &str) -> Option<&Bencode> {
        match self {
            Bencode::Dict(d) => d.get(key.as_bytes()),
            _ => None,
        }
    }

    pub fn as_int(&self) -> Option<i64> {
        match self {
            Bencode::Int(i) => Some(*i),
            _ => None,
        }
    }

    pub fn as_bytes(&self) -> Option<&[u8]> {
        match self {
            Bencode::Bytes(b) => Some(b),
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        self.as_bytes().and_then(|b| std::str::from_utf8(b).ok())
    }
}

/// Decode with a depth limit (untrusted input).
pub fn decode(data: &[u8]) -> Option<Bencode> {
    let (v, rest) = decode_at(data, 0)?;
    rest.is_empty().then_some(v)
}

fn decode_at(d: &[u8], depth: usize) -> Option<(Bencode, &[u8])> {
    if depth > 64 {
        return None;
    }
    match *d.first()? {
        b'i' => {
            let end = d.iter().position(|&c| c == b'e')?;
            let n = std::str::from_utf8(&d[1..end]).ok()?.parse().ok()?;
            Some((Bencode::Int(n), &d[end + 1..]))
        }
        b'l' => {
            let mut rest = &d[1..];
            let mut items = Vec::new();
            while *rest.first()? != b'e' {
                let (v, r) = decode_at(rest, depth + 1)?;
                items.push(v);
                rest = r;
            }
            Some((Bencode::List(items), &rest[1..]))
        }
        b'd' => {
            let mut rest = &d[1..];
            let mut map = BTreeMap::new();
            while *rest.first()? != b'e' {
                let (k, r) = decode_at(rest, depth + 1)?;
                let Bencode::Bytes(k) = k else { return None };
                let (v, r) = decode_at(r, depth + 1)?;
                map.insert(k, v);
                rest = r;
            }
            Some((Bencode::Dict(map), &rest[1..]))
        }
        b'0'..=b'9' => {
            let colon = d.iter().position(|&c| c == b':')?;
            let len: usize = std::str::from_utf8(&d[..colon]).ok()?.parse().ok()?;
            let start = colon + 1;
            let end = start.checked_add(len)?;
            if end > d.len() {
                return None;
            }
            Some((Bencode::Bytes(d[start..end].to_vec()), &d[end..]))
        }
        _ => None,
    }
}

/// Fixed piece-size rule (part of the determinism contract — do not change
/// without bumping the manifest).
pub fn piece_length_for(size: u64) -> u64 {
    const MIB: u64 = 1 << 20;
    match size {
        s if s <= 256 * MIB => 256 * 1024,
        s if s <= 2048 * MIB => MIB,
        s if s <= 8192 * MIB => 4 * MIB,
        _ => 16 * MIB,
    }
}

#[derive(Debug, Clone)]
pub struct CreatedTorrent {
    pub info_hash: String,
    pub torrent: Vec<u8>,
    pub piece_length: u64,
    pub length: u64,
}

impl CreatedTorrent {
    pub fn magnet(&self, name: &str) -> String {
        format!("magnet:?xt=urn:btih:{}&dn={}", self.info_hash, url_escape(name))
    }
}

fn url_escape(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// Hash `reader` into a deterministic single-file torrent.
pub fn create_from_reader<R: Read>(
    mut reader: R,
    length: u64,
    name: &str,
    webseeds: &[String],
    trackers: &[String],
    mut progress: impl FnMut(u64) -> bool,
) -> io::Result<CreatedTorrent> {
    let piece_len = piece_length_for(length);
    let mut pieces = Vec::with_capacity(((length / piece_len + 1) * 20) as usize);
    let mut buf = vec![0u8; piece_len as usize];
    let mut done: u64 = 0;
    loop {
        let mut filled = 0;
        while filled < buf.len() {
            let n = reader.read(&mut buf[filled..])?;
            if n == 0 {
                break;
            }
            filled += n;
        }
        if filled == 0 {
            break;
        }
        pieces.extend_from_slice(&Sha1::digest(&buf[..filled]));
        done += filled as u64;
        if !progress(done) {
            return Err(io::Error::new(io::ErrorKind::Interrupted, "cancelled"));
        }
        if filled < buf.len() {
            break;
        }
    }
    if done != length {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "file size changed while hashing",
        ));
    }
    let mut info = BTreeMap::new();
    info.insert(b"length".to_vec(), Bencode::Int(length as i64));
    info.insert(b"name".to_vec(), Bencode::str(name));
    info.insert(b"piece length".to_vec(), Bencode::Int(piece_len as i64));
    info.insert(b"pieces".to_vec(), Bencode::Bytes(pieces));
    let info = Bencode::Dict(info);
    let info_hash = hex::encode(Sha1::digest(info.to_bytes()));

    let mut top = BTreeMap::new();
    top.insert(b"info".to_vec(), info);
    if let Some(first) = trackers.first() {
        top.insert(b"announce".to_vec(), Bencode::str(first));
        top.insert(
            b"announce-list".to_vec(),
            Bencode::List(trackers.iter().map(|t| Bencode::List(vec![Bencode::str(t)])).collect()),
        );
    }
    if !webseeds.is_empty() {
        top.insert(
            b"url-list".to_vec(),
            Bencode::List(webseeds.iter().map(|w| Bencode::str(w)).collect()),
        );
    }
    top.insert(b"created by".to_vec(), Bencode::str("GenomeDock"));
    Ok(CreatedTorrent {
        info_hash,
        torrent: Bencode::Dict(top).to_bytes(),
        piece_length: piece_len,
        length,
    })
}

pub fn create_from_file(
    path: &Path,
    name: &str,
    webseeds: &[String],
    trackers: &[String],
    progress: impl FnMut(u64) -> bool,
) -> io::Result<CreatedTorrent> {
    let f = std::fs::File::open(path)?;
    let len = f.metadata()?.len();
    create_from_reader(
        io::BufReader::with_capacity(1 << 20, f),
        len,
        name,
        webseeds,
        trackers,
        progress,
    )
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct TorrentFileEntry {
    pub path: String,
    pub length: u64,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct TorrentSummary {
    pub info_hash: String,
    pub name: String,
    pub total_length: u64,
    pub files: Vec<TorrentFileEntry>,
    pub webseeds: Vec<String>,
}

/// Parse and validate a .torrent: every file path must be a safe relative
/// path (no `..`, no absolute paths) so it cannot escape the download dir.
pub fn inspect(data: &[u8]) -> Result<TorrentSummary, String> {
    let root = decode(data).ok_or("not a valid torrent (bencode)")?;
    let info = root.get("info").ok_or("torrent has no info dictionary")?;
    let info_hash = hex::encode(Sha1::digest(info.to_bytes()));
    let name = info
        .get("name")
        .and_then(Bencode::as_str)
        .ok_or("torrent has no name")?
        .to_string();
    let check = |p: &str| -> Result<(), String> {
        let path = Path::new(p);
        if genome_core::paths::safe_relative(path).is_none() || p.contains('\\') || p.contains(':') {
            return Err(format!("unsafe path in torrent: {p}"));
        }
        Ok(())
    };
    check(&name)?;
    let mut files = Vec::new();
    if let Some(len) = info.get("length").and_then(Bencode::as_int) {
        files.push(TorrentFileEntry {
            path: name.clone(),
            length: len.max(0) as u64,
        });
    } else if let Some(Bencode::List(list)) = info.get("files") {
        for f in list {
            let len = f.get("length").and_then(Bencode::as_int).ok_or("file without length")?;
            let Some(Bencode::List(parts)) = f.get("path") else {
                return Err("file without path".into());
            };
            let parts: Vec<&str> = parts.iter().filter_map(Bencode::as_str).collect();
            if parts.is_empty() {
                return Err("empty file path".into());
            }
            for p in &parts {
                if p.is_empty() || *p == "." || *p == ".." || p.contains('/') || p.contains('\\') {
                    return Err(format!("unsafe path component in torrent: {p}"));
                }
            }
            let joined = format!("{name}/{}", parts.join("/"));
            check(&joined)?;
            files.push(TorrentFileEntry {
                path: joined,
                length: len.max(0) as u64,
            });
        }
    } else {
        return Err("torrent has neither length nor files".into());
    }
    let webseeds = match root.get("url-list") {
        Some(Bencode::List(l)) => l.iter().filter_map(|v| v.as_str().map(String::from)).collect(),
        Some(Bencode::Bytes(b)) => vec![String::from_utf8_lossy(b).to_string()],
        _ => vec![],
    };
    Ok(TorrentSummary {
        info_hash,
        name,
        total_length: files.iter().map(|f| f.length).sum(),
        files,
        webseeds,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bencode_roundtrip() {
        let mut d = BTreeMap::new();
        d.insert(b"b".to_vec(), Bencode::Int(-3));
        d.insert(b"a".to_vec(), Bencode::List(vec![Bencode::str("x"), Bencode::Int(0)]));
        let v = Bencode::Dict(d);
        let bytes = v.to_bytes();
        assert_eq!(bytes, b"d1:al1:xi0ee1:bi-3ee".to_vec());
        assert_eq!(decode(&bytes), Some(v));
        assert!(decode(b"i1").is_none());
        assert!(decode(b"5:ab").is_none());
        assert!(decode(b"d1:ai1ee trailing").is_none());
    }

    #[test]
    fn torrent_is_deterministic_and_inspectable() {
        let data: Vec<u8> = (0..700_000u32).map(|i| (i % 251) as u8).collect();
        let a = create_from_reader(
            &data[..],
            data.len() as u64,
            "ref.fa",
            &["https://example.org/ref.fa".into()],
            &[],
            |_| true,
        )
        .unwrap();
        let b = create_from_reader(
            &data[..],
            data.len() as u64,
            "ref.fa",
            &["https://mirror.example/ref.fa".into()],
            &["udp://t.example:1337".into()],
            |_| true,
        )
        .unwrap();
        // webseeds/trackers live outside the info dict: same info-hash
        assert_eq!(a.info_hash, b.info_hash);
        assert_eq!(a.piece_length, 256 * 1024);
        let s = inspect(&a.torrent).unwrap();
        assert_eq!(s.info_hash, a.info_hash);
        assert_eq!(s.total_length, data.len() as u64);
        assert_eq!(s.webseeds, vec!["https://example.org/ref.fa".to_string()]);
        assert!(a
            .magnet("ref.fa")
            .starts_with(&format!("magnet:?xt=urn:btih:{}", a.info_hash)));
        // wrong declared length is rejected
        assert!(create_from_reader(&data[..], 5, "x", &[], &[], |_| true).is_err());
    }

    #[test]
    fn rejects_traversal_paths() {
        let mut info = BTreeMap::new();
        info.insert(b"name".to_vec(), Bencode::str("pkg"));
        info.insert(b"piece length".to_vec(), Bencode::Int(16384));
        info.insert(b"pieces".to_vec(), Bencode::Bytes(vec![]));
        let mut f = BTreeMap::new();
        f.insert(b"length".to_vec(), Bencode::Int(1));
        f.insert(
            b"path".to_vec(),
            Bencode::List(vec![Bencode::str(".."), Bencode::str("evil")]),
        );
        info.insert(b"files".to_vec(), Bencode::List(vec![Bencode::Dict(f)]));
        let mut top = BTreeMap::new();
        top.insert(b"info".to_vec(), Bencode::Dict(info));
        let t = Bencode::Dict(top).to_bytes();
        assert!(inspect(&t).unwrap_err().contains("unsafe"));
        let mut info2 = BTreeMap::new();
        info2.insert(b"name".to_vec(), Bencode::str("../x"));
        info2.insert(b"length".to_vec(), Bencode::Int(1));
        let mut top2 = BTreeMap::new();
        top2.insert(b"info".to_vec(), Bencode::Dict(info2));
        assert!(inspect(&Bencode::Dict(top2).to_bytes()).is_err());
    }

    #[test]
    fn piece_sizes() {
        assert_eq!(piece_length_for(3_200_000_000), 4 << 20);
        assert_eq!(piece_length_for(900_000_000), 1 << 20);
        assert_eq!(piece_length_for(20_000_000_000), 16 << 20);
    }
}
