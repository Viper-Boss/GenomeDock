// SPDX-License-Identifier: AGPL-3.0-only
//! Opt-in chromosome checkpoints. Application-private key, authenticated aggregates,
//! no raw genotype, coordinate list, sample ID or file path in the stored payload.
use super::*;
use ring::{
    aead, digest, hmac,
    rand::{SecureRandom, SystemRandom},
};
use std::{fs, io::Read};

fn conflict() -> AppError {
    AppError::new(ErrorCode::Conflict).with_messages(
        "断点无法安全读取或保存。请核对应用数据目录，必要时清除旧断点。",
        "Cannot safely read or save the checkpoint. Check the data directory or clear old checkpoints.",
    )
}
fn root(app: &App) -> AppResult<PathBuf> {
    let dir = crate::instance::directory(&app.cfg);
    let m = dir.symlink_metadata()?;
    if !m.is_dir() || linked(&m) {
        return Err(conflict());
    }
    Ok(dir)
}
fn linked(m: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        m.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))]
    {
        m.is_symlink()
    }
}
fn present(p: &Path) -> AppResult<bool> {
    match p.symlink_metadata() {
        Ok(m) if m.is_file() && !linked(&m) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        _ => Err(conflict()),
    }
}
pub(in crate::genome::kinship) fn remove_saved(p: &Path) -> AppResult<()> {
    let m = p.parent().ok_or_else(conflict)?.symlink_metadata()?;
    if !m.is_dir() || linked(&m) {
        return Err(conflict());
    }
    if present(p)? {
        fs::remove_file(p)?;
    }
    Ok(())
}
pub(in crate::genome::kinship) fn purge(app: &App) -> AppResult<usize> {
    let mut deleted = 0;
    for entry in fs::read_dir(root(app)?)? {
        let entry = entry?;
        let name = entry.file_name();
        if let Some(s) = name
            .to_str()
            .and_then(|x| x.strip_prefix("chip-"))
            .and_then(|x| x.strip_suffix(".checkpoint"))
        {
            if s.len() == 64 && s.bytes().all(|v| v.is_ascii_hexdigit()) {
                remove_saved(&entry.path())?;
                deleted += 1;
            }
        }
    }
    Ok(deleted)
}
fn atomic(p: &Path, data: &[u8]) -> AppResult<()> {
    let parent = p.parent().ok_or_else(conflict)?;
    let meta = parent.symlink_metadata()?;
    if !meta.is_dir() || linked(&meta) {
        return Err(conflict());
    }
    present(p)?;
    let mut tmp = tempfile::Builder::new().suffix(".part").tempfile_in(parent)?;
    tmp.write_all(data)?;
    tmp.as_file().sync_all()?;
    tmp.persist(p).map_err(|_| conflict())?;
    #[cfg(unix)]
    fs::File::open(parent)?.sync_all()?;
    Ok(())
}
fn read(path: &Path, limit: u64) -> AppResult<Vec<u8>> {
    if !present(path)? {
        return Err(conflict());
    }
    let mut data = Vec::new();
    fs::File::open(path)?.take(limit + 1).read_to_end(&mut data)?;
    if data.len() as u64 > limit {
        return Err(conflict());
    }
    Ok(data)
}
pub(super) struct Store {
    pub(super) path: PathBuf,
    key: aead::LessSafeKey,
    binding: [u8; 32],
}
impl Store {
    fn new(root: &Path, binding: [u8; 32]) -> AppResult<Self> {
        let secret = root.join("chip.key");
        if !present(&secret)? {
            let mut data = [0; 64];
            SystemRandom::new().fill(&mut data).map_err(|_| conflict())?;
            atomic(&secret, &data)?;
        }
        let data = read(&secret, 64)?;
        if data.len() != 64 {
            return Err(conflict());
        }
        let name = hmac::sign(&hmac::Key::new(hmac::HMAC_SHA256, &data[32..]), &binding);
        let path = root.join(format!("chip-{}.checkpoint", hex::encode(name.as_ref())));
        let key = aead::UnboundKey::new(&aead::AES_256_GCM, &data[..32]).map_err(|_| conflict())?;
        Ok(Self {
            path,
            key: aead::LessSafeKey::new(key),
            binding,
        })
    }

    pub(super) async fn open(
        app: &App,
        src: &Source,
        run: &chip::Run<'_>,
        identity: (&[u8], &[u8; 32]),
    ) -> AppResult<Option<Self>> {
        if !run.save {
            return Ok(None);
        }
        let inputs = src.verified_inputs();
        let mut h = digest::Context::new(&digest::SHA256);
        // Increment this domain version if filtering, caller flags or the schema changes.
        h.update(b"GenomeDock.chip.alignment.v1");
        h.update(identity.0);
        h.update(identity.1);
        h.update(src.format.as_bytes());
        let mut total = 0u64;
        for p in inputs {
            total = total.checked_add(p.metadata()?.len()).ok_or_else(conflict)?;
        }
        let mut done = 0;
        run.checking(0, total)?;
        let mut buf = vec![0; 1024 * 1024];
        for p in inputs {
            let mut f = tokio::fs::File::open(p).await?;
            let len = f.metadata().await?.len();
            h.update(&len.to_le_bytes());
            let mut left = len;
            loop {
                let n = f.read(&mut buf).await?;
                if n == 0 {
                    break;
                }
                left = left.checked_sub(n as u64).ok_or_else(conflict)?;
                h.update(&buf[..n]);
                done += n as u64;
                run.checking(done, total)?;
            }
            if left != 0 {
                return Err(conflict());
            }
        }
        if done != total {
            return Err(conflict());
        }
        let binding = h.finish().as_ref().try_into().map_err(|_| conflict())?;
        Self::new(&root(app)?, binding).map(Some)
    }
    pub(super) fn restore(&self) -> AppResult<Option<(Report, Stats)>> {
        if !present(&self.path)? {
            return Ok(None);
        }
        let mut data = read(&self.path, 65536)?;
        if data.len() < 28 {
            return Err(conflict());
        }
        let (nonce, body) = data.split_at_mut(12);
        let nonce = aead::Nonce::try_assume_unique_for_key(nonce).map_err(|_| conflict())?;
        let plain = self
            .key
            .open_in_place(nonce, aead::Aad::from(self.binding), body)
            .map_err(|_| conflict())?;
        let (mut report, stats, rows): (Report, Stats, BTreeMap<u8, chip::Row>) =
            serde_json::from_slice(plain).map_err(|_| conflict())?;
        report.by_chr = rows;
        Ok(Some((report, stats)))
    }
    pub(super) fn save(&self, report: &Report, stats: &Stats) -> AppResult<()> {
        let mut data = serde_json::to_vec(&(report, stats, &report.by_chr))?;
        let mut nonce = [0; 12];
        SystemRandom::new().fill(&mut nonce).map_err(|_| conflict())?;
        self.key
            .seal_in_place_append_tag(
                aead::Nonce::assume_unique_for_key(nonce),
                aead::Aad::from(self.binding),
                &mut data,
            )
            .map_err(|_| conflict())?;
        atomic(&self.path, &[nonce.as_slice(), data.as_slice()].concat())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_modified_or_misplaced_checkpoint() {
        let dir = tempfile::tempdir().unwrap();
        let a = Store::new(dir.path(), [1; 32]).unwrap();
        let b = Store::new(dir.path(), [2; 32]).unwrap();
        let report = Report::default();
        let stats = Stats::default();
        a.save(&report, &stats).unwrap();
        assert!(a.restore().unwrap().is_some());
        let mut data = fs::read(&a.path).unwrap();
        assert!(!String::from_utf8_lossy(&data).contains("comparable"));
        atomic(&b.path, &data).unwrap();
        assert!(b.restore().is_err());
        data[16] ^= 1;
        atomic(&a.path, &data).unwrap();
        assert!(a.restore().is_err());
    }
}
