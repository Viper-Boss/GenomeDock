// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Viper-Boss and GenomeDock contributors

//! Authentication.
//!
//! * Desktop: a random bearer token generated at start-up and handed to the
//!   Tauri webview only; the API listens on 127.0.0.1.
//! * Server/NAS: an admin account (Argon2id password hash) and HttpOnly,
//!   SameSite=Strict session cookies. Mutating requests additionally need
//!   the `X-GenomeDock: 1` header (forces a CORS preflight → CSRF guard) and
//!   a same-origin `Origin` header when the browser sends one.

use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use argon2::Argon2;
use genome_core::{AppError, AppResult, ErrorCode};
use rand::RngCore;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub const SESSION_COOKIE: &str = "gd_session";
pub const SESSION_DAYS: i64 = 7;
pub const CSRF_HEADER: &str = "x-genomedock";

#[derive(Debug, Clone)]
pub enum AuthMode {
    /// Desktop: fixed bearer token.
    Token(String),
    /// Server: admin login with session cookies.
    Session,
}

pub fn random_token() -> String {
    let mut b = [0u8; 32];
    rand::rng().fill_bytes(&mut b);
    hex::encode(b)
}

pub fn token_hash(token: &str) -> String {
    hex::encode(Sha256::digest(token.as_bytes()))
}

pub fn hash_password(pw: &str) -> AppResult<String> {
    validate_password(pw)?;
    let mut raw = [0u8; 16];
    rand::rng().fill_bytes(&mut raw);
    let salt = SaltString::encode_b64(&raw).map_err(|e| AppError::internal(e.to_string()))?;
    Argon2::default()
        .hash_password(pw.as_bytes(), &salt)
        .map(|h| h.to_string())
        .map_err(|e| AppError::internal(e.to_string()))
}

pub fn verify_password(pw: &str, hash: &str) -> bool {
    PasswordHash::new(hash)
        .map(|h| Argon2::default().verify_password(pw.as_bytes(), &h).is_ok())
        .unwrap_or(false)
}

pub fn validate_password(pw: &str) -> AppResult<()> {
    if pw.chars().count() < 8 || pw.len() > 256 {
        return Err(AppError::invalid(
            "密码至少 8 个字符",
            "Password must be at least 8 characters",
        ));
    }
    Ok(())
}

pub fn validate_username(u: &str) -> AppResult<()> {
    if u.is_empty() || u.len() > 64 || !u.chars().all(|c| c.is_alphanumeric() || "-_.@".contains(c)) {
        return Err(AppError::invalid(
            "用户名只能包含字母、数字和 -_.@",
            "Username may contain letters, digits and -_.@",
        ));
    }
    Ok(())
}

/// Constant-time string comparison.
pub fn ct_eq(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    if a.len() != b.len() {
        return false;
    }
    a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// Simple per-IP login failure limiter: 5 failures per 10 minutes.
#[derive(Default)]
pub struct LoginLimiter {
    failures: Mutex<HashMap<IpAddr, Vec<Instant>>>,
}

impl LoginLimiter {
    const WINDOW: Duration = Duration::from_secs(600);
    const MAX: usize = 5;

    pub fn check(&self, ip: IpAddr) -> AppResult<()> {
        let mut m = self.failures.lock().unwrap_or_else(|p| p.into_inner());
        let v = m.entry(ip).or_default();
        v.retain(|t| t.elapsed() < Self::WINDOW);
        if v.len() >= Self::MAX {
            return Err(AppError::new(ErrorCode::RateLimited));
        }
        Ok(())
    }

    pub fn fail(&self, ip: IpAddr) {
        self.failures
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .entry(ip)
            .or_default()
            .push(Instant::now());
    }

    pub fn success(&self, ip: IpAddr) {
        self.failures.lock().unwrap_or_else(|p| p.into_inner()).remove(&ip);
    }
}

pub fn session_cookie(token: &str, max_age_secs: i64) -> String {
    format!("{SESSION_COOKIE}={token}; Path=/; HttpOnly; SameSite=Strict; Max-Age={max_age_secs}")
}

pub fn cookie_value<'a>(header: &'a str, name: &str) -> Option<&'a str> {
    header.split(';').find_map(|p| {
        let (k, v) = p.trim().split_once('=')?;
        (k == name).then_some(v)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn password_roundtrip() {
        let h = hash_password("correct horse").unwrap();
        assert!(verify_password("correct horse", &h));
        assert!(!verify_password("wrong", &h));
        assert!(hash_password("short").is_err());
    }

    #[test]
    fn limiter_blocks_after_failures() {
        let l = LoginLimiter::default();
        let ip: IpAddr = "10.0.0.1".parse().unwrap();
        for _ in 0..5 {
            l.check(ip).unwrap();
            l.fail(ip);
        }
        assert_eq!(l.check(ip).unwrap_err().code, ErrorCode::RateLimited);
        l.success(ip);
        assert!(l.check(ip).is_ok());
    }

    #[test]
    fn cookies() {
        assert_eq!(cookie_value("a=1; gd_session=abc; b=2", SESSION_COOKIE), Some("abc"));
        assert_eq!(cookie_value("a=1", SESSION_COOKIE), None);
        assert!(session_cookie("t", 10).contains("HttpOnly"));
        assert!(ct_eq("abc", "abc"));
        assert!(!ct_eq("abc", "abd"));
        assert!(validate_username("admin").is_ok());
        assert!(validate_username("a b").is_err());
    }
}
