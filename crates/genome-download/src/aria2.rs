// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Viper-Boss and GenomeDock contributors

//! Managed aria2 daemon and its JSON-RPC client.
//!
//! * RPC listens on 127.0.0.1 only, on a random port, with a random
//!   256-bit secret that only the Rust backend knows (never the web UI).
//! * `--stop-with-process` makes aria2 exit if GenomeDock dies.
//! * Downloads are restricted to the public-resources directory.

use base64::Engine as _;
use rand::Rng;
use serde::Deserialize;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;
use tokio::io::AsyncWriteExt;
use tokio::process::{Child, Command};

#[derive(Debug, Clone)]
pub struct Aria2Config {
    pub binary: PathBuf,
    /// Root directory for public downloads.
    pub dir: PathBuf,
    /// State dir for session/DHT files.
    pub state_dir: PathBuf,
    pub max_concurrent: u32,
    pub bt_listen_ports: String,
    pub enable_dht: bool,
    pub seed_ratio: f64,
    pub seed_time_minutes: u64,
    pub max_download_limit: u64,
    pub max_upload_limit: u64,
    pub user_agent: String,
    pub ca_certificate: Option<PathBuf>,
}

#[derive(Debug)]
pub struct Aria2Error(pub String);

impl std::fmt::Display for Aria2Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Aria2Error {}

type R<T> = Result<T, Aria2Error>;

#[derive(Clone)]
pub struct RpcClient {
    url: String,
    token: String,
    http: reqwest::Client,
    seq: std::sync::Arc<AtomicU64>,
}

impl RpcClient {
    pub fn new(port: u16, secret: &str) -> Self {
        let http = reqwest::Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(10))
            .build()
            .expect("http client");
        Self {
            url: format!("http://127.0.0.1:{port}/jsonrpc"),
            token: format!("token:{secret}"),
            http,
            seq: Default::default(),
        }
    }

    pub async fn call(&self, method: &str, mut params: Vec<Value>) -> R<Value> {
        params.insert(0, Value::String(self.token.clone()));
        let id = self.seq.fetch_add(1, Ordering::Relaxed);
        let body = json!({"jsonrpc": "2.0", "id": id.to_string(), "method": method, "params": params});
        let resp = self
            .http
            .post(&self.url)
            .json(&body)
            .send()
            .await
            .map_err(|e| Aria2Error(format!("aria2 rpc {method}: {e}")))?;
        let v: Value = resp
            .json()
            .await
            .map_err(|e| Aria2Error(format!("aria2 rpc {method} decode: {e}")))?;
        if let Some(err) = v.get("error") {
            return Err(Aria2Error(format!(
                "aria2 {method}: {}",
                err.get("message").and_then(Value::as_str).unwrap_or("error")
            )));
        }
        Ok(v.get("result").cloned().unwrap_or(Value::Null))
    }

    pub async fn version(&self) -> R<String> {
        let v = self.call("aria2.getVersion", vec![]).await?;
        Ok(v.get("version").and_then(Value::as_str).unwrap_or("").to_string())
    }

    pub async fn add_uri(&self, uris: &[String], options: Value) -> R<String> {
        let v = self.call("aria2.addUri", vec![json!(uris), options]).await?;
        v.as_str()
            .map(String::from)
            .ok_or_else(|| Aria2Error("addUri: no gid".into()))
    }

    pub async fn add_torrent(&self, torrent: &[u8], options: Value) -> R<String> {
        let b64 = base64::engine::general_purpose::STANDARD.encode(torrent);
        let v = self
            .call("aria2.addTorrent", vec![json!(b64), json!([]), options])
            .await?;
        v.as_str()
            .map(String::from)
            .ok_or_else(|| Aria2Error("addTorrent: no gid".into()))
    }

    pub async fn tell_status(&self, gid: &str) -> R<Status> {
        let v = self
            .call("aria2.tellStatus", vec![json!(gid), json!(STATUS_KEYS)])
            .await?;
        serde_json::from_value(v).map_err(|e| Aria2Error(format!("tellStatus decode: {e}")))
    }

    pub async fn pause(&self, gid: &str) -> R<()> {
        self.call("aria2.forcePause", vec![json!(gid)]).await.map(|_| ())
    }

    pub async fn unpause(&self, gid: &str) -> R<()> {
        self.call("aria2.unpause", vec![json!(gid)]).await.map(|_| ())
    }

    pub async fn remove(&self, gid: &str) -> R<()> {
        // forceRemove stops seeding immediately; then drop the result entry.
        let stopped = self.call("aria2.forceRemove", vec![json!(gid)]).await;
        let cleared = self.call("aria2.removeDownloadResult", vec![json!(gid)]).await;
        if stopped.is_ok() || cleared.is_ok() {
            Ok(())
        } else {
            stopped.map(|_| ())
        }
    }

    pub async fn change_global_option(&self, options: Value) -> R<()> {
        if self.call("aria2.changeGlobalOption", vec![options]).await? == "OK" {
            Ok(())
        } else {
            Err(Aria2Error("aria2 rejected global options".into()))
        }
    }

    pub async fn verify_speed_limits(&self, download: u64, upload: u64) -> R<()> {
        let options = self.call("aria2.getGlobalOption", vec![]).await?;
        for (key, expected) in [
            ("max-overall-download-limit", download),
            ("max-overall-upload-limit", upload),
        ] {
            if options[key].as_str().and_then(|v| v.parse::<u64>().ok()) != Some(expected) {
                return Err(Aria2Error("aria2 did not apply the requested speed limits".into()));
            }
        }
        Ok(())
    }

    pub async fn global_stat(&self) -> R<GlobalStat> {
        let v = self.call("aria2.getGlobalStat", vec![]).await?;
        serde_json::from_value(v).map_err(|e| Aria2Error(format!("getGlobalStat decode: {e}")))
    }

    pub async fn save_session(&self) -> R<()> {
        self.call("aria2.saveSession", vec![]).await.map(|_| ())
    }

    pub async fn shutdown(&self) -> R<()> {
        self.call("aria2.forceShutdown", vec![]).await.map(|_| ())
    }
}

const STATUS_KEYS: &[&str] = &[
    "gid",
    "status",
    "totalLength",
    "completedLength",
    "uploadLength",
    "downloadSpeed",
    "uploadSpeed",
    "connections",
    "numSeeders",
    "seeder",
    "errorCode",
    "errorMessage",
    "followedBy",
    "infoHash",
    "files",
    "dir",
    "bittorrent",
];

fn num<'de, D: serde::Deserializer<'de>>(d: D) -> Result<u64, D::Error> {
    let s: Option<String> = Option::deserialize(d)?;
    Ok(s.and_then(|s| s.parse().ok()).unwrap_or(0))
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub gid: String,
    pub status: String,
    #[serde(default, deserialize_with = "num")]
    pub total_length: u64,
    #[serde(default, deserialize_with = "num")]
    pub completed_length: u64,
    #[serde(default, deserialize_with = "num")]
    pub upload_length: u64,
    #[serde(default, deserialize_with = "num")]
    pub download_speed: u64,
    #[serde(default, deserialize_with = "num")]
    pub upload_speed: u64,
    #[serde(default, deserialize_with = "num")]
    pub connections: u64,
    #[serde(default, deserialize_with = "num")]
    pub num_seeders: u64,
    #[serde(default)]
    pub seeder: Option<String>,
    #[serde(default)]
    pub error_code: Option<String>,
    #[serde(default)]
    pub error_message: Option<String>,
    #[serde(default)]
    pub followed_by: Vec<String>,
    #[serde(default)]
    pub info_hash: Option<String>,
    #[serde(default)]
    pub files: Vec<StatusFile>,
    #[serde(default)]
    pub bittorrent: Option<Value>,
}

impl Status {
    pub fn is_seeding(&self) -> bool {
        self.status == "active" && self.seeder.as_deref() == Some("true")
    }

    pub fn torrent_name(&self) -> Option<String> {
        self.bittorrent
            .as_ref()?
            .get("info")?
            .get("name")?
            .as_str()
            .map(String::from)
    }
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct StatusFile {
    pub path: String,
    #[serde(default, deserialize_with = "num")]
    pub length: u64,
    #[serde(default)]
    pub selected: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct GlobalStat {
    #[serde(default, deserialize_with = "num")]
    pub download_speed: u64,
    #[serde(default, deserialize_with = "num")]
    pub upload_speed: u64,
    #[serde(default, deserialize_with = "num")]
    pub num_active: u64,
    #[serde(default, deserialize_with = "num")]
    pub num_waiting: u64,
}

pub struct Aria2 {
    pub rpc: RpcClient,
    pub version: String,
    pub dht_enabled: bool,
    child: tokio::sync::Mutex<Option<Child>>,
}

fn random_secret() -> String {
    let mut b = [0u8; 32];
    rand::rng().fill_bytes(&mut b);
    hex::encode(b)
}

fn free_port() -> std::io::Result<u16> {
    let l = std::net::TcpListener::bind(("127.0.0.1", 0))?;
    Ok(l.local_addr()?.port())
}

pub fn build_args(cfg: &Aria2Config, port: u16, secret: &str, session: &Path, parent_pid: u32) -> Vec<String> {
    let mut a = vec![
        "--no-conf=true".into(),
        "--enable-rpc=true".to_string(),
        "--rpc-listen-all=false".into(),
        format!("--rpc-listen-port={port}"),
        format!("--rpc-secret={secret}"),
        "--rpc-allow-origin-all=false".into(),
        "--rpc-save-upload-metadata=true".into(),
        format!("--dir={}", cfg.dir.display()),
        format!("--save-session={}", session.display()),
        "--save-session-interval=30".into(),
        "--continue=true".into(),
        "--auto-file-renaming=false".into(),
        "--allow-overwrite=false".into(),
        "--file-allocation=none".into(),
        format!("--max-concurrent-downloads={}", cfg.max_concurrent.max(1)),
        "--max-connection-per-server=8".into(),
        "--split=8".into(),
        "--min-split-size=20M".into(),
        // A plain URL must never opt the user into a torrent or metalink,
        // including via an unexpected Content-Type or redirect.
        "--follow-torrent=false".into(),
        "--follow-metalink=false".into(),
        "--pause-metadata=true".into(),
        format!("--enable-dht={}", cfg.enable_dht),
        "--enable-dht6=false".into(),
        format!("--dht-file-path={}", cfg.state_dir.join("dht.dat").display()),
        // Do not advertise tasks over LAN multicast.
        "--bt-enable-lpd=false".into(),
        "--enable-peer-exchange=true".into(),
        format!("--listen-port={}", cfg.bt_listen_ports),
        format!("--dht-listen-port={}", cfg.bt_listen_ports),
        format!("--seed-ratio={:.2}", cfg.seed_ratio.max(0.0)),
        format!("--seed-time={}", cfg.seed_time_minutes),
        format!("--max-overall-download-limit={}", cfg.max_download_limit),
        format!("--max-overall-upload-limit={}", cfg.max_upload_limit),
        format!("--user-agent={}", cfg.user_agent),
        format!("--peer-agent={}", cfg.user_agent),
        format!("--stop-with-process={parent_pid}"),
        "--daemon=false".into(),
        "--quiet=true".into(),
        "--console-log-level=warn".into(),
        "--check-certificate=true".into(),
    ];
    if let Some(ca) = &cfg.ca_certificate {
        a.push(format!("--ca-certificate={}", ca.display()));
    }
    a
}

// A saved per-task option (including pause=false) wins over command-line
// defaults. Read the session as bytes, preserve non-UTF8 paths, and pipe a
// guarded copy through stdin. No second on-disk file with download URLs.
fn paused_session(saved: &[u8]) -> Vec<u8> {
    let mut guarded = Vec::with_capacity(saved.len());
    for line in saved.split(|b| *b == b'\n') {
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        if line.is_empty() || line.starts_with(b"#") {
            continue;
        }
        let option = line[0].is_ascii_whitespace();
        if option {
            let key = line.split(|b| *b == b'=').next().unwrap_or_default().trim_ascii();
            if matches!(
                key,
                b"pause"
                    | b"pause-metadata"
                    | b"follow-torrent"
                    | b"follow-metalink"
                    | b"enable-dht"
                    | b"enable-dht6"
                    | b"bt-enable-lpd"
            ) {
                continue;
            }
        }
        guarded.extend_from_slice(line);
        guarded.push(b'\n');
        if !option {
            guarded.extend_from_slice(
                b" pause=true\n pause-metadata=true\n follow-torrent=false\n follow-metalink=false\n",
            );
        }
    }
    guarded
}

impl Aria2 {
    /// Start aria2 and wait until its RPC answers.
    pub async fn start(cfg: &Aria2Config) -> R<Aria2> {
        std::fs::create_dir_all(&cfg.dir).map_err(|e| Aria2Error(format!("create download dir: {e}")))?;
        std::fs::create_dir_all(&cfg.state_dir).map_err(|e| Aria2Error(format!("create state dir: {e}")))?;
        let session = cfg.state_dir.join("aria2.session");
        let port = free_port().map_err(|e| Aria2Error(e.to_string()))?;
        let secret = random_secret();
        let mut args = build_args(cfg, port, &secret, &session, std::process::id());
        let saved = match tokio::fs::read(&session).await {
            Ok(data) => paused_session(&data),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Err(_) => return Err(Aria2Error("cannot read aria2 session".into())),
        };
        if !saved.is_empty() {
            args.push("--input-file=-".into());
        }
        let mut cmd = Command::new(&cfg.binary);
        cmd.args(&args)
            .stdin(if saved.is_empty() {
                Stdio::null()
            } else {
                Stdio::piped()
            })
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .kill_on_drop(true);
        genome_tools::runner::hide_console(&mut cmd);
        let mut child = cmd.spawn().map_err(|e| Aria2Error(format!("start aria2c: {e}")))?;
        if let Some(mut input) = child.stdin.take() {
            tokio::time::timeout(Duration::from_secs(10), input.write_all(&saved))
                .await
                .map_err(|_| Aria2Error("aria2 session input timeout".into()))?
                .map_err(|_| Aria2Error("cannot restore aria2 session".into()))?;
        }
        let rpc = RpcClient::new(port, &secret);
        let mut last_err = String::new();
        for _ in 0..50 {
            tokio::time::sleep(Duration::from_millis(100)).await;
            match rpc.version().await {
                Ok(version) => {
                    rpc.verify_speed_limits(cfg.max_download_limit, cfg.max_upload_limit)
                        .await?;
                    let options = rpc.call("aria2.getGlobalOption", vec![]).await?;
                    let expected_dht = if cfg.enable_dht { "true" } else { "false" };
                    if options["enable-dht"] != expected_dht
                        || options["enable-dht6"] != "false"
                        || options["bt-enable-lpd"] != "false"
                        || options["pause-metadata"] != "true"
                    {
                        return Err(Aria2Error("cannot verify aria2 peer discovery policy".into()));
                    }
                    return Ok(Aria2 {
                        rpc,
                        version,
                        dht_enabled: cfg.enable_dht,
                        child: tokio::sync::Mutex::new(Some(child)),
                    });
                }
                Err(e) => last_err = e.0,
            }
        }
        Err(Aria2Error(format!("aria2 did not become ready: {last_err}")))
    }

    pub async fn stop(&self) {
        let _ = self.rpc.save_session().await;
        let _ = self.rpc.shutdown().await;
        if let Some(mut c) = self.child.lock().await.take() {
            if tokio::time::timeout(Duration::from_secs(5), c.wait()).await.is_err() {
                let _ = c.kill().await;
            }
        }
    }

    pub async fn is_running(&self) -> bool {
        match self.child.lock().await.as_mut() {
            Some(c) => matches!(c.try_wait(), Ok(None)),
            None => false,
        }
    }

    /// Last resort when a safety control could not be applied. Only the
    /// specific child we spawned can be stopped here.
    pub async fn terminate(&self) {
        if let Some(mut c) = self.child.lock().await.take() {
            let _ = c.kill().await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn args_are_local_only_with_secret() {
        let cfg = Aria2Config {
            binary: "aria2c".into(),
            dir: "/dl".into(),
            state_dir: "/st".into(),
            max_concurrent: 3,
            bt_listen_ports: "6881-6889".into(),
            enable_dht: true,
            seed_ratio: 1.0,
            seed_time_minutes: 60,
            max_download_limit: 0,
            max_upload_limit: 0,
            user_agent: "GenomeDock/0.1".into(),
            ca_certificate: None,
        };
        let a = build_args(&cfg, 12345, "s3cret", Path::new("/st/aria2.session"), 42);
        assert!(a.contains(&"--rpc-listen-all=false".to_string()));
        assert!(a.contains(&"--rpc-secret=s3cret".to_string()));
        assert!(a.contains(&"--stop-with-process=42".to_string()));
        assert!(a.contains(&"--allow-overwrite=false".to_string()));
        assert!(a.contains(&"--no-conf=true".to_string()));
        assert!(a.contains(&"--follow-torrent=false".to_string()));
        assert!(a.contains(&"--follow-metalink=false".to_string()));
        assert!(a.contains(&"--pause-metadata=true".to_string()));
        assert!(!a.iter().any(|x| x.starts_with("--input-file")));
    }

    #[test]
    fn restored_tasks_cannot_start_or_opt_into_bt_by_inherited_options() {
        let raw = b"file.torrent\r\n pause=false\r\n gid=1234\r\n follow-torrent=mem\r\nhttp://127.0.0.1/file\n\tpause =false\n follow-metalink=true\n";
        let safe = String::from_utf8(paused_session(raw)).unwrap();
        assert_eq!(safe.matches(" pause=true\n").count(), 2);
        assert_eq!(safe.matches(" follow-torrent=false\n").count(), 2);
        assert_eq!(safe.matches(" follow-metalink=false\n").count(), 2);
        assert!(safe.contains(" gid=1234\n"));
        assert!(!safe.contains("pause=false"));
        assert!(!safe.contains("=mem"));
    }

    #[test]
    fn status_parses_string_numbers() {
        let s: Status = serde_json::from_value(json!({
            "gid": "abc", "status": "active", "totalLength": "100", "completedLength": "40",
            "uploadLength": "7", "downloadSpeed": "10", "seeder": "true",
            "bittorrent": {"info": {"name": "ref.fa"}}
        }))
        .unwrap();
        assert_eq!(s.total_length, 100);
        assert_eq!(s.upload_length, 7);
        assert!(s.is_seeding());
        assert_eq!(s.torrent_name().as_deref(), Some("ref.fa"));
        assert_eq!(s.connections, 0);
    }
}
