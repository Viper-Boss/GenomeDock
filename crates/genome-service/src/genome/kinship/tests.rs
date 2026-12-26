// SPDX-License-Identifier: AGPL-3.0-only
use super::*;

#[test]
fn mendelian_grid_and_ibs() {
    // Rows are parental dosages 00, 01, 02, 10, ...; bit c is set if
    // child dosage c is attainable by transmission of one copy per parent.
    let possible = [0b001, 0b011, 0b010, 0b011, 0b111, 0b110, 0b010, 0b110, 0b100];
    // Cross-checked against BCFtools +mendelian2 1.22 with Child,B,C, ordered B/C/Child.
    let mut errors = Vec::new();
    let mut counts = Counts::default();
    let call = |dose| Call {
        pos: 1,
        bases: *b"AC",
        dose,
    };
    for a in 0..3 {
        for b in 0..3 {
            for c in 0..3 {
                assert_eq!(mendel_error(c, a, b), possible[(3 * a + b) as usize] & (1 << c) == 0);
                if mendel_error(c, a, b) {
                    errors.push(1 + 9 * a + 3 * b + c)
                }
                counts.record(call(c), call(a), Some(call(b)));
            }
        }
    }
    assert_eq!(errors, [2, 3, 6, 7, 9, 12, 16, 19, 21, 22, 25, 26]);
    assert_eq!(
        (counts.comparable, counts.ibs0, counts.ibs1, counts.ibs2),
        (27, 6, 12, 9)
    );
    assert_eq!(
        (counts.trio_comparable, counts.mendel_errors, counts.known_ibs0),
        (27, 12, 6)
    );
    counts.record(
        call(0),
        Call {
            bases: *b"AG",
            ..call(1)
        },
        Some(call(2)),
    );
    counts.record(call(0), call(1), Some(Call { pos: 2, ..call(2) }));
    assert_eq!((counts.comparable, counts.trio_comparable), (28, 27));
}

#[test]
fn consent_and_sample_separation() {
    let mut q = json!({"left_id":"a","right_id":"b","reference_id":"r","consent_left":true,"consent_right":true,"minor":"none","research_only":true});
    let check = |q: &Value| serde_json::from_value::<Request>(q.clone()).is_ok_and(|r| r.consent().is_ok());
    assert!(check(&q));
    for field in ["consent_left", "consent_right", "research_only"] {
        q[field] = json!(false);
        assert!(!check(&q));
        q[field] = json!(true);
    }
    q["minor"] = json!("unauthorized");
    assert!(!check(&q));
    q["minor"] = json!("unchecked");
    assert!(!check(&q));
    q["minor"] = json!("authorized");
    q["third_id"] = json!("c");
    assert!(!check(&q));
    q["consent_third"] = json!(true);
    assert!(check(&q));
    q["third_id"] = json!("a");
    assert!(!check(&q));
}

#[test]
fn quality_and_genotype_gates() {
    let mut stats = Stats::default();
    for row in [
        "1\tA\tG\t.\t1/1\t30\t20",
        "1\tA\tG\tPASS\t0/.\t30\t20",
        "1\tA\tG\tPASS\t1/1\t.\t20",
        "1\tA\tG\tPASS\t0/1\t19\t20",
        "1\tA\tG\tPASS\t0/1\t20\t9",
        "1\tA\tG,C\tPASS\t0/1\t25\t20",
        "1\tA\tG\tPASS\t1\t30\t20",
        "1\tA\tAG\tPASS\t1/1\t30\t20",
    ] {
        assert!(genotype(row, &mut stats).unwrap().is_none())
    }
    assert_eq!(
        (stats.filtered, stats.missing, stats.low_quality, stats.unsupported),
        (1, 2, 2, 3)
    );
    assert_eq!(
        genotype("1\tA\tG\tPASS\t1|0\t20\t10", &mut stats)
            .unwrap()
            .unwrap()
            .dose,
        1
    );
}

#[test]
fn verified_contigs_only() {
    let mut rows = [ContigDigest {
        name: "chr1".into(),
        length: 248956422,
        md5: "6aef897c3d6ff0c78aff06ac189178dd".into(),
    }];
    assert_eq!(dictionary(&rows).unwrap().0, "GRCh38");
    rows[0].md5 = "0".repeat(32);
    assert!(dictionary(&rows).is_err());
    rows[0].length = 50;
    assert_eq!(dictionary(&rows).unwrap().0, "sandbox");
    let mut alias = rows[0].clone();
    alias.name = "1".into();
    assert!(dictionary(&[alias, rows[0].clone()]).is_err());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn offline_synthetic_trio() {
    use crate::config::{AppConfig, Mode};
    use sha2::{Digest, Sha256};
    use std::fs;
    let Some((engine, _)) = genome_tools::engine::locate("bcftools", &[]) else {
        assert!(std::env::var_os("CI").is_none(), "CI must install BCFtools");
        return;
    };
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("public");
    let app = App::start(AppConfig {
        mode: Mode::Server,
        data_dir: tmp.path().join("db"),
        public_dir: dir.clone(),
        engine_dirs: vec![],
        allowed_roots: vec![],
        allow_private_downloads: false,
        platform_label: "test".into(),
        usage_optout_markers: vec![],
    })
    .await
    .unwrap();
    app.set_offline(true).await.unwrap();
    let path = dir.join("reference.fa");
    fs::write(&path, format!(">chr1\n{}\n", "A".repeat(100))).unwrap();
    let (reference, job) = references::import(
        &app,
        references::ImportSource {
            path,
            check_policy: true,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    tokio::time::timeout(Duration::from_secs(45), async {
        while !jobs::get(&app, &job.id).await.unwrap().state.is_terminal() {
            tokio::time::sleep(Duration::from_millis(40)).await;
        }
    })
    .await
    .unwrap();
    let md5 = references::contigs(&app, &reference.id).await.unwrap()[0].md5.clone();
    let mut ids = Vec::new();
    let mut files_hash = Vec::new();
    for (i, gts) in [
        ["0/0", "0/1", "0/1", "1/1"],
        ["1/1", "0/0", "1|0", "0/0"],
        ["1/1", "0/0", "1/1", "./."],
    ]
    .iter()
    .enumerate()
    {
        let input = dir.join(format!("sample{i}.vcf"));
        let out = dir.join(format!("sample{i}.vcf.gz"));
        let mut body=format!("##fileformat=VCFv4.2\n##contig=<ID=chr1,length=100,md5={md5}>\n##FORMAT=<ID=GT,Number=1,Type=String,Description=\"Genotype\">\n##FORMAT=<ID=GQ,Number=1,Type=Integer,Description=\"Genotype quality\">\n##FORMAT=<ID=DP,Number=1,Type=Integer,Description=\"Depth\">\n#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\tFORMAT\tsynthetic{i}\n");
        for (n, gt) in gts.iter().enumerate() {
            body.push_str(&format!(
                "chr1\t{}\t.\tA\tT\t60\tPASS\t.\tGT:GQ:DP\t{gt}:40:25\n",
                n + 1
            ));
        }
        for base in ["C", "T"] {
            body.push_str(&format!("chr1\t5\t.\tA\t{base}\t60\tPASS\t.\tGT:GQ:DP\t1/1:40:25\n"));
        }
        fs::write(&input, body).unwrap();
        assert!(Command::new(&engine)
            .args(["view", "-Oz", "-o"])
            .arg(&out)
            .arg(&input)
            .status()
            .await
            .unwrap()
            .success());
        assert!(Command::new(&engine)
            .arg("index")
            .arg(&out)
            .status()
            .await
            .unwrap()
            .success());
        let file = files::register(&app, &out.to_string_lossy(), false).await.unwrap();
        ids.push(file.id);
        files_hash.push((out.clone(), Sha256::digest(fs::read(&out).unwrap())));
    }
    let mut q = json!({"left_id":ids[0],"right_id":ids[1],"third_id":ids[2],"reference_id":reference.id,
        "consent_left":true,"consent_right":true,"consent_third":true,"minor":"none","research_only":true});
    let report = compare(&app, serde_json::from_value(q.clone()).unwrap()).await.unwrap();
    assert_eq!(report["assembly"], "sandbox");
    assert_eq!(report["comparable"], 4);
    assert_eq!(report["per_chromosome"][0]["ibs0"], 2);
    assert_eq!(report["trio_comparable"], 3);
    assert_eq!(report["mendel_errors"], 2);
    assert_eq!(report["known_ibs0"], 1);
    assert_eq!(report["third"]["missing"], 1);
    assert_eq!(report["left"]["unsupported"], 2);
    assert!(!report.to_string().contains("synthetic"));
    q["third_id"] = Value::Null;
    let pair = compare(&app, serde_json::from_value(q.clone()).unwrap()).await.unwrap();
    let copied = dir.join("second_path.vcf.gz");
    fs::copy(dir.join("sample0.vcf.gz"), &copied).unwrap();
    fs::copy(dir.join("sample0.vcf.gz.csi"), dir.join("second_path.vcf.gz.csi")).unwrap();
    let other = files::register(&app, &copied.to_string_lossy(), false).await.unwrap();
    q["right_id"] = json!(other.id);
    assert_eq!(
        compare(&app, serde_json::from_value(q).unwrap())
            .await
            .unwrap_err()
            .code,
        ErrorCode::InvalidInput
    );
    assert_eq!(pair["third"], Value::Null);
    assert_eq!(pair["trio_comparable"], 0);
    assert_eq!(pair["comparable"], report["comparable"]);
    for (file, hash) in files_hash {
        assert_eq!(Sha256::digest(fs::read(file).unwrap()), hash);
    }
    app.stop().await;
}
