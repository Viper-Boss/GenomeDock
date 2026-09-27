// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Viper-Boss and GenomeDock contributors

//! Key/value settings stored as JSON.

use crate::{db_err, now, to_json};
use genome_core::AppResult;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{de::DeserializeOwned, Serialize};

pub fn get<T: DeserializeOwned>(conn: &Connection, key: &str) -> AppResult<Option<T>> {
    let v: Option<String> = conn
        .query_row("SELECT json_value FROM settings WHERE key = ?1", [key], |r| r.get(0))
        .optional()
        .map_err(db_err)?;
    Ok(v.and_then(|s| serde_json::from_str(&s).ok()))
}

pub fn get_or_default<T: DeserializeOwned + Default>(conn: &Connection, key: &str) -> AppResult<T> {
    Ok(get(conn, key)?.unwrap_or_default())
}

pub fn set<T: Serialize>(conn: &Connection, key: &str, value: &T) -> AppResult<()> {
    conn.execute(
        "INSERT INTO settings (key, json_value, updated_at) VALUES (?1, ?2, ?3)
         ON CONFLICT(key) DO UPDATE SET json_value = excluded.json_value, updated_at = excluded.updated_at",
        params![key, to_json(value), now()],
    )
    .map_err(db_err)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Db;

    #[derive(serde::Serialize, serde::Deserialize, Default, PartialEq, Debug)]
    struct S {
        a: u32,
    }

    #[test]
    fn roundtrip() {
        let db = Db::open_in_memory().unwrap();
        db.with(|c| {
            assert_eq!(get_or_default::<S>(c, "k")?, S::default());
            set(c, "k", &S { a: 3 })?;
            set(c, "k", &S { a: 4 })?;
            assert_eq!(get::<S>(c, "k")?, Some(S { a: 4 }));
            Ok(())
        })
        .unwrap();
    }
}
