// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Viper-Boss and GenomeDock contributors

//! Admin account and session rows (NAS/server mode only). Password hashing
//! and token generation live in the API layer; this module only stores
//! hashes.

use crate::{db_err, now};
use genome_core::AppResult;
use rusqlite::{params, Connection, OptionalExtension};

pub fn admin_exists(conn: &Connection) -> AppResult<bool> {
    let n: i64 = conn
        .query_row("SELECT COUNT(*) FROM admin_account", [], |r| r.get(0))
        .map_err(db_err)?;
    Ok(n > 0)
}

pub fn admin(conn: &Connection) -> AppResult<Option<(String, String)>> {
    conn.query_row(
        "SELECT username, password_hash FROM admin_account WHERE id = 1",
        [],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )
    .optional()
    .map_err(db_err)
}

pub fn set_admin(conn: &Connection, username: &str, password_hash: &str) -> AppResult<()> {
    let t = now();
    conn.execute(
        "INSERT INTO admin_account (id, username, password_hash, created_at, updated_at)
         VALUES (1, ?1, ?2, ?3, ?3)
         ON CONFLICT(id) DO UPDATE SET username = excluded.username,
            password_hash = excluded.password_hash, updated_at = excluded.updated_at",
        params![username, password_hash, t],
    )
    .map_err(db_err)?;
    // A password change invalidates all sessions.
    conn.execute("DELETE FROM sessions", []).map_err(db_err)?;
    Ok(())
}

pub fn create_session(conn: &Connection, token_hash: &str, expires_at: &str, ua: Option<&str>) -> AppResult<()> {
    let t = now();
    conn.execute(
        "INSERT INTO sessions (token_hash, created_at, expires_at, last_seen, user_agent)
         VALUES (?1, ?2, ?3, ?2, ?4)",
        params![token_hash, t, expires_at, ua],
    )
    .map_err(db_err)?;
    Ok(())
}

/// A long-lived subscriber must not itself count as a new user visit.
pub fn session_active(conn: &Connection, token_hash: &str) -> AppResult<bool> {
    conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM sessions WHERE token_hash=?1 AND julianday(expires_at) > julianday('now'))",
        [token_hash],
        |r| r.get(0),
    )
    .map_err(db_err)
}

/// Returns true when the session exists and has not expired; refreshes last_seen.
pub fn touch_session(conn: &Connection, token_hash: &str) -> AppResult<bool> {
    let t = now();
    // Compare instants rather than RFC3339 strings with different fractional
    // precision or UTC suffixes. Invalid timestamps cannot authorize access.
    conn.execute(
        "DELETE FROM sessions WHERE julianday(expires_at) IS NULL OR julianday(expires_at) <= julianday('now')",
        [],
    )
    .map_err(db_err)?;
    let n = conn
        .execute(
            "UPDATE sessions SET last_seen = ?2 WHERE token_hash = ?1",
            params![token_hash, t],
        )
        .map_err(db_err)?;
    Ok(n > 0)
}

pub fn delete_session(conn: &Connection, token_hash: &str) -> AppResult<()> {
    conn.execute("DELETE FROM sessions WHERE token_hash = ?1", [token_hash])
        .map_err(db_err)?;
    Ok(())
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct SessionInfo {
    pub id_prefix: String,
    pub created_at: String,
    pub last_seen: String,
    pub expires_at: String,
    pub user_agent: Option<String>,
}

pub fn list_sessions(conn: &Connection) -> AppResult<Vec<SessionInfo>> {
    let mut stmt = conn
        .prepare(
            "SELECT token_hash, created_at, last_seen, expires_at, user_agent FROM sessions ORDER BY last_seen DESC",
        )
        .map_err(db_err)?;
    let rows = stmt
        .query_map([], |r| {
            let h: String = r.get(0)?;
            Ok(SessionInfo {
                id_prefix: h.chars().take(8).collect(),
                created_at: r.get(1)?,
                last_seen: r.get(2)?,
                expires_at: r.get(3)?,
                user_agent: r.get(4)?,
            })
        })
        .map_err(db_err)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(db_err)?;
    Ok(rows)
}

pub fn delete_sessions_with_prefix(conn: &Connection, prefix: &str) -> AppResult<u64> {
    if prefix.len() < 8 || !prefix.chars().all(|c| c.is_ascii_hexdigit()) {
        return Ok(0);
    }
    let n = conn
        .execute("DELETE FROM sessions WHERE substr(token_hash, 1, 8) = ?1", [prefix])
        .map_err(db_err)?;
    Ok(n as u64)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Db;

    #[test]
    fn admin_and_sessions() {
        let db = Db::open_in_memory().unwrap();
        db.with(|c| {
            assert!(!admin_exists(c)?);
            set_admin(c, "admin", "hash1")?;
            assert!(admin_exists(c)?);
            create_session(c, "abcdef0123", "2999-01-01T00:00:00Z", Some("ua"))?;
            assert!(session_active(c, "abcdef0123")?);
            assert!(touch_session(c, "abcdef0123")?);
            create_session(c, "malformed", "unreadable", None)?;
            assert!(!session_active(c, "malformed")?);
            assert!(!touch_session(c, "malformed")?);
            create_session(c, "old", "2000-01-01T00:00:00Z", None)?;
            assert!(!session_active(c, "old")?);
            assert!(!touch_session(c, "old")?);
            assert_eq!(list_sessions(c)?.len(), 1);
            set_admin(c, "admin", "hash2")?;
            assert!(!touch_session(c, "abcdef0123")?, "password change revokes sessions");
            Ok(())
        })
        .unwrap();
    }
}
