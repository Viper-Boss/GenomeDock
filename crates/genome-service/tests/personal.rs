// SPDX-License-Identifier: AGPL-3.0-only
//! Real samtools and bcftools, synthetic single-sample profiles only.
use genome_core::{model::JobState, ErrorCode};
use genome_service::{
    config::{AppConfig, Mode},
    files,
    genome::personal::{handle, Request},
    jobs, references, vcf, App,
};
use md5::{Digest, Md5};
use serde_json::json;
use std::{fs, process::Command, time::Duration};

#[tokio::test]
async fn offline_locus_evidence() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("public");
    let app = App::start(AppConfig {
        mode: Mode::Server,
        data_dir: tmp.path().join("private"),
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
    let bcf = vcf::engine(&app).await.expect("bcftools required");
    let bases = "ACGTACGT";
    let fasta = dir.join("tiny.fa");
    let source = format!(">chr1\n{bases}\n");
    fs::write(&fasta, &source).unwrap();
    let (reference, job) = references::import(
        &app,
        references::ImportSource {
            path: fasta.clone(),
            check_policy: true,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    tokio::time::timeout(Duration::from_secs(30), async {
        loop {
            let current = jobs::get(&app, &job.id).await.unwrap();
            if current.state.is_terminal() {
                assert_eq!(current.state, JobState::Completed, "{:?}", current.error_message);
                break;
            }
            tokio::time::sleep(Duration::from_millis(40)).await;
        }
    })
    .await
    .expect("reference indexing timed out");
    let digest = hex::encode(Md5::digest(bases));

    // Distinguish absent FORMAT definitions from per-record missing values.
    for (name, fields, sample) in [
        (
            "full",
            "##FORMAT=<ID=DP,Number=1,Type=Integer,Description=\"Depth\">\n\
                  ##FORMAT=<ID=GQ,Number=1,Type=Integer,Description=\"Quality\">\n\
                  ##FORMAT=<ID=AD,Number=R,Type=Integer,Description=\"Counts\">\n",
            "GT:DP:GQ:AD\t1|2:40:78:2,32,6",
        ),
        ("minimal", "", "GT\t1|2"),
    ] {
        let input = dir.join(format!("private-{name}.vcf"));
        let gz = input.with_extension("vcf.gz");
        let text = format!(
            "##fileformat=VCFv4.2\n\
            ##contig=<ID=chr1,length=8,md5={digest}>\n\
            ##INFO=<ID=DP,Number=1,Type=Integer,Description=\"Site depth\">\n\
            ##FORMAT=<ID=GT,Number=1,Type=String,Description=\"Genotype\">\n\
            {fields}#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\tFORMAT\tPRIVATE_SAMPLE\n\
            chr1\t1\tPRIVATE_ID\tA\tG,T\t60\tPASS\tDP=999\t{sample}\n\
            chr1\t2\t.\tC\tA\t.\t.\tDP=999\tGT\t0/1\n\
            chr1\t3\t.\tG\t.\t.\tPASS\t.\tGT\t0/0\n\
            chr1\t4\t.\tT\t.\t.\tPASS\t.\tGT\t./.\n"
        );
        fs::write(&input, &text).unwrap();
        assert!(Command::new(&bcf)
            .args(["view", "-Oz", "-o"])
            .arg(&gz)
            .arg(&input)
            .status()
            .unwrap()
            .success());
        assert!(Command::new(&bcf)
            .args(["index", "-t"])
            .arg(&gz)
            .status()
            .unwrap()
            .success());
        let before = fs::read(&gz).unwrap();
        let file = files::register(&app, &gz.to_string_lossy(), false).await.unwrap();
        let profile = handle(
            &app,
            Request::Create {
                alias: format!("private-{name}"),
                vcf: file.id,
                reference_id: reference.id.clone(),
                consent: true,
            },
        )
        .await
        .unwrap();
        let id = profile["id"].as_str().unwrap();
        let query = |p: u64| {
            serde_json::from_value(json!({
                "action":"browse","id":id,"query":{
                    "chr":"chr1","lo":p,"hi":p,"page":0,"kind":"","zygosity":"","pass":false,
                    "min_qual":null,"clinvar":null,"evidence":""
                }
            }))
            .unwrap()
        };
        let answer = handle(&app, query(1)).await.unwrap();
        for token in ["PRIVATE_SAMPLE", "PRIVATE_ID", "private-", id] {
            assert!(!answer.to_string().contains(token));
        }
        assert_eq!(answer["records"], 1);
        assert_eq!(answer["total"], 2);
        for (i, alt, ad) in [(0, "G", 32), (1, "T", 6)] {
            let row = &answer["rows"][i];
            assert_eq!(row["gt"], "1|2");
            assert_eq!(row["index"], i + 1);
            assert_eq!(row["alt"], alt);
            for (key, n) in [("dp", 40), ("gq", 78), ("ref_depth", 2), ("alt_depth", ad)] {
                assert_eq!(row.get(key), Some(&json!((name == "full").then_some(n))));
            }
        }
        let partial = handle(&app, query(2)).await.unwrap();
        for key in ["dp", "gq", "ref_depth", "alt_depth"] {
            assert_eq!(partial["rows"][0].get(key), Some(&serde_json::Value::Null));
        }
        assert_eq!(handle(&app, query(3)).await.unwrap()["reference_only"], 1);
        assert_eq!(handle(&app, query(4)).await.unwrap()["missing"], 1);
        assert_eq!(handle(&app, query(5)).await.unwrap()["records"], 0);
        handle(
            &app,
            Request::Consent {
                id: id.into(),
                allow: false,
            },
        )
        .await
        .unwrap();
        assert_eq!(handle(&app, query(1)).await.unwrap_err().code, ErrorCode::Forbidden);
        assert_eq!(fs::read(&gz).unwrap(), before);
        assert_eq!(fs::read_to_string(&input).unwrap(), text);
    }
    assert_eq!(fs::read_to_string(&fasta).unwrap(), source);
    app.stop().await;
}
