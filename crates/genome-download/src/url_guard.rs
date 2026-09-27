// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Viper-Boss and GenomeDock contributors

//! Validation of user supplied download sources: allowed schemes, SSRF
//! protection (no loopback / private / link-local targets unless explicitly
//! allowed) and redaction of credentials for display.

use std::net::{IpAddr, ToSocketAddrs};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SourceKind {
    Http,
    Ftp,
    Magnet,
}

impl SourceKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            SourceKind::Http => "http",
            SourceKind::Ftp => "ftp",
            SourceKind::Magnet => "magnet",
        }
    }
}

pub fn classify(uri: &str) -> Result<SourceKind, String> {
    let lower = uri.trim().to_ascii_lowercase();
    if lower.starts_with("https://") || lower.starts_with("http://") {
        Ok(SourceKind::Http)
    } else if lower.starts_with("ftp://") {
        Ok(SourceKind::Ftp)
    } else if lower.starts_with("magnet:?") {
        if lower.contains("xt=urn:btih:") {
            Ok(SourceKind::Magnet)
        } else {
            Err("magnet link without a BitTorrent info-hash".into())
        }
    } else {
        Err("only http(s)://, ftp:// and magnet: links are supported".into())
    }
}

/// Split `scheme://[user@]host[:port]/path?query` into host and port.
pub fn host_port(uri: &str) -> Option<(String, u16)> {
    let (scheme, rest) = uri.split_once("://")?;
    let authority = rest.split(['/', '?', '#']).next()?;
    let authority = authority.rsplit('@').next()?;
    let default = match scheme.to_ascii_lowercase().as_str() {
        "https" => 443,
        "http" => 80,
        "ftp" => 21,
        _ => return None,
    };
    if let Some(v6) = authority.strip_prefix('[') {
        let (h, after) = v6.split_once(']')?;
        let port = after.strip_prefix(':').and_then(|p| p.parse().ok()).unwrap_or(default);
        return Some((h.to_string(), port));
    }
    match authority.rsplit_once(':') {
        Some((h, p)) => Some((h.to_string(), p.parse().ok()?)),
        None => Some((authority.to_string(), default)),
    }
}

pub fn is_forbidden_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let o = v4.octets();
            v4.is_loopback()
                || v4.is_private()
                || v4.is_link_local()
                || v4.is_unspecified()
                || v4.is_broadcast()
                || v4.is_multicast()
                || v4.is_documentation()
                || o[0] == 0
                || (o[0] == 100 && (64..=127).contains(&o[1])) // CGNAT
                || (o[0] == 198 && (o[1] == 18 || o[1] == 19)) // benchmarking
                || o[0] >= 240
        }
        IpAddr::V6(v6) => {
            if let Some(v4) = v6.to_ipv4_mapped() {
                return is_forbidden_ip(IpAddr::V4(v4));
            }
            let s = v6.segments();
            v6.is_loopback()
                || v6.is_unspecified()
                || v6.is_multicast()
                || (s[0] & 0xfe00) == 0xfc00 // unique local
                || (s[0] & 0xffc0) == 0xfe80 // link local
        }
    }
}

/// Resolve the host and reject private targets (unless `allow_private`).
pub fn check_ssrf(uri: &str, allow_private: bool) -> Result<(), String> {
    if allow_private {
        return Ok(());
    }
    let Some((host, port)) = host_port(uri) else {
        return Err("cannot parse host".into());
    };
    if host.is_empty() {
        return Err("empty host".into());
    }
    if host.eq_ignore_ascii_case("localhost") {
        return Err("local addresses are not allowed".into());
    }
    let addrs: Vec<_> = (host.as_str(), port)
        .to_socket_addrs()
        .map_err(|e| format!("cannot resolve host: {e}"))?
        .collect();
    if addrs.is_empty() {
        return Err("host has no addresses".into());
    }
    if addrs.iter().any(|a| is_forbidden_ip(a.ip())) {
        return Err("private or local network addresses are not allowed".into());
    }
    Ok(())
}

/// Remove credentials and query strings for display/logging.
pub fn redact(uri: &str) -> String {
    let t = uri.trim();
    if t.to_ascii_lowercase().starts_with("magnet:") {
        // keep only the info-hash
        let hash = t
            .split(['?', '&'])
            .find_map(|p| {
                p.strip_prefix("xt=urn:btih:")
                    .or_else(|| p.strip_prefix("xt=urn:BTIH:"))
            })
            .unwrap_or("");
        return format!("magnet:?xt=urn:btih:{hash}");
    }
    let Some((scheme, rest)) = t.split_once("://") else {
        return "…".into();
    };
    let rest = rest.split(['?', '#']).next().unwrap_or(rest);
    let (authority, path) = match rest.find('/') {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, ""),
    };
    let host = authority.rsplit('@').next().unwrap_or(authority);
    format!("{scheme}://{host}{path}")
}

/// Display name from the URL path.
pub fn file_name_from_url(uri: &str) -> Option<String> {
    let path = uri.split(['?', '#']).next()?;
    let (_, rest) = path.split_once("://")?;
    let name = rest.split('/').skip(1).last()?.to_string();
    (!name.is_empty()).then_some(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classification() {
        assert_eq!(classify("https://x.org/a.fa.gz").unwrap(), SourceKind::Http);
        assert_eq!(classify("ftp://x/a").unwrap(), SourceKind::Ftp);
        assert_eq!(classify("magnet:?xt=urn:btih:ABC&dn=x").unwrap(), SourceKind::Magnet);
        assert!(classify("magnet:?dn=x").is_err());
        assert!(classify("file:///etc/passwd").is_err());
        assert!(classify("javascript:alert(1)").is_err());
    }

    #[test]
    fn ssrf_blocks_private_targets() {
        for u in [
            "http://127.0.0.1:6800/jsonrpc",
            "http://localhost/",
            "http://10.0.0.5/x",
            "http://192.168.1.1/",
            "http://169.254.169.254/latest/meta-data",
            "http://[::1]/",
            "http://[fd00::1]/",
            "http://user:pw@127.0.0.1/",
        ] {
            assert!(check_ssrf(u, false).is_err(), "{u}");
        }
        assert!(check_ssrf("http://127.0.0.1/", true).is_ok());
        assert!(!is_forbidden_ip("93.184.216.34".parse().unwrap()));
    }

    #[test]
    fn host_parsing() {
        assert_eq!(host_port("https://a.org/x"), Some(("a.org".into(), 443)));
        assert_eq!(host_port("http://u:p@a.org:8080/x?y"), Some(("a.org".into(), 8080)));
        assert_eq!(host_port("http://[::1]:81/"), Some(("::1".into(), 81)));
    }

    #[test]
    fn redaction() {
        assert_eq!(
            redact("https://user:pass@host.org/a/b.fa.gz?token=1"),
            "https://host.org/a/b.fa.gz"
        );
        assert_eq!(
            redact("magnet:?xt=urn:btih:abc&tr=udp://t&dn=x"),
            "magnet:?xt=urn:btih:abc"
        );
        assert_eq!(
            file_name_from_url("https://h/a/b.fa.gz?x=1").as_deref(),
            Some("b.fa.gz")
        );
        assert_eq!(file_name_from_url("https://h/"), None);
    }
}
