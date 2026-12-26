// SPDX-License-Identifier: AGPL-3.0-only
//! Ensembl public resources. Only explicit installation takes an online permit.
use crate::App;
use genome_core::{AppError, AppResult, ErrorCode};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{fs, io::Write, path::PathBuf, time::Duration};

#[derive(Clone, Copy)]
pub(crate) struct Mapping {
    pub id: &'static str,
    pub from: &'static str,
    pub to: &'static str,
    pub sha: &'static str,
    pub size: usize,
}

const CATALOG: [Mapping; 2] = [
    Mapping {
        id: "GRCh37_to_GRCh38",
        from: "GRCh37",
        to: "GRCh38",
        sha: "351de3cd4a01d9fcffd38881981767b697090d2eba876740891b96d5c546b100",
        size: 285250,
    },
    Mapping {
        id: "GRCh38_to_GRCh37",
        from: "GRCh38",
        to: "GRCh37",
        sha: "6bee5bfdd6defc0fb2bd388ef51819c32bbfae1d3e7a3345aa5ebbdc3dd492b1",
        size: 730394,
    },
];

pub(crate) fn lookup(id: &str) -> AppResult<Mapping> {
    CATALOG
        .into_iter()
        .find(|m| m.id == id)
        .ok_or_else(|| AppError::invalid("未知映射方向", "Unknown chain direction"))
}
fn bad() -> AppError {
    AppError::invalid(
        "映射文件缺失或校验不符，请检查本地缓存或重新下载",
        "Missing or invalid chain. Check the local cache or download again",
    )
}
fn network() -> AppError {
    AppError::new(ErrorCode::EngineFailed).with_messages(
        "无法下载 Ensembl 映射，请检查网络",
        "Cannot download the Ensembl chain. Check connectivity",
    )
}

impl Mapping {
    fn url(self) -> String {
        format!(
            "https://ftp.ensembl.org/pub/assembly_mapping/homo_sapiens/{}.chain.gz",
            self.id
        )
    }
    fn path(self, app: &App) -> PathBuf {
        app.cfg.private_dir().join(format!("{}-{}.chain.gz", self.id, self.sha))
    }
    fn verified(self, bytes: &[u8]) -> bool {
        bytes.len() == self.size && hex::encode(Sha256::digest(bytes)) == self.sha
    }
    pub(crate) fn cached(self, app: &App) -> AppResult<PathBuf> {
        use std::io::Read;
        let path = self.path(app);
        if path.is_symlink() || !path.is_file() {
            return Err(bad());
        }
        let mut buf = Vec::new();
        fs::File::open(&path)?
            .take(self.size as u64 + 1)
            .read_to_end(&mut buf)?;
        if !self.verified(&buf) {
            return Err(bad());
        }
        Ok(path)
    }
    fn status(self, app: &App) -> Value {
        json!({"id":self.id,"from":self.from,"to":self.to,"url":self.url(),"sha256":self.sha,"bytes":self.size,"ready":self.cached(app).is_ok()})
    }
    fn store(self, app: &App, data: &[u8]) -> AppResult<()> {
        if !self.verified(data) {
            return Err(bad());
        }
        let path = self.path(app);
        let mut tmp = tempfile::NamedTempFile::new_in(app.cfg.private_dir())?;
        tmp.write_all(data)?;
        tmp.as_file().sync_all()?;
        // Only repair this digest-addressed application cache. Never replace a user path.
        if path.is_symlink() || (path.try_exists()? && !path.is_file()) {
            return Err(bad());
        }
        tmp.persist(&path).map_err(|e| e.error)?;
        self.cached(app)?;
        Ok(())
    }
}

pub fn list(app: &App) -> Vec<Value> {
    CATALOG.iter().map(|m| m.status(app)).collect()
}

pub async fn install(app: &App, id: &str) -> AppResult<Value> {
    let m = lookup(id)?;
    if m.cached(app).is_ok() {
        return Ok(m.status(app));
    }
    let _online = app.online().await?;
    let client = reqwest::Client::builder()
        .https_only(true)
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(45))
        .build()
        .map_err(|_| network())?;
    let mut response = client.get(m.url()).send().await.map_err(|_| network())?;
    if response.status() != reqwest::StatusCode::OK || response.content_length().is_some_and(|n| n != m.size as u64) {
        return Err(bad());
    }
    let mut data = Vec::with_capacity(m.size);
    while let Some(chunk) = response.chunk().await.map_err(|_| network())? {
        if chunk.len() > m.size - data.len() {
            return Err(bad());
        }
        data.extend_from_slice(&chunk);
    }
    m.store(app, &data)?;
    Ok(m.status(app))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_pinned_chains() {
        assert!(lookup("../../mine").is_err());
        for m in CATALOG {
            assert!(m
                .url()
                .starts_with("https://ftp.ensembl.org/pub/assembly_mapping/homo_sapiens/"));
            assert!(!m.verified(&vec![0; m.size]));
            assert!(!m.verified(&[]));
            assert_eq!(hex::decode(m.sha).unwrap().len(), 32);
        }
    }
}
