// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Viper-Boss and GenomeDock contributors

//! Starts a real aria2c (skipped if unavailable) and downloads a file from a
//! local test HTTP server through the JSON-RPC interface.

use genome_download::aria2::{Aria2, Aria2Config};
use serde_json::json;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

#[tokio::test]
async fn aria2_downloads_over_rpc() {
    let Some((bin, _)) = genome_tools::engine::locate("aria2c", &[]) else {
        eprintln!("aria2c not found — skipping");
        return;
    };
    let body: Vec<u8> = (0..300_000u32).map(|i| (i % 253) as u8).collect();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let served = body.clone();
    tokio::spawn(async move {
        loop {
            let Ok((mut s, _)) = listener.accept().await else { break };
            let data = served.clone();
            tokio::spawn(async move {
                let mut buf = [0u8; 4096];
                let _ = s.read(&mut buf).await;
                let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nContent-Type: application/octet-stream\r\nConnection: close\r\n\r\n", data.len());
                let _ = s.write_all(head.as_bytes()).await;
                let _ = s.write_all(&data).await;
            });
        }
    });

    let dir = tempfile::tempdir().unwrap();
    let cfg = Aria2Config {
        binary: bin,
        dir: dir.path().join("dl"),
        state_dir: dir.path().join("state"),
        max_concurrent: 2,
        bt_listen_ports: "46881-46889".into(),
        enable_dht: false,
        seed_ratio: 0.0,
        seed_time_minutes: 0,
        max_download_limit: 4_194_304,
        max_upload_limit: 65_536,
        user_agent: "GenomeDock-test".into(),
        ca_certificate: None,
    };
    std::fs::create_dir_all(&cfg.state_dir).unwrap();
    let restored = "f000000000000042";
    std::fs::write(
        cfg.state_dir.join("aria2.session"),
        format!("http://127.0.0.1:{port}/test.bin\n gid={restored}\n pause=false\n follow-torrent=mem\n"),
    )
    .unwrap();
    let a = Aria2::start(&cfg).await.expect("aria2 start");
    assert!(a.version.starts_with('1'));
    a.rpc.verify_speed_limits(4_194_304, 65_536).await.unwrap();
    let before = a.rpc.tell_status(restored).await.unwrap();
    assert_eq!(before.status, "paused");
    assert_eq!(before.completed_length, 0);
    assert!(!cfg.dir.join("test.bin").exists());
    let options = a.rpc.call("aria2.getOption", vec![json!(restored)]).await.unwrap();
    assert_eq!(options["follow-torrent"], "false");
    assert_eq!(options["follow-metalink"], "false");
    a.rpc.remove(restored).await.unwrap();
    a.rpc
        .change_global_option(json!({
            "max-overall-upload-limit": "1", "max-overall-download-limit": "2097152"
        }))
        .await
        .unwrap();
    a.rpc.verify_speed_limits(2_097_152, 1).await.unwrap();
    assert!(a.rpc.verify_speed_limits(2_097_152, 0).await.is_err());
    let gid = a
        .rpc
        .add_uri(&[format!("http://127.0.0.1:{port}/test.bin")], json!({"split": "1"}))
        .await
        .unwrap();
    let mut done = false;
    for _ in 0..100 {
        tokio::time::sleep(Duration::from_millis(100)).await;
        let s = a.rpc.tell_status(&gid).await.unwrap();
        if s.status == "complete" {
            assert_eq!(s.completed_length, body.len() as u64);
            done = true;
            break;
        }
        assert_ne!(s.status, "error", "{:?}", s.error_message);
    }
    assert!(done, "download did not complete");
    assert_eq!(std::fs::read(dir.path().join("dl/test.bin")).unwrap(), body);
    let g = a.rpc.global_stat().await.unwrap();
    assert_eq!(g.num_active, 0);
    a.stop().await;
    assert!(!a.is_running().await);
}
