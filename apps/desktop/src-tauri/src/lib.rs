// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Viper-Boss and GenomeDock contributors

//! Desktop shell. It starts the same GenomeDock service the NAS build uses
//! and serves the API on 127.0.0.1 (random port) protected by a random
//! bearer token that only this webview receives. Nothing listens on the
//! network; personal data never leaves the machine.

use genome_api::auth::{random_token, AuthMode};
use genome_api::ApiState;
use genome_service::config::{AppConfig, Mode, USAGE_OPTOUT_FILE};
use genome_service::App;
use serde::Serialize;
use std::path::PathBuf;
use std::sync::Arc;
use tauri::{Manager, RunEvent};
use tauri_plugin_dialog::DialogExt;

#[derive(Clone, Serialize)]
struct BackendInfo {
    base_url: String,
    token: String,
}

struct Backend {
    info: BackendInfo,
    app: Arc<App>,
    shutdown: tokio::sync::watch::Sender<bool>,
}

#[tauri::command]
fn backend_info(state: tauri::State<'_, Backend>) -> BackendInfo {
    state.info.clone()
}

/// True when an installed Xunlei/Thunder client registered `thunder://`.
#[tauri::command]
fn thunder_available() -> bool {
    #[cfg(windows)]
    {
        use winreg::enums::HKEY_CLASSES_ROOT;
        winreg::RegKey::predef(HKEY_CLASSES_ROOT)
            .open_subkey("thunder\\shell\\open\\command")
            .is_ok()
    }
    #[cfg(not(windows))]
    {
        false
    }
}

fn engine_dirs(app: &tauri::App) -> Vec<PathBuf> {
    let mut v = Vec::new();
    if let Ok(res) = app.path().resource_dir() {
        v.push(res.join("resources").join("engines"));
        v.push(res.join("engines"));
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(d) = exe.parent() {
            v.push(d.join("engines"));
        }
    }
    v
}

pub fn run() {
    let _ = tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info,tower_http=warn".into()),
        )
        .try_init();

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            // User data lives outside the installation directory.
            let data_dir = app.path().app_local_data_dir()?;
            let public_dir = std::env::var_os("GENOMEDOCK_PUBLIC_DIR")
                .map(PathBuf::from)
                .unwrap_or_else(|| data_dir.join("public"));
            let cfg = AppConfig {
                mode: Mode::Desktop,
                data_dir,
                public_dir,
                engine_dirs: engine_dirs(app),
                allowed_roots: vec![],
                allow_private_downloads: false,
                platform_label: format!("{} {} (desktop)", std::env::consts::OS, std::env::consts::ARCH),
                // written by the Windows installer when the user declines the
                // anonymous statistics (see windows/installer-hooks.nsh)
                usage_optout_markers: std::env::current_exe()
                    .ok()
                    .and_then(|e| e.parent().map(|d| d.join(USAGE_OPTOUT_FILE)))
                    .into_iter()
                    .collect(),
            };
            let started = tauri::async_runtime::block_on(async {
                #[cfg(feature = "offline-first")]
                let start = App::start_offline_by_default(cfg);
                #[cfg(not(feature = "offline-first"))]
                let start = App::start(cfg);
                let a = start.await?;
                let l = tokio::net::TcpListener::bind(("127.0.0.1", 0))
                    .await?;
                Ok::<_, genome_core::AppError>((a, l))
            });
            let (backend_app, listener) = match started {
                Ok(pair) => pair,
                Err(error) => {
                    // A second launch must not panic during setup or open a
                    // disconnected workspace. Keep the UI thread responsive.
                    for window in app.webview_windows().values() {
                        let _ = window.hide();
                    }
                    let handle = app.handle().clone();
                    let message = if error.code == genome_core::ErrorCode::InUse {
                        format!("{}\n\n{}", error.message_zh, error.message_en)
                    } else {
                        "无法启动本地服务，请检查数据目录权限后重试。\n\nCould not start the local service. Check data directory permissions and retry.".to_owned()
                    };
                    app.dialog().message(message).title("GenomeDock").show(move |_| handle.exit(1));
                    return Ok(());
                }
            };
            let port = listener.local_addr()?.port();
            let token = random_token();
            let (tx, mut rx) = tokio::sync::watch::channel(false);
            let state = ApiState {
                app: backend_app.clone(),
                auth: AuthMode::Token(token.clone()),
                limiter: Default::default(),
            };
            tauri::async_runtime::spawn(async move {
                let shutdown = async move {
                    let _ = rx.changed().await;
                };
                if let Err(e) = genome_api::serve(listener, state, shutdown).await {
                    tracing::error!(error = %e, "API server stopped");
                }
            });
            tracing::info!(port, "GenomeDock desktop backend ready on 127.0.0.1");
            app.manage(Backend {
                info: BackendInfo {
                    base_url: format!("http://127.0.0.1:{port}"),
                    token,
                },
                app: backend_app,
                shutdown: tx,
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![backend_info, thunder_available])
        .build(tauri::generate_context!())
        .expect("error while building GenomeDock")
        .run(|handle, event| {
            if let RunEvent::Exit = event {
                if let Some(b) = handle.try_state::<Backend>() {
                    let _ = b.shutdown.send(true);
                    tauri::async_runtime::block_on(b.app.stop());
                }
            }
        });
}
