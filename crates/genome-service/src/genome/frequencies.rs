// SPDX-License-Identifier: AGPL-3.0-only
//! Versioned, aggregate-only population SNP panels. No network or file paths.
use super::*;
use genome_core::dictionary;
use genome_storage::rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashSet;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Marker {
    pub rsid: String,
    pub chromosome: u8,
    pub pos: u64,
    pub reference: String,
    pub alt: String,
    pub ac: u32,
    pub an: u32,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Input {
    pub assembly: String,
    pub population: String,
    pub release: String,
    pub source: String,
    pub markers: Vec<Marker>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Panel {
    pub id: String,
    pub sha256: String,
    pub builtin: bool,
    pub assembly: String,
    pub population: String,
    pub release: String,
    pub source: String,
    pub markers: Vec<Marker>,
}
#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum Request {
    List,
    Import { panel: Input, licensed: bool },
    Delete { id: String },
}

fn invalid() -> AppError {
    AppError::invalid(
        "请检查频率表的来源、版本、坐标及计数。每条常染色体限一个不同的 SNP。",
        "Check source, version, position and counts. Use one distinct SNP per autosome.",
    )
}
fn text(s: &str) -> bool {
    !s.trim().is_empty()&&s.len()<=160&&!s.chars().any(|c|c.is_control()||matches!(c,'\u{00ad}'|'\u{061c}'|'\u{200b}'..='\u{200f}'|'\u{2028}'..='\u{202e}'|'\u{2060}'..='\u{206f}'|'\u{feff}'))
}
impl Input {
    fn check(&mut self) -> AppResult<()> {
        if !matches!(self.assembly.as_str(), "sandbox" | "GRCh37" | "GRCh38")
            || ![&self.population, &self.release, &self.source].iter().all(|s| text(s))
            || !(1..=22).contains(&self.markers.len())
        {
            return Err(invalid());
        }
        self.markers.sort_by_key(|m| m.chromosome);
        let mut ids = HashSet::new();
        let mut last = 0;
        for m in &self.markers {
            let Some(rs) = m.rsid.strip_prefix("rs") else {
                return Err(invalid());
            };
            let limit = if self.assembly == "sandbox" {
                1_000_000
            } else {
                dictionary::primary_length(&self.assembly, &m.chromosome.to_string()).ok_or_else(invalid)?
            };
            let base = |s: &str| matches!(s, "A" | "C" | "G" | "T");
            if !(1..=12).contains(&rs.len())
                || rs.starts_with('0')
                || !rs.bytes().all(|b| b.is_ascii_digit())
                || !ids.insert(rs)
                || m.chromosome <= last
                || m.chromosome > 22
                || !(1..=limit).contains(&m.pos)
                || !base(&m.reference)
                || !base(&m.alt)
                || m.alt == m.reference
                || m.ac == 0
                || m.ac >= m.an
                || m.an % 2 != 0
            {
                return Err(invalid());
            }
            last = m.chromosome;
        }
        Ok(())
    }
    fn encode(mut self, builtin: bool) -> AppResult<(String, Panel)> {
        self.check()?;
        let data = serde_json::to_string(&self).map_err(AppError::internal)?;
        let id = hex::encode(Sha256::digest(data.as_bytes()));
        let Self {
            assembly,
            population,
            release,
            source,
            markers,
        } = self;
        Ok((
            data,
            Panel {
                id: id.clone(),
                sha256: id,
                builtin,
                assembly,
                population,
                release,
                source,
                markers,
            },
        ))
    }
}
fn builtins() -> AppResult<Vec<Panel>> {
    let input: Vec<Input> =
        serde_json::from_str(include_str!("frequencies/panels.json")).map_err(AppError::internal)?;
    input
        .into_iter()
        .map(|data| data.encode(true).map(|(_, panel)| panel))
        .collect()
}
fn decode(id: &str, data: &str) -> AppResult<Panel> {
    let input: Input = serde_json::from_str(data).map_err(|_| invalid())?;
    let (_, panel) = input.encode(false)?;
    if panel.id != id {
        return Err(AppError::new(ErrorCode::ChecksumFailed));
    }
    Ok(panel)
}
pub(super) async fn get(app: &App, id: &str) -> AppResult<Panel> {
    if let Some(p) = builtins()?.into_iter().find(|p| p.id == id) {
        return Ok(p);
    }
    let id = id.to_owned();
    app.db
        .call(move |db| {
            let data: String = db
                .query_row("SELECT data FROM population_panels WHERE id=?", [&id], |r| r.get(0))
                .optional()
                .map_err(AppError::internal)?
                .ok_or_else(AppError::not_found)?;
            decode(&id, &data)
        })
        .await
}
fn dispatch(db: &Connection, q: Request) -> AppResult<Value> {
    match q {
        Request::List => {
            let mut panels = builtins()?;
            let mut stmt = db
                .prepare("SELECT id,data FROM population_panels ORDER BY imported_at,id")
                .map_err(AppError::internal)?;
            let mut rows = stmt.query([]).map_err(AppError::internal)?;
            while let Some(r) = rows.next().map_err(AppError::internal)? {
                panels.push(decode(
                    &r.get::<_, String>(0).map_err(AppError::internal)?,
                    &r.get::<_, String>(1).map_err(AppError::internal)?,
                )?);
            }
            Ok(json!(panels))
        }
        Request::Import { panel, licensed } => {
            if !licensed {
                return Err(AppError::new(ErrorCode::Forbidden));
            }
            let (data, panel) = panel.encode(false)?;
            if let Some(existing) = builtins()?.into_iter().find(|x| x.id == panel.id) {
                return Ok(json!(existing));
            }
            let full: bool = db
                .query_row(
                    "SELECT count(*)>=128 FROM population_panels WHERE id<>?",
                    [&panel.id],
                    |r| r.get(0),
                )
                .map_err(AppError::internal)?;
            if full {
                return Err(AppError::invalid("最多导入 128 个频率表", "Up to 128 imported panels"));
            }
            db.execute(
                "INSERT INTO population_panels (id,data,imported_at) VALUES (?,?,?) ON CONFLICT(id) DO NOTHING",
                params![panel.id, data, genome_storage::now()],
            )
            .map_err(AppError::internal)?;
            Ok(json!(panel))
        }
        Request::Delete { id } => {
            if db
                .execute("DELETE FROM population_panels WHERE id=?", [id])
                .map_err(AppError::internal)?
                != 1
            {
                return Err(AppError::not_found());
            }
            Ok(Value::Null)
        }
    }
}
pub async fn handle(app: &App, q: Request) -> AppResult<Value> {
    app.db.call(move |db| dispatch(db, q)).await
}

#[cfg(test)]
mod tests {
    use super::*;
    fn example() -> Input {
        serde_json::from_value(
            json!({"assembly":"sandbox","source":"synthetic","release":"1","population":"TEST","markers":[
            {"rsid":"rs22","chromosome":2,"pos":10,"reference":"G","alt":"A","ac":12,"an":20},
            {"rsid":"rs11","chromosome":1,"pos":19,"reference":"A","alt":"T","ac":3,"an":30}
            ]}),
        )
        .unwrap()
    }
    #[test]
    fn public_snapshot_has_matching_counts_and_distinct_origins() {
        let panels = builtins().unwrap();
        assert_eq!(panels.len(), 52);
        let ids: HashSet<_> = panels.iter().map(|p| p.id.clone()).collect();
        assert_eq!(ids.len(), panels.len());
        let ac = [
            2507, 1364, 3886, 3046, 1341, 1913, 2217, 791, 1624, 1710, 1676, 3564, 1305, 2068, 2254, 3049, 1669, 3692,
            2197, 1957, 2988,
        ];
        for chunk in [&panels[..26], &panels[26..]] {
            assert_eq!(chunk.iter().map(|p| &p.population).collect::<HashSet<_>>().len(), 26);
            for (i, total) in ac.iter().enumerate() {
                assert_eq!(chunk.iter().map(|p| p.markers[i].an).sum::<u32>(), 5008);
                assert_eq!(chunk.iter().map(|p| p.markers[i].ac).sum::<u32>(), *total);
            }
        }
        for (a, b) in panels[..26].iter().zip(&panels[26..]) {
            assert_eq!(a.population, b.population);
            assert_eq!(a.assembly, "GRCh38");
            assert_eq!(b.assembly, "GRCh37");
            assert!(a.builtin && b.builtin);
            assert_eq!((a.markers.len(), b.markers.len()), (21, 21));
            for (x, y) in a.markers.iter().zip(&b.markers) {
                assert_eq!(
                    (&x.rsid, x.chromosome, &x.reference, &x.alt, x.ac, x.an),
                    (&y.rsid, y.chromosome, &y.reference, &y.alt, y.ac, y.an)
                );
            }
        }
    }
    #[test]
    fn malformed_or_tampered_panels_rejected() {
        let input = example();
        for (field, v) in [
            ("ac", json!(0)),
            ("ac", json!(20)),
            ("an", json!(13)),
            ("pos", json!(0)),
            ("chromosome", json!(1)),
            ("rsid", json!("rs11")),
            ("alt", json!("G")),
            ("sample", json!("forbidden")),
        ] {
            let mut j = json!(input);
            j["markers"][0][field] = v;
            assert!(serde_json::from_value::<Input>(j)
                .ok()
                .and_then(|p| p.encode(false).ok())
                .is_none());
        }
        let (data, p) = input.encode(false).unwrap();
        assert!(decode(&p.id, &data.replace("TEST", "changed")).is_err());
    }
    #[test]
    fn imports_are_licensed_versioned_and_local_only() {
        let db = genome_storage::Db::open_in_memory().unwrap();
        db.with(|db| {
            let mut x = example();
            let import = |panel, licensed| dispatch(db, Request::Import { panel, licensed });
            assert!(import(x.clone(), false).is_err());
            let a = import(x.clone(), true)?;
            x.markers.reverse();
            assert_eq!(a, import(x.clone(), true)?);
            x.release = "2".into();
            assert_ne!(a["id"], import(x, true)?["id"]);
            assert_eq!(dispatch(db, Request::List)?.as_array().unwrap().len(), 54);
            assert!(dispatch(
                db,
                Request::Delete {
                    id: builtins()?[0].id.clone()
                }
            )
            .is_err());
            dispatch(
                db,
                Request::Delete {
                    id: a["id"].as_str().unwrap().to_owned(),
                },
            )?;
            assert_eq!(dispatch(db, Request::List)?.as_array().unwrap().len(), 53);
            Ok(())
        })
        .unwrap()
    }
}
