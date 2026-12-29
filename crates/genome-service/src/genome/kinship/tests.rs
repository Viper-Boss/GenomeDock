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
    q["panel_id"] = json!("test");
    assert!(!check(&q));
    q["confirm_model"] = json!(true);
    assert!(check(&q));
    q["allow_unfiltered"] = json!(true);
    assert!(!check(&q));
    q["allow_unfiltered"] = json!(false);
    q["panel_id"] = Value::Null;
    assert!(!check(&q));
    q["confirm_model"] = json!(false);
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
        "1\tA\tG\tLowQual\t1/1\t30\t20",
        "1\tA\tG\tPASS\t1/1\t30\t20\tLowQual",
        "1\tA\tG\tPASS\t0/.\t30\t20",
        "1\tA\tG\tPASS\t1/1\t.\t20",
        "1\tA\tG\tPASS\t0/1\t19\t20",
        "1\tA\tG\tPASS\t0/1\t20\t9",
        "1\tA\tG,C\tPASS\t0/1\t25\t20",
        "1\tA\tG\tPASS\t1\t30\t20",
        "1\tA\tAG\tPASS\t1/1\t30\t20",
    ] {
        assert!(genotype(row, &mut stats, false).unwrap().is_none())
    }
    assert_eq!(
        (stats.filtered, stats.missing, stats.low_quality, stats.unsupported),
        (2, 2, 2, 3)
    );
    assert_eq!(
        genotype("1\tA\tG\tPASS\t1|0\t20\t10", &mut stats, false)
            .unwrap()
            .unwrap()
            .call
            .dose,
        1
    );
    assert_eq!(
        stats.calls(),
        json!({"reference": 0, "unfiltered": 0, "unfiltered_candidates":0})
    );
    for allowed in [false, true] {
        let mut stats = Stats::default();
        let dot = genotype("1\tA\tG\t.\t0/0\t30\t20\tPASS", &mut stats, allowed)
            .unwrap()
            .unwrap();
        assert_eq!(dot.accepted(allowed).is_some(), allowed);
        for row in [
            "2\tA\tG\t.\t0/1\t30\t9",
            "3\tA\tG\t.\t1/1\t19\t20",
            "4\tA\tG\t.\t0/1\t30\t20\tLowQual",
            "5\tA\tG\tLowQual\t1/1\t30\t20\t.",
            "6\tA\tG\t.\t./.\t30\t20",
            "7\tA\tG,C\t.\t0/1\t30\t20",
        ] {
            assert!(genotype(row, &mut stats, allowed).unwrap().is_none());
        }
        let n = u64::from(allowed);
        assert_eq!(
            stats.calls(),
            json!({"reference":n,"unfiltered":n,"unfiltered_candidates":1})
        );
        assert_eq!(
            (
                stats.eligible,
                stats.filtered,
                stats.low_quality,
                stats.unsupported,
                stats.missing
            ),
            (n, 3 - n, 2, 1, 1)
        );
    }
    // Checkpoints of chip scans keep their format.
    for key in ["reference", "unfiltered", "unfiltered_candidates"] {
        assert!(json!(stats).get(key).is_none());
    }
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
    fs::write(
        &path,
        format!(">chr1\n{}\n>chr2\n{}\n", "A".repeat(100), "C".repeat(100)),
    )
    .unwrap();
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
    let contigs = references::contigs(&app, &reference.id).await.unwrap();
    let md5 = &contigs.iter().find(|c| c.name == "chr1").unwrap().md5;
    let md5b = &contigs.iter().find(|c| c.name == "chr2").unwrap().md5;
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
        let mut body=format!("##fileformat=VCFv4.2\n##contig=<ID=chr1,length=100,md5={md5}>\n##contig=<ID=chr2,length=100,md5={md5b}>\n##FORMAT=<ID=GT,Number=1,Type=String,Description=\"Genotype\">\n##FORMAT=<ID=GQ,Number=1,Type=Integer,Description=\"Genotype quality\">\n##FORMAT=<ID=DP,Number=1,Type=Integer,Description=\"Depth\">\n#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\tFORMAT\tsynthetic{i}\n");
        for (n, gt) in gts.iter().enumerate() {
            body.push_str(&format!(
                "chr1\t{}\t.\tA\tT\t60\tPASS\t.\tGT:GQ:DP\t{gt}:40:25\n",
                n + 1
            ));
        }
        for base in ["C", "T"] {
            body.push_str(&format!("chr1\t5\t.\tA\t{base}\t60\tPASS\t.\tGT:GQ:DP\t1/1:40:25\n"));
        }
        body.push_str("chr1\t7\t.\tA\tT\t60\tPASS\t.\tGT:GQ:DP\t1/1:5:15\n");
        // 8: three dots, one shared site. 9: only the third sample has a dot.
        // 10: pair only (different ALT in third). 11: low depth. 12: mismatch.
        for (pos, filters, bases, depth) in [
            (8, [".", ".", "."], ["T", "T", "T"], 25),
            (9, ["PASS", "PASS", "."], ["T", "T", "T"], 25),
            (10, [".", "PASS", "PASS"], ["T", "T", "G"], 25),
            (11, [".", ".", "."], ["T", "T", "T"], 9),
            (12, [".", ".", "PASS"], ["T", "C", "T"], 25),
        ] {
            body.push_str(&format!(
                "chr1\t{pos}\t.\tA\t{}\t60\t{}\t.\tGT:GQ:DP\t0/1:40:{depth}\n",
                bases[i], filters[i]
            ));
        }
        let gt = ["0/1", "1/1", "0/0"][i];
        body.push_str(&format!("chr2\t1\t.\tC\tG\t60\tPASS\t.\tGT:GQ:DP\t{gt}:40:25\n"));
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
    assert_eq!(report["comparable"], 6);
    assert_eq!(report["per_chromosome"][0]["ibs0"], 2);
    assert_eq!(report["trio_comparable"], 4);
    assert_eq!(report["mendel_errors"], 2);
    assert_eq!(report["known_ibs0"], 1);
    assert_eq!(report["third"]["missing"], 1);
    assert_eq!(
        report["calls"],
        json!([
            {"reference": 1, "unfiltered": 0, "unfiltered_candidates":3},
            {"reference": 2, "unfiltered": 0, "unfiltered_candidates":2},
            {"reference": 2, "unfiltered": 0, "unfiltered_candidates":2}
        ])
    );
    assert_eq!(report["left"]["unsupported"], 2);
    assert!(!report.to_string().contains("synthetic"));
    assert!(report.get("model").is_none());
    assert_eq!(
        report["filter"],
        json!({
            "mode":"strict","pair_candidates":2,"trio_candidates":2,"pair_used":0,"trio_used":0
        })
    );
    let mut compatibility = q.clone();
    compatibility["allow_unfiltered"] = json!(true);
    let compat = compare(&app, serde_json::from_value(compatibility.clone()).unwrap())
        .await
        .unwrap();
    assert_eq!(
        compat["filter"],
        json!({
            "mode":"compatibility","pair_candidates":2,"trio_candidates":2,"pair_used":2,"trio_used":2
        })
    );
    assert_eq!(compat["comparable"], 8);
    assert_eq!(compat["trio_comparable"], 6);
    assert_eq!(compat["calls"][0]["unfiltered"], 3);
    assert_eq!(
        compat["left"]["eligible"],
        report["left"]["eligible"].as_u64().unwrap() + 3
    );
    assert_eq!(compat["left"]["filtered"], 0);
    assert_eq!(report["left"]["filtered"], 3);
    compatibility["third_id"] = Value::Null;
    let duo = compare(&app, serde_json::from_value(compatibility).unwrap())
        .await
        .unwrap();
    assert_eq!(duo["comparable"], 8);
    assert_eq!(
        duo["filter"],
        json!({
            "mode":"compatibility","pair_candidates":2,"trio_candidates":0,"pair_used":2,"trio_used":0
        })
    );
    // Fixed two-site synthetic panel, AC/AN = 1/4. The full VCF contains
    // incompatible records outside the panel. Neither numerator nor
    // denominator is allowed to use or choose those unselected positions.
    let mut panel = json!({"assembly":"sandbox","population":"SYN","source":"synthetic","release":"v1",
        "markers":[{"rsid":"rs1001","chromosome":1,"pos":3,"reference":"A","alt":"T","ac":250,"an":1000},
                   {"rsid":"rs1002","chromosome":2,"pos":1,"reference":"C","alt":"G","ac":250,"an":1000}]});
    for (pos, alt, status) in [
        (3, "T", "ok"),
        (1, "T", "incompatible"),
        (2, "T", "incompatible"),
        (3, "G", "mismatch"),
        (4, "T", "missing"),
        (5, "T", "missing"),
        (6, "T", "missing"),
        (7, "T", "missing"),
        (8, "T", "missing"),
        (9, "T", "missing"),
    ] {
        panel["markers"][0]["pos"] = json!(pos);
        panel["markers"][0]["alt"] = json!(alt);
        let registered = frequencies::handle(
            &app,
            serde_json::from_value(json!({"action":"import","licensed":true,"panel":panel})).unwrap(),
        )
        .await
        .unwrap();
        if pos == 3 && alt == "T" {
            let mut bad = frequencies::get(&app, registered["id"].as_str().unwrap())
                .await
                .unwrap();
            let (assembly, chromosomes) = dictionary(&contigs).unwrap();
            // Run real BCFtools against adjacent and separated targets on
            // the same autosome. Reusing the generated panel in memory keeps
            // this fixture independent of the public built-in catalog.
            let mut expanded = bad.clone();
            expanded.builtin = true;
            expanded.markers[1] = expanded.markers[0].clone();
            expanded.markers[1].rsid = "rs1002".into();
            let paths = files_hash.iter().map(|(p, _)| p.clone()).collect::<Vec<_>>();
            for (extra, n, status, pairs, trios) in [
                (2, 2, "individual_only", 2, 0),
                (2, 3, "incompatible", 2, 2),
                (4, 3, "missing", 2, 1),
                (5, 2, "missing", 1, 0),
                (6, 2, "missing", 1, 0),
            ] {
                expanded.markers[1].pos = extra;
                model::verify(&app, &expanded, assembly, &dir.join("reference.fa"), &chromosomes)
                    .await
                    .unwrap();
                let map = expanded.markers.iter().map(|m| (m.pos, m)).collect();
                let mut stats = [Stats::default(), Stats::default(), Stats::default()];
                let mut evidence = model::Evidence::default();
                let counts = scan(
                    &engine,
                    &paths[..n],
                    chromosomes[0],
                    &mut stats,
                    Some(&map),
                    &mut evidence,
                    false,
                )
                .await
                .unwrap();
                assert_eq!((counts.comparable, counts.trio_comparable), (pairs, trios));
                let result = evidence.report(&expanded, n == 3);
                assert_eq!(result["status"], status);
                assert!(result["log10_cpi"].is_null());
                if status == "individual_only" {
                    assert_eq!(result["rows"][0]["pos"], 2);
                    assert_eq!(result["rows"][1]["pos"], 3);
                    assert_eq!(result["rows"][0]["pi"], 2.0 / 3.0);
                } else {
                    assert_eq!(result["rows"], json!([]));
                }
            }
            bad.markers[0].reference = "C".into();
            assert!(
                model::verify(&app, &bad, assembly, &dir.join("reference.fa"), &chromosomes)
                    .await
                    .is_err()
            );
        }
        let mut model = q.clone();
        model["panel_id"] = registered["id"].clone();
        model["confirm_model"] = json!(true);
        if pos == 8 {
            let mut rejected = model.clone();
            rejected["allow_unfiltered"] = json!(true);
            assert_eq!(
                compare(&app, serde_json::from_value(rejected).unwrap())
                    .await
                    .unwrap_err()
                    .code,
                ErrorCode::Forbidden
            );
        }
        let report = compare(&app, serde_json::from_value(model.clone()).unwrap())
            .await
            .unwrap();
        let result = &report["model"];
        if matches!(pos, 8 | 9) {
            assert_eq!(report["trio_comparable"], 1);
            assert_eq!(report["filter"]["trio_candidates"], 1);
            assert_eq!(report["filter"]["trio_used"], 0);
            assert_eq!(report["filter"]["pair_used"], 0);
        }
        assert_eq!(result["multiple_per_chromosome"], false);
        assert_eq!(result["status"], status);
        if status == "ok" {
            assert_eq!(report["trio_comparable"], 2);
            assert_eq!(result["rows"][0]["pi"], 2.0 / 3.0);
            assert_eq!(result["rows"][1]["pi"], 4.0);
            assert!((result["log10_cpi"].as_f64().unwrap() - (8.0f64 / 3.0).log10()).abs() < 1e-12);
            model["third_id"] = Value::Null;
            let duo = compare(&app, serde_json::from_value(model).unwrap()).await.unwrap();
            assert_eq!(duo["model"]["rows"][0]["pi"], 4.0 / 3.0);
            assert_eq!(duo["model"]["rows"][1]["pi"], 2.0);
        } else {
            assert_eq!(result["rows"], json!([]));
            assert!(result["log10_cpi"].is_null());
        }
    }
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
