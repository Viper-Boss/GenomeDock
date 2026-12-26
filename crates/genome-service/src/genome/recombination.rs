// SPDX-License-Identifier: AGPL-3.0-only
//! Pinned HapMap projections for GD110. Downloads never include sample or panel data.
use super::*;
use frequencies::{Marker, Panel};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{BufRead, BufReader, Read, Write},
    time::Duration,
};

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum Request {
    Status { assembly: String },
    Download { assembly: String },
}

#[derive(Clone, Copy)]
struct Map {
    build: &'static str,
    release: &'static str,
    size: usize,
    sha: &'static str,
    projection: &'static str,
}
const MAPS: [Map; 2] = [
    Map {
        build: "GRCh37",
        release: "HapMap II · Beagle GRCh37 · 2013-06-09",
        size: 23913120,
        sha: "8e88141345844571bc63efac6c043ee29e8ca41f26087dc51b7f1918943a077b",
        projection: "b6cd8dc36c41fb8f90c55f118b576d8beb1cd74d39201d77f7fd64b8116a34c2",
    },
    Map {
        build: "GRCh38",
        release: "HapMap II · Beagle GRCh38 · 2025-11-03",
        size: 47469980,
        sha: "521549889b9ce0236142a4fb7db45d3f00035ec645e01465490d55f5b8ef26d6",
        projection: "d486d53a9b4e8779fa63ebf757ac4d64c045be52cf38b5cd537301c870067718",
    },
];

fn bad() -> AppError {
    AppError::invalid(
        "重组图谱缺失、版本不符或校验失败，请重新下载",
        "Missing or invalid recombination map. Download the matching version again",
    )
}
fn lookup(build: &str) -> AppResult<Map> {
    MAPS.into_iter().find(|m| m.build == build).ok_or_else(bad)
}
fn hash(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

fn interpolate(mut lines: impl BufRead, markers: &[Marker], out: &mut Vec<u8>) -> AppResult<()> {
    let mut pending = markers.iter().peekable();
    let chr = markers.first().ok_or_else(bad)?.chromosome;
    let mut last: Option<(u64, f64)> = None;
    let mut line = String::new();
    while lines.read_line(&mut line)? != 0 {
        let mut fields = line.split_ascii_whitespace();
        if fields.next().and_then(|x| x.parse::<u8>().ok()) != Some(chr) || fields.next() != Some(".") {
            return Err(bad());
        }
        let cm = fields.next().and_then(|x| x.parse::<f64>().ok()).ok_or_else(bad)?;
        let pos = fields.next().and_then(|x| x.parse::<u64>().ok()).ok_or_else(bad)?;
        if fields.next().is_some()
            || pos == 0
            || !cm.is_finite()
            || cm < 0.0
            || last.is_some_and(|(p, c)| p >= pos || c > cm)
        {
            return Err(bad());
        }
        while let Some(m) = pending.next_if(|m| m.pos <= pos) {
            let value = if m.pos == pos {
                cm
            } else {
                let (p, c) = last.ok_or_else(bad)?;
                if m.pos < p {
                    return Err(bad());
                }
                c + (cm - c) * ((m.pos - p) as f64 / (pos - p) as f64)
            };
            writeln!(out, "{chr} {} {value:.8}", m.pos)?;
        }
        last = Some((pos, cm));
        line.clear();
    }
    if pending.next().is_some() {
        return Err(bad());
    }
    Ok(())
}
impl Map {
    fn url(self) -> String {
        format!(
            "https://bochet.gcc.biostat.washington.edu/beagle/genetic_maps/plink.{}.map.zip",
            self.build
        )
    }
    fn panel(self) -> AppResult<&'static Panel> {
        frequencies::builtins()?
            .iter()
            .find(|p| p.assembly == self.build && p.markers.len() == 110)
            .ok_or_else(bad)
    }
    fn cache(self, dir: &Path) -> AppResult<PathBuf> {
        let meta = dir.symlink_metadata()?;
        if !meta.is_dir() || meta.is_symlink() {
            return Err(bad());
        }
        Ok(dir.join(format!("gd110-{}-{}.cm", self.build, self.projection)))
    }
    fn load(self, dir: &Path, panel: &Panel) -> AppResult<Vec<f64>> {
        let path = self.cache(dir)?;
        if panel.assembly != self.build || !path.symlink_metadata().is_ok_and(|m| m.is_file() && m.len() <= 8192) {
            return Err(bad());
        }
        let mut bytes = Vec::new();
        fs::File::open(path)?.take(8193).read_to_end(&mut bytes)?;
        if hash(&bytes) != self.projection {
            return Err(bad());
        }
        let mut lines = std::str::from_utf8(&bytes).map_err(|_| bad())?.lines();
        let mut positions = Vec::with_capacity(110);
        for m in &panel.markers {
            let mut row = lines.next().ok_or_else(bad)?.split_ascii_whitespace();
            if row.next().and_then(|x| x.parse().ok()) != Some(m.chromosome)
                || row.next().and_then(|x| x.parse().ok()) != Some(m.pos)
            {
                return Err(bad());
            }
            positions.push(row.next().and_then(|x| x.parse().ok()).ok_or_else(bad)?);
        }
        if lines.next().is_some() || positions.len() != 110 {
            return Err(bad());
        }
        Ok(positions)
    }
    fn project(self, archive: &[u8]) -> AppResult<Vec<u8>> {
        // Only pinned bytes reach the ZIP reader. Never extract paths or executables.
        if archive.len() != self.size || hash(archive) != self.sha {
            return Err(bad());
        }
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(archive)).map_err(|_| bad())?;
        let panel = self.panel()?;
        let mut out = Vec::new();
        for group in panel.markers.chunk_by(|a, b| a.chromosome == b.chromosome) {
            let prefix = if self.build == "GRCh38" {
                "no_chr_in_chrom_field/"
            } else {
                ""
            };
            let name = format!("{prefix}plink.chr{}.{}.map", group[0].chromosome, self.build);
            let f = zip.by_name(&name).map_err(|_| bad())?;
            if !f.is_file() || f.size() > 16 * 1024 * 1024 {
                return Err(bad());
            }
            interpolate(BufReader::new(f), group, &mut out)?;
        }
        if hash(&out) != self.projection {
            return Err(bad());
        }
        Ok(out)
    }
    fn store(self, dir: &Path, bytes: &[u8]) -> AppResult<()> {
        if hash(bytes) != self.projection {
            return Err(bad());
        }
        let path = self.cache(dir)?;
        let mut tmp = tempfile::Builder::new().suffix(".part").tempfile_in(dir)?;
        tmp.write_all(bytes)?;
        tmp.as_file().sync_all()?;
        if path.is_symlink() || (path.try_exists()? && !path.is_file()) {
            return Err(bad());
        }
        tmp.persist(path).map_err(|e| e.error)?;
        self.load(dir, self.panel()?)?;
        Ok(())
    }
    async fn download(self, app: &App, dir: &Path) -> AppResult<()> {
        static SLOT: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);
        let slot = SLOT.try_acquire().map_err(|_| AppError::new(ErrorCode::Conflict))?;
        let permit = app.online().await?;
        let network = |_| {
            AppError::new(ErrorCode::EngineFailed).with_messages(
                "无法下载重组图谱，请检查网络",
                "Cannot download recombination map. Check connectivity",
            )
        };
        let mut response = reqwest::Client::builder()
            .https_only(true)
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(Duration::from_secs(20))
            .timeout(Duration::from_secs(180))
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
        let mut data = Vec::with_capacity(self.size);
        while let Some(chunk) = response.chunk().await.map_err(network)? {
            if chunk.len() > self.size - data.len() {
                return Err(bad());
            }
            data.extend_from_slice(&chunk);
        }
        drop(response);
        drop(permit);
        let projection = tokio::task::spawn_blocking(move || {
            let _guard = slot;
            self.project(&data)
        })
        .await
        .map_err(AppError::internal)??;
        self.store(dir, &projection)
    }
}

pub async fn handle(app: &App, req: Request) -> AppResult<Value> {
    let (build, download) = match req {
        Request::Status { assembly } => (assembly, false),
        Request::Download { assembly } => (assembly, true),
    };
    let map = lookup(&build)?;
    let dir = app.cfg.private_dir();
    let mut ready = map.load(&dir, map.panel()?).is_ok();
    if download && !ready {
        map.download(app, &dir).await?;
        ready = true
    }
    Ok(
        json!({"ready":ready,"supported":true,"release":map.release,"source":map.url(),"sha256":map.sha,"offline":app.offline()}),
    )
}
pub(super) async fn positions(app: &App, panel: &Panel) -> AppResult<Vec<f64>> {
    if frequencies::gd22_subset(panel)?.is_none() {
        return Err(bad());
    }
    lookup(&panel.assembly)?.load(&app.cfg.private_dir(), panel)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bracket_and_reject_extrapolation() {
        let mut marker = MAPS[0].panel().unwrap().markers[0].clone();
        marker.pos = 20;
        let mut out = vec![];
        interpolate(
            &b"1 . 0.4 10\n1 . 1.2 30\n"[..],
            std::slice::from_ref(&marker),
            &mut out,
        )
        .unwrap();
        assert_eq!(out, b"1 20 0.80000000\n");
        for rows in [
            "1 . 1 21\n",
            "1 . 1 19\n",
            "1 . 1 10\n1 . 0 30\n",
            "1 . NaN 20\n",
            "2 . 1 20\n",
            "1 . 1 10\n1 . 1 10\n",
        ] {
            assert!(interpolate(rows.as_bytes(), std::slice::from_ref(&marker), &mut vec![]).is_err());
        }
    }
    #[test]
    fn reject_untrusted_cache_and_urls() {
        assert!(lookup("../GRCh38").is_err());
        assert!(
            serde_json::from_str::<Request>(r#"{"action":"download","assembly":"GRCh37","url":"elsewhere"}"#).is_err()
        );
        let tmp = tempfile::tempdir().unwrap();
        for map in MAPS {
            assert!(map.project(b"PK").is_err());
            assert!(map.store(tmp.path(), b"fake").is_err());
            fs::write(map.cache(tmp.path()).unwrap(), b"fake").unwrap();
            assert!(map.load(tmp.path(), map.panel().unwrap()).is_err());
        }
    }
    #[test]
    fn verify_local_public_archives_when_supplied() {
        let Some(root) = std::env::var_os("GD_TEST_RECOMBINATION") else {
            return;
        };
        let dir = tempfile::tempdir().unwrap();
        for map in MAPS {
            let archive = fs::read(Path::new(&root).join(format!("plink.{}.map.zip", map.build))).unwrap();
            let data = map.project(&archive).unwrap();
            map.store(dir.path(), &data).unwrap();
            for p in frequencies::builtins()
                .unwrap()
                .iter()
                .filter(|p| p.assembly == map.build && p.markers.len() == 110)
            {
                assert_eq!(map.load(dir.path(), p).unwrap().len(), 110)
            }
        }
    }
}
