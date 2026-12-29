// SPDX-License-Identifier: AGPL-3.0-only
//! Fixed PGS Catalog downloads, separate from any profile or scoring request.
use super::*;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Read, Write},
    time::Duration,
};

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum Request {
    Status { model: String },
    Download { model: String, accept_terms: bool },
}
#[derive(Clone, Copy)]
pub(super) struct Model {
    pub(super) id: &'static str,
    pub(super) size: usize,
    pub(super) sha: &'static str,
}
pub(super) const MODELS: [Model; 2] = [
    Model {
        id: "PGS002803",
        size: 23972101,
        sha: "7f058628b955c385d37bad89eb3531233e6d257cdfe282970d01a69676b56cb7",
    },
    Model {
        id: "PGS002748",
        size: 3696,
        sha: "25dae89b414a1854aa726def5eb05c9e99ecf9a6b3524ae1a1239a19d189aa91",
    },
];
fn bad() -> AppError {
    AppError::invalid("身高模型缺失、版本不符或校验失败", "Missing or invalid height model")
}
fn lookup(id: &str) -> AppResult<Model> {
    MODELS.into_iter().find(|m| m.id == id).ok_or_else(bad)
}
impl Model {
    fn url(self) -> String {
        format!(
            "https://ftp.ebi.ac.uk/pub/databases/spot/pgs/scores/{0}/ScoringFiles/{0}.txt.gz",
            self.id
        )
    }
    fn file(self, dir: &Path) -> AppResult<PathBuf> {
        if !dir.symlink_metadata()?.is_dir() {
            return Err(bad());
        }
        Ok(dir.join(format!("{}-{}.txt.gz", self.id, self.sha)))
    }
    fn verify(self, path: &Path) -> AppResult<()> {
        let meta = path.symlink_metadata()?;
        if !meta.is_file() || meta.len() != self.size as u64 {
            return Err(bad());
        }
        let mut digest = Sha256::new();
        let mut file = fs::File::open(path)?.take(self.size as u64 + 1);
        let mut buf = [0_u8; 32 * 1024];
        let mut scanned = 0_u64;
        loop {
            let n = file.read(&mut buf)?;
            if n == 0 {
                break;
            }
            digest.update(&buf[..n]);
            scanned += n as u64;
        }
        if scanned != self.size as u64 || hex::encode(digest.finalize()) != self.sha {
            return Err(bad());
        }
        Ok(())
    }
    async fn download(self, app: &App, dir: &Path, path: &Path) -> AppResult<()> {
        static SLOT: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);
        let _slot = SLOT.try_acquire().map_err(|_| AppError::new(ErrorCode::Conflict))?;
        let permit = app.online().await?;
        let network = |_| {
            AppError::new(ErrorCode::EngineFailed).with_messages(
                "无法从 PGS Catalog 下载，请检查网络",
                "Cannot download from PGS Catalog. Check connectivity",
            )
        };
        let mut response = reqwest::Client::builder()
            .https_only(true)
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(Duration::from_secs(20))
            .timeout(Duration::from_secs(240))
            .build()
            .map_err(network)?
            .get(self.url())
            .send()
            .await
            .map_err(network)?;
        if response.status() != reqwest::StatusCode::OK
            || response.content_length().is_some_and(|n| n != self.size as u64)
        {
            return Err(bad());
        }
        let mut tmp = tempfile::Builder::new().suffix(".part").tempfile_in(dir)?;
        let mut remaining = self.size;
        while let Some(chunk) = response.chunk().await.map_err(network)? {
            remaining = remaining.checked_sub(chunk.len()).ok_or_else(bad)?;
            tmp.write_all(&chunk)?;
        }
        drop(response);
        drop(permit);
        if remaining != 0 {
            return Err(bad());
        }
        tmp.as_file().sync_all()?;
        self.verify(tmp.path())?;
        if path.is_symlink() || (path.try_exists()? && !path.is_file()) {
            return Err(bad());
        }
        tmp.persist(path).map_err(|e| e.error)?;
        Ok(())
    }
}
pub(super) fn height_model_path(app: &App, model: &str) -> AppResult<PathBuf> {
    let m = lookup(model)?;
    let path = m.file(&app.cfg.private_dir())?;
    m.verify(&path).map_err(|_| bad())?;
    Ok(path)
}

pub async fn handle(app: &App, req: Request) -> AppResult<Value> {
    let (id, download) = match req {
        Request::Status { model } => (model, false),
        Request::Download {
            model,
            accept_terms: true,
        } => (model, true),
        Request::Download { .. } => return Err(AppError::new(ErrorCode::Forbidden)),
    };
    let m = lookup(&id)?;
    let dir = app.cfg.private_dir();
    let path = m.file(&dir)?;
    let mut ready = m.verify(&path).is_ok();
    if download && !ready {
        m.download(app, &dir, &path).await?;
        ready = true;
    }
    Ok(json!({"model":id,"source":m.url(),"bytes":m.size,"sha256":m.sha,"offline":app.offline(),"ready":ready}))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn restrict_models_and_cache() {
        assert!(lookup("../PGS002748").is_err());
        assert!(serde_json::from_str::<Request>(r#"{"action":"download","model":"PGS002803"}"#).is_err());
        assert!(serde_json::from_str::<Request>(r#"{"action":"status","model":"PGS002803","id":"sample"}"#).is_err());
        let dir = tempfile::tempdir().unwrap();
        for m in MODELS {
            let path = m.file(dir.path()).unwrap();
            fs::write(&path, b"wrong").unwrap();
            assert!(m.verify(&path).is_err());
            if let Some(root) = std::env::var_os("GD_TEST_PGS") {
                m.verify(&PathBuf::from(root).join(format!("{}.txt.gz", m.id))).unwrap();
            }
        }
    }
}
