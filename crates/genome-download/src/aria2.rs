// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Viper-Boss and GenomeDock contributors

//! Managed aria2 daemon and its JSON-RPC client.
//!
//! * RPC listens on 127.0.0.1 only, on a random port, with a random
//!   256-bit secret that only the Rust backend knows (never the web UI).
//! * `--stop-with-process` makes aria2 exit if GenomeDock dies.
//! * Downloads are restricted to the public-resources directory.

use base64::Engine as _;
use rand::RngCore;
use serde::Deserialize;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;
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
        self.call("aria2.changeGlobalOption", vec![options]).await.map(|_| ())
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
        "--follow-torrent=mem".into(),
        "--follow-metalink=mem".into(),
        format!("--enable-dht={}", cfg.enable_dht),
        "--enable-dht6=false".into(),
        format!("--dht-file-path={}", cfg.state_dir.join("dht.dat").display()),
        "--bt-enable-lpd=true".into(),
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
    if session.exists() {
        a.push(format!("--input-file={}", session.display()));
    }
    a
}

impl Aria2 {
    /// Start aria2 and wait until its RPC answers.
    pub async fn start(cfg: &Aria2Config) -> R<Aria2> {
        std::fs::create_dir_all(&cfg.dir).map_err(|e| Aria2Error(format!("create download dir: {e}")))?;
        std::fs::create_dir_all(&cfg.state_dir).map_err(|e| Aria2Error(format!("create state dir: {e}")))?;
        let session = cfg.state_dir.join("aria2.session");
        let port = free_port().map_err(|e| Aria2Error(e.to_string()))?;
        let secret = random_secret();
        let args = build_args(cfg, port, &secret, &session, std::process::id());
        let mut cmd = Command::new(&cfg.binary);
        cmd.args(&args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .kill_on_drop(true);
        genome_tools::runner::hide_console(&mut cmd);
        let child = cmd.spawn().map_err(|e| Aria2Error(format!("start aria2c: {e}")))?;
        let rpc = RpcClient::new(port, &secret);
        let mut last_err = String::new();
        for _ in 0..50 {
            tokio::time::sleep(Duration::from_millis(100)).await;
            match rpc.version().await {
                Ok(version) => {
                    return Ok(Aria2 {
                        rpc,
                        version,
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
        assert!(!a.iter().any(|x| x.starts_with("--input-file")));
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
