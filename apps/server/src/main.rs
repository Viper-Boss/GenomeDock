// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Viper-Boss and GenomeDock contributors
//
// GenomeDock is free software: you can redistribute it and/or modify it
// under the terms of the GNU Affero General Public License version 3 as
// published by the Free Software Foundation. If you run a modified version
// on a server, you must offer its users the corresponding source code
// (AGPL-3.0 §13). See LICENSE.

//! `genomedock-server`: the NAS / Docker / Linux entry point.

use clap::{Parser, Subcommand};
use genome_api::auth::AuthMode;
use genome_api::ApiState;
use genome_service::config::{AppConfig, Mode, USAGE_OPTOUT_FILE};
use genome_service::App;
use std::io::Read;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;

#[derive(Parser)]
#[command(
    name = "genomedock-server",
    version,
    about = "GenomeDock — personal genome data manager (server / NAS)"
)]
struct Cli {
    #[command(subcommand)]
    cmd: Option<Cmd>,
}

#[derive(clap::Args, Clone)]
struct ServeArgs {
    /// Application data directory (database, logs, identity)
    #[arg(long, env = "GENOMEDOCK_DATA_DIR", default_value = "./genomedock-data")]
    data_dir: PathBuf,
    /// Public resources directory (reference genomes, downloads)
    #[arg(long, env = "GENOMEDOCK_PUBLIC_DIR")]
    public_dir: Option<PathBuf>,
    /// Address to listen on
    #[arg(long, env = "GENOMEDOCK_BIND", default_value = "0.0.0.0")]
    bind: String,
    #[arg(long, env = "GENOMEDOCK_PORT", default_value_t = 17878)]
    port: u16,
    /// Directories users may register genome files from / write outputs to.
    /// Repeat the flag, or use the OS path-list separator in the env var.
    #[arg(long = "root", env = "GENOMEDOCK_ROOTS", value_delimiter = ':')]
    roots: Vec<PathBuf>,
    /// Extra directories that contain bundled engines (samtools, aria2c …)
    #[arg(long = "engine-dir", env = "GENOMEDOCK_ENGINE_DIR", value_delimiter = ':')]
    engine_dirs: Vec<PathBuf>,
    /// Allow downloads from LAN / private addresses (SSRF protection off)
    #[arg(long, env = "GENOMEDOCK_ALLOW_PRIVATE_DOWNLOADS", default_value_t = false)]
    allow_private_downloads: bool,
    /// Platform label shown in the UI (e.g. "fnOS x86_64")
    #[arg(long, env = "GENOMEDOCK_PLATFORM")]
    platform: Option<String>,
    /// "off" declines the anonymous usage statistics for this installation
    /// (same as answering "no" in an installer; can be re-enabled in the UI)
    #[arg(long, env = "GENOMEDOCK_USAGE_STATS")]
    usage_stats: Option<String>,
    /// Require HTTPS for session cookies when served behind TLS termination.
    #[arg(long, env = "GENOMEDOCK_SECURE_COOKIE", default_value_t = false)]
    secure_cookie: bool,
    /// Exact reverse proxy peer allowed to overwrite X-Real-IP for login limits.
    #[arg(long, env = "GENOMEDOCK_TRUSTED_PROXY")]
    trusted_proxy: Option<std::net::IpAddr>,
}

#[derive(Subcommand)]
enum Cmd {
    /// Run the web UI and API (default)
    Serve(ServeArgs),
    /// Create or reset the admin account (reads the password from stdin)
    SetPassword {
        #[arg(long, env = "GENOMEDOCK_DATA_DIR", default_value = "./genomedock-data")]
        data_dir: PathBuf,
        #[arg(long, default_value = "admin")]
        username: String,
        /// Read the password from this environment variable instead of stdin
        #[arg(long)]
        password_env: Option<String>,
    },
    /// Create a deterministic web-seed torrent for a verified PUBLIC file
    MakeTorrent {
        #[arg(long)]
        file: PathBuf,
        /// Name inside the torrent (defaults to the file name)
        #[arg(long)]
        name: Option<String>,
        /// Official HTTPS URL(s) used as BEP 19 web seeds
        #[arg(long = "webseed", required = true)]
        webseeds: Vec<String>,
        #[arg(long = "tracker")]
        trackers: Vec<String>,
        #[arg(long)]
        out: PathBuf,
    },
}

fn default_engine_dirs() -> Vec<PathBuf> {
    let mut v = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            v.push(dir.join("engines"));
            v.push(dir.join("..").join("engines"));
        }
    }
    v
}

fn platform_label() -> String {
    format!("{} {}", std::env::consts::OS, std::env::consts::ARCH)
}

async fn serve(a: ServeArgs) -> Result<(), Box<dyn std::error::Error>> {
    let mut engine_dirs = a.engine_dirs.clone();
    engine_dirs.extend(default_engine_dirs());
    let data_dir = a.data_dir.clone();
    std::fs::create_dir_all(&data_dir)?;
    let public_dir = a.public_dir.clone().unwrap_or_else(|| data_dir.join("public"));
    if a.usage_stats
        .as_deref()
        .is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "off" | "false" | "0" | "no"))
    {
        let marker = data_dir.join(USAGE_OPTOUT_FILE);
        if !marker.exists() {
            std::fs::write(&marker, b"declined via GENOMEDOCK_USAGE_STATS\n")?;
        }
    }
    let roots: Vec<PathBuf> = a.roots.iter().filter(|r| !r.as_os_str().is_empty()).cloned().collect();
    if roots.is_empty() {
        tracing::warn!("no --root directories configured: only the public resources directory is accessible");
    }
    let cfg = AppConfig {
        mode: Mode::Server,
        data_dir,
        public_dir,
        engine_dirs,
        allowed_roots: roots,
        allow_private_downloads: a.allow_private_downloads,
        platform_label: a.platform.clone().unwrap_or_else(platform_label),
        usage_optout_markers: vec![],
    };
    let app: Arc<App> = App::start(cfg).await?;
    let addr: SocketAddr = format!("{}:{}", a.bind, a.port).parse()?;
    let listener = tokio::net::TcpListener::bind(addr).await?;
    let setup = !app.db.call(|db| genome_storage::auth::admin_exists(db)).await?;
    let policy = genome_api::auth::ServerPolicy::new(&app.cfg.data_dir, setup, a.secure_cookie, a.trusted_proxy)?;
    if setup {
        tracing::info!("Admin setup requires the local code in the data directory under .service/setup-code");
    }
    tracing::info!(
        "GenomeDock {} listening on http://{}",
        genome_core::VERSION,
        listener.local_addr()?
    );
    let state = ApiState {
        app: app.clone(),
        auth: AuthMode::Session(Arc::new(policy)),
        limiter: Default::default(),
    };
    let shutdown = async {
        let ctrl_c = tokio::signal::ctrl_c();
        #[cfg(unix)]
        {
            let mut term =
                tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()).expect("signal handler");
            tokio::select! { _ = ctrl_c => {}, _ = term.recv() => {} }
        }
        #[cfg(not(unix))]
        {
            let _ = ctrl_c.await;
        }
        tracing::info!("shutting down");
    };
    genome_api::serve(listener, state, shutdown).await?;
    app.stop().await;
    Ok(())
}

fn set_password(
    data_dir: PathBuf,
    username: String,
    password_env: Option<String>,
) -> Result<(), Box<dyn std::error::Error>> {
    let pw = match password_env {
        Some(var) => std::env::var(&var).map_err(|_| format!("environment variable {var} is not set"))?,
        None => {
            let mut s = String::new();
            std::io::stdin().read_to_string(&mut s)?;
            s.trim_end_matches(['\r', '\n']).to_string()
        }
    };
    genome_api::auth::validate_username(&username).map_err(|e| e.message_en)?;
    let hash = genome_api::auth::hash_password(&pw).map_err(|e| e.message_en)?;
    std::fs::create_dir_all(&data_dir)?;
    let db = genome_storage::Db::open(&data_dir.join("genomedock.db")).map_err(|e| e.to_string())?;
    db.with(|c| genome_storage::auth::set_admin(c, &username, &hash))
        .map_err(|e| e.to_string())?;
    println!("admin account saved; existing sessions were signed out");
    Ok(())
}

fn make_torrent(
    file: PathBuf,
    name: Option<String>,
    webseeds: Vec<String>,
    trackers: Vec<String>,
    out: PathBuf,
) -> Result<(), Box<dyn std::error::Error>> {
    for w in &webseeds {
        if !w.starts_with("https://") {
            return Err(format!("web seed must be an https:// URL: {w}").into());
        }
    }
    let name = name.unwrap_or_else(|| {
        file.file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default()
    });
    let total = std::fs::metadata(&file)?.len();
    let mut last = 0u64;
    let t = genome_download::torrent::create_from_file(&file, &name, &webseeds, &trackers, |done| {
        if done - last > (1 << 30) || done == total {
            eprintln!("hashed {:.1}%", done as f64 / total.max(1) as f64 * 100.0);
            last = done;
        }
        true
    })?;
    if out.exists() {
        return Err(format!("{} already exists", out.display()).into());
    }
    std::fs::write(&out, &t.torrent)?;
    println!(
        "{}",
        serde_json::to_string_pretty(&serde_json::json!({
            "info_hash": t.info_hash,
            "torrent_file": out.file_name().map(|n| n.to_string_lossy().to_string()),
            "trackers": trackers,
            "piece_length": t.piece_length,
            "length": t.length,
            "magnet": t.magnet(&name),
        }))?
    );
    Ok(())
}

fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info,tower_http=warn".into()),
        )
        .init();
    let cli = Cli::parse();
    let res = match cli.cmd {
        Some(Cmd::SetPassword {
            data_dir,
            username,
            password_env,
        }) => set_password(data_dir, username, password_env),
        Some(Cmd::MakeTorrent {
            file,
            name,
            webseeds,
            trackers,
            out,
        }) => make_torrent(file, name, webseeds, trackers, out),
        other => {
            let args = match other {
                Some(Cmd::Serve(a)) => a,
                _ => match Cli::try_parse_from(["genomedock-server", "serve"]) {
                    Ok(Cli {
                        cmd: Some(Cmd::Serve(a)),
                    }) => a,
                    _ => unreachable!(),
                },
            };
            tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .build()
                .expect("runtime")
                .block_on(serve(args))
        }
    };
    if let Err(e) = res {
        eprintln!("error: {e}");
        std::process::exit(1);
    }
}
