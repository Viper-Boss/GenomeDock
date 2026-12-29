// SPDX-License-Identifier: AGPL-3.0-only
use super::*;
use crate::config::{AppConfig, Mode};
use std::{fs, io::Write};
use zip::{write::SimpleFileOptions, ZipWriter};

const TEXT:&str="# WeGene GRCh37 plus strand\n# rsid\tchromosome\tposition\tgenotype\nrs1\t1\t1\tAA\nrs2\t1\t2\tGT\nrs3\t2\t3\tCC\nrs4\t2\t4\tCT\nrs5\t3\t5\t--\nrs12913832\t15\t28365618\tAG\n";
fn input(path: &Path) -> Value {
    json!({"path":path,"format":"wegene","assembly":"GRCh37","measured":true,"forward":true})
}
async fn review(app: &Arc<App>, file: Value) -> AppResult<Value> {
    preview(
        app,
        serde_json::from_value(json!({"chip":file,"consent":true,"minor":"none","research_only":true})).unwrap(),
    )
    .await
}
fn zip(path: &Path, entries: &[&str]) {
    let mut writer = ZipWriter::new(File::create(path).unwrap());
    for name in entries {
        writer.start_file(*name, SimpleFileOptions::default()).unwrap();
        writer.write_all(TEXT.as_bytes()).unwrap();
    }
    writer.finish().unwrap();
}
fn pair(a: &Value, b: &Value) -> Value {
    json!({"left":a,"right":b,"consent_left":true,"consent_right":true,"minor":"authorized","distinct":true,"research_only":true})
}
async fn run(app: &Arc<App>, req: Value) -> AppResult<Value> {
    compare(app, serde_json::from_value(req).unwrap()).await
}

#[tokio::test]
async fn private_chip_review_is_bounded_read_only_and_revalidated() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("public");
    let cfg = AppConfig {
        mode: Mode::Server,
        data_dir: tmp.path().join("data"),
        public_dir: dir.clone(),
        engine_dirs: vec![],
        allowed_roots: vec![],
        allow_private_downloads: false,
        platform_label: "synthetic".into(),
        usage_optout_markers: vec![],
    };
    cfg.ensure_dirs().unwrap();
    genome_storage::Db::open(&cfg.db_path())
        .unwrap()
        .with(|db| genome_storage::settings::set(db, "offline", &true))
        .unwrap();
    let app = App::start(cfg).await.unwrap();
    let a = dir.join("private_demo.txt");
    let b = dir.join("compare.tsv.gz");
    fs::write(&a, TEXT).unwrap();
    let mut gz = flate2::write::GzEncoder::new(File::create(&b).unwrap(), flate2::Compression::fast());
    let second =
        "# rsid\tchromosome\tposition\tallele1\tallele2\na\t1\t1\tG\tG\nb\t1\t2\tT\tG\nc\t2\t3\tC\tT\nd\t2\t4\tA\tC\n";
    gz.write_all(second.as_bytes()).unwrap();
    gz.finish().unwrap();
    let before = fs::read(&b).unwrap();
    let mut left = input(&a);
    let mut right = input(&b);
    right["format"] = json!("ancestry");
    let outside = tmp.path().join("unauthorized.txt");
    fs::write(&outside, TEXT).unwrap();
    assert_eq!(
        review(&app, input(&outside)).await.unwrap_err().code,
        ErrorCode::PathForbidden
    );
    let mut unknown = left.clone();
    unknown["measured"] = json!(false);
    let info = review(&app, unknown.clone()).await.unwrap();
    assert_eq!(info["eligible"], 0);
    unknown["token"] = info["token"].clone();
    let original = review(&app, left.clone()).await.unwrap();
    assert!(!original.to_string().contains("private_demo"));
    assert_eq!(original["eligible"], 5);
    left["token"] = original["token"].clone();
    right["token"] = review(&app, right.clone()).await.unwrap()["token"].clone();
    assert!(run(&app, pair(&unknown, &right)).await.is_err());
    let mut tamper = unknown;
    tamper["measured"] = json!(true);
    assert_eq!(
        run(&app, pair(&tamper, &right)).await.unwrap_err().code,
        ErrorCode::Conflict
    );
    for key in ["consent_left", "consent_right", "research_only", "distinct", "minor"] {
        let mut req = pair(&left, &right);
        req[key] = if key == "minor" {
            json!("unauthorized")
        } else {
            json!(false)
        };
        assert_eq!(run(&app, req).await.unwrap_err().code, ErrorCode::Forbidden);
    }
    let mut wrong = right.clone();
    wrong["assembly"] = json!("GRCh38");
    assert!(run(&app, pair(&left, &wrong)).await.is_err());
    let result = run(&app, pair(&left, &right)).await.unwrap();
    assert!(result.get("filter").is_none());
    let mut invalid = pair(&left, &right);
    invalid["allow_unfiltered"] = json!(true);
    assert_eq!(run(&app, invalid).await.unwrap_err().code, ErrorCode::InvalidInput);
    assert_eq!(result["comparable"], 3);
    for field in ["ibs0", "ibs1", "ibs2", "incompatible"] {
        assert_eq!(result[field], 1);
    }
    assert_eq!(result["represented"], 2);
    for secret in ["token", "genotype", "private_demo", "rs12913832", "28365618"] {
        assert!(!result.to_string().contains(secret));
    }
    for allow in [false, true] {
        let req = serde_json::from_value(
            json!({"chip":left,"consent":true,"minor":"none","research_only":true,"show_genotypes":allow}),
        )
        .unwrap();
        let rows = markers(&app, req).await;
        if allow {
            let rows = rows.unwrap();
            let eye = rows
                .as_array()
                .unwrap()
                .iter()
                .find(|r| r["topic"] == "eyes" && r["rs"] == "rs12913832")
                .unwrap();
            assert_eq!(eye["genotype"], "A/G");
            assert!(rows.as_array().unwrap().iter().any(|r| r["status"] == "unsupported"));
        } else {
            assert_eq!(rows.unwrap_err().code, ErrorCode::Forbidden);
        }
    }
    let archive = dir.join("file.zip");
    zip(&archive, &["export.txt"]);
    let mut copy = input(&archive);
    copy["token"] = review(&app, copy.clone()).await.unwrap()["token"].clone();
    assert!(run(&app, pair(&left, &copy)).await.is_err());
    for names in [&["../escape.txt"][..], &["other.txt", "we.txt"][..], &["notes.exe"][..]] {
        zip(&archive, names);
        assert!(review(&app, input(&archive)).await.is_err());
    }
    assert!(!dir.join("escape.txt").exists());
    assert_eq!(fs::read_to_string(&a).unwrap(), TEXT);
    assert_eq!(fs::read(&b).unwrap(), before);
    fs::write(&a, TEXT.replace("AA", "GG")).unwrap();
    assert_eq!(
        run(&app, pair(&left, &right)).await.unwrap_err().code,
        ErrorCode::Conflict
    );
    fs::write(&b, &before[..before.len() - 3]).unwrap();
    right.as_object_mut().unwrap().remove("token");
    assert!(review(&app, right).await.is_err());
    app.stop().await;
}
