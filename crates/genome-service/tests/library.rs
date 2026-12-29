// SPDX-License-Identifier: AGPL-3.0-only
//! Only synthetic registrations. A review must not create jobs, follow new
//! links or send recorded digests, SAM headers or paths to the UI.
use genome_core::model::QuickcheckStatus;
use genome_service::config::{AppConfig, Mode};
use genome_service::library::{self, Access};
use genome_service::{files, jobs, App};
use std::fs;
use std::path::Path;
use std::sync::Arc;

async fn start(home: &Path, root: &Path) -> Arc<App> {
    let cfg = AppConfig {
        mode: Mode::Server,
        data_dir: home.join("data"),
        public_dir: home.join("public"),
        engine_dirs: vec![],
        allowed_roots: vec![root.into()],
        allow_private_downloads: false,
        platform_label: "test".into(),
        usage_optout_markers: vec![],
    };
    cfg.ensure_dirs().unwrap();
    genome_storage::Db::open(&cfg.db_path())
        .unwrap()
        .with(|c| genome_storage::settings::set(c, "offline", &true))
        .unwrap();
    App::start(cfg).await.unwrap()
}

const CONTENT: &[u8] = b">private_header\nACGT\n";

#[tokio::test]
async fn oversized_library_never_returns_a_partial_snapshot() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("empty");
    fs::create_dir(&dir).unwrap();
    let app = start(tmp.path(), &dir).await;
    app.db
        .with(|c| {
            c.execute_batch(
                "WITH RECURSIVE seq(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM seq WHERE i<10001)
             INSERT INTO files(id, display_name, canonical_path, format, byte_size, created_at)
             SELECT 'file'||i, 'test.fa', 'fake'||i, 'fasta', 1, '2026-01-01' FROM seq;",
            )
            .unwrap();
            Ok(())
        })
        .unwrap();
    assert_eq!(
        library::check(&app).await.unwrap_err().code,
        genome_core::ErrorCode::InvalidInput
    );
    assert_eq!(jobs::list(&app, "all", 1, 10).await.unwrap().1, 0);
    app.stop().await;
}

async fn add(app: &Arc<App>, path: &Path, digest: Option<&str>) -> String {
    fs::write(path, CONTENT).unwrap();
    let f = files::register(app, path.to_str().unwrap(), true).await.unwrap();
    if let Some(sha) = digest {
        app.db
            .with(|c| genome_storage::files::set_sha256(c, &f.id, sha))
            .unwrap();
    }
    f.id
}

#[tokio::test]
async fn check_groups_exact_and_partial_evidence_and_excludes_stale_members() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("private_directory");
    fs::create_dir(&dir).unwrap();
    let app = start(tmp.path(), &dir).await;
    assert!(library::check(&app).await.unwrap().items.is_empty());
    let sha = "ab".repeat(32);
    let a = add(&app, &dir.join("one.fa"), Some(&sha)).await;
    let b = add(&app, &dir.join("two.fa"), Some(&sha.to_ascii_uppercase())).await;
    let c = add(&app, &dir.join("three.fa"), Some(&"fe".repeat(32))).await;
    let d = add(&app, &dir.join("four.fa"), Some("invalid")).await;
    let e = add(&app, &dir.join("five.fa"), Some(&sha)).await;
    let f = add(&app, &dir.join("six.fa"), Some(&sha)).await;
    app.db
        .with(|conn| genome_storage::files::set_quickcheck(conn, &f, QuickcheckStatus::Failed))
        .unwrap();
    fs::write(dir.join("five.fa"), b"replaced").unwrap();
    fs::rename(dir.join("six.fa"), dir.join("moved.fa")).unwrap();
    let result = library::check(&app).await.unwrap();
    assert_eq!(result.items.len(), 6);
    let item = |id: &str| result.items.iter().find(|x| x.id == id).unwrap();
    assert_eq!(item(&a).same_group, Some(1));
    assert_eq!(item(&b).same_group, Some(1));
    assert_eq!(item(&c).same_group, None);
    assert!(item(&c).has_digest);
    assert!(!item(&d).has_digest);
    for id in [&a, &b, &c, &d] {
        assert_eq!(item(id).size_group, Some(1));
        assert_eq!(item(id).access, Access::Available);
    }
    assert_eq!(item(&e).access, Access::Changed);
    assert_eq!(item(&f).access, Access::Missing);
    for id in [&e, &f] {
        assert!(!item(id).has_digest);
        assert!(!item(id).quickcheck_failed);
        assert!(item(id).same_group.is_none() && item(id).size_group.is_none());
    }
    let wire = serde_json::to_string(&result).unwrap();
    for secret in [
        &sha[..],
        "private_directory",
        "private_header",
        "canonical_path",
        "invalid",
        "sha256",
    ] {
        assert!(!wire.contains(secret), "review leaked internal metadata");
    }
    files::remove(&app, &d).await.unwrap();
    let updated = library::check(&app).await.unwrap();
    assert_eq!(updated.items.len(), 5);
    assert!(updated.items.iter().all(|i| i.size_group.is_none()));
    for name in ["one.fa", "two.fa", "three.fa", "four.fa", "moved.fa"] {
        assert_eq!(fs::read(dir.join(name)).unwrap(), CONTENT);
    }
    assert_eq!(jobs::list(&app, "all", 1, 10).await.unwrap().1, 0);
    app.stop().await;
}

#[tokio::test]
async fn an_old_root_or_redirect_is_not_a_current_grant() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("old_private_root");
    let safe = tmp.path().join("new_empty_root");
    fs::create_dir(&dir).unwrap();
    fs::create_dir(&safe).unwrap();
    let app = start(tmp.path(), &dir).await;
    let file = dir.join("restricted.fa");
    let sha = "ac".repeat(32);
    add(&app, &file, Some(&sha)).await;
    #[cfg(unix)]
    {
        fs::rename(&file, dir.join("real.fa")).unwrap();
        std::os::unix::fs::symlink(dir.join("real.fa"), &file).unwrap();
        assert_eq!(library::check(&app).await.unwrap().items[0].access, Access::Unavailable);
    }
    app.stop().await;
    drop(app);
    let app = start(tmp.path(), &safe).await;
    let result = library::check(&app).await.unwrap();
    assert_eq!(result.items[0].access, Access::Unavailable);
    assert!(!result.items[0].has_digest);
    assert!(!serde_json::to_string(&result).unwrap().contains("old_private_root"));
    app.stop().await;
}
