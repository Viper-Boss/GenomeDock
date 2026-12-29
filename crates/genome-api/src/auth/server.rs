// SPDX-License-Identifier: AGPL-3.0-only
//! Explicit server-only settings. Do not trust forwarded headers from LAN clients.
use super::*;
use axum::http::HeaderMap;
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};

pub struct ServerPolicy {
    trusted_proxy: Option<IpAddr>,
    secure: bool,
    bootstrap: Option<(PathBuf, String)>,
}

impl ServerPolicy {
    /// The caller holds the service directory lock. A restart invalidates the
    /// previous setup code. Only keep a hash in memory and never log the code.
    pub fn new(data: &Path, needs_setup: bool, secure: bool, trusted_proxy: Option<IpAddr>) -> std::io::Result<Self> {
        let file = data.join(".service").join("setup-code");
        match fs::remove_file(&file) {
            Ok(()) => (),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
            Err(e) => return Err(e),
        }
        let bootstrap = if needs_setup {
            let mut options = fs::OpenOptions::new();
            options.create_new(true).write(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                options.mode(0o600);
            }
            let code = random_token();
            let mut out = options.open(&file)?;
            writeln!(out, "{code}")?;
            out.sync_all()?;
            Some((file, token_hash(&code)))
        } else {
            None
        };
        Ok(Self {
            bootstrap,
            secure,
            trusted_proxy,
        })
    }
    pub(crate) fn check_code(&self, code: &str) -> AppResult<()> {
        if !self
            .bootstrap
            .as_ref()
            .is_some_and(|(_, hash)| ct_eq(hash, &token_hash(code)))
        {
            return Err(AppError::new(ErrorCode::Forbidden).with_messages(
                "设置码无效，请从当前服务的数据目录读取最新设置码。",
                "Invalid setup code. Read the current code from the service data directory.",
            ));
        }
        Ok(())
    }
    pub(crate) fn finish_setup(&self) {
        if let Some((file, _)) = &self.bootstrap {
            if fs::remove_file(file).is_err() {
                tracing::warn!("setup completed, remove the expired .service/setup-code file");
            }
        }
    }
    pub(crate) fn client_ip(&self, peer: IpAddr, headers: &HeaderMap) -> IpAddr {
        if self.trusted_proxy == Some(peer) {
            let mut values = headers.get_all("x-real-ip").iter();
            if let Some(ip) = values
                .next()
                .and_then(|h| h.to_str().ok())
                .and_then(|s| s.parse::<IpAddr>().ok())
            {
                if values.next().is_none() {
                    return ip.to_canonical();
                }
            }
        }
        peer.to_canonical()
    }
}

impl AuthMode {
    pub(crate) fn cookie(&self, token: &str, age: i64) -> String {
        let mut cookie = session_cookie(token, age);
        if matches!(self,Self::Session(policy) if policy.secure) {
            cookie.push_str("; Secure");
        }
        cookie
    }
}

#[test]
fn setup_code_rotates_and_is_removed_for_existing_accounts() {
    let dir = tempfile::tempdir().unwrap();
    let service = dir.path().join(".service");
    fs::create_dir(&service).unwrap();
    let file = service.join("setup-code");
    let start = |setup| ServerPolicy::new(dir.path(), setup, false, None).unwrap();
    let first = start(true);
    let original = fs::read_to_string(&file).unwrap();
    assert!(first.check_code(original.trim()).is_ok());
    drop(first);
    let next = start(true);
    assert!(next.check_code(original.trim()).is_err());
    assert!(next.check_code(fs::read_to_string(&file).unwrap().trim()).is_ok());
    drop(next);
    let existing = start(false);
    assert!(!file.exists());
    assert!(existing.check_code(original.trim()).is_err());
}

#[test]
fn proxy_requires_exact_peer_and_single_ip() {
    let peer = "127.0.0.1".parse().unwrap();
    let other = "192.0.2.1".parse().unwrap();
    let mut h = HeaderMap::new();
    h.insert("x-real-ip", "192.0.2.10".parse().unwrap());
    let policy = ServerPolicy {
        bootstrap: None,
        secure: true,
        trusted_proxy: Some(peer),
    };
    assert_eq!(policy.client_ip(other, &h), other);
    assert_eq!(policy.client_ip(peer, &h).to_string(), "192.0.2.10");
    h.append("x-real-ip", "192.0.2.11".parse().unwrap());
    assert_eq!(policy.client_ip(peer, &h), peer);
    assert!(policy.check_code("").is_err());
    let auth = AuthMode::Session(std::sync::Arc::new(policy));
    assert!(auth.cookie("a", 60).contains("; Secure"));
    assert!(auth.cookie("", 0).contains("; Secure"));
}
