// SPDX-License-Identifier: AGPL-3.0-only
//! Real BCFtools regression coverage on synthetic, non-personal variants.
use genome_core::model::{Job, JobKind, JobState};
use genome_core::ErrorCode;
use genome_service::config::{AppConfig, Mode};
use genome_service::jobs::{self, CreateJobRequest};
use genome_service::{files, vcf, App};
use genome_tools::bcftools::{VariantType, VcfOptions};
use std::sync::Arc;
use std::time::Duration;

const VCF: &str = "##fileformat=VCFv4.2\n##contig=<ID=chr1,length=1000>\n##FILTER=<ID=LowQual,Description=\"Low quality\">\n##INFO=<ID=DP,Number=1,Type=Integer,Description=\"Site depth\">\n##FORMAT=<ID=GT,Number=1,Type=String,Description=\"Genotype\">\n#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\tFORMAT\tsynthetic\nchr1\t10\trs1\tA\tG\t60\tPASS\tDP=20\tGT\t0/1\nchr1\t20\trs2\tC\tT\t10\tLowQual\tDP=5\tGT\t1/1\nchr1\t30\trs3\tA\tAT\t50\tPASS\t.\tGT\t0/1\n";

async fn wait(app: &Arc<App>, job: Job) -> Job {
    for _ in 0..600 {
        let j = jobs::get(app, &job.id).await.unwrap();
        if j.state.is_terminal() {
            return j;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("VCF job did not finish");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn vcf_workbench_end_to_end() {
    if genome_tools::engine::locate("bcftools", &[]).is_none() {
        assert!(std::env::var_os("CI").is_none(), "CI must install bcftools");
        eprintln!("bcftools not installed locally");
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let data = tmp.path().join("data");
    std::fs::create_dir(&data).unwrap();
    let path = data.join("synthetic.vcf");
    std::fs::write(&path, VCF).unwrap();
    let app = App::start(AppConfig {
        mode: Mode::Server,
        data_dir: tmp.path().join("app"),
        public_dir: tmp.path().join("public"),
        engine_dirs: vec![],
        allowed_roots: vec![data.clone()],
        allow_private_downloads: false,
        platform_label: "test".into(),
        usage_optout_markers: vec![],
    })
    .await
    .unwrap();
    let f = files::register(&app, &path.to_string_lossy(), false).await.unwrap();
    let preview = vcf::query(
        &app,
        &f.id,
        vcf::QueryRequest {
            limit: 2,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(preview.rows.len(), 2);
    assert!(preview.has_more);
    let opts = VcfOptions {
        region: "chr1:10-30".into(),
        pass_only: true,
        min_qual: Some(30.0),
        variant_type: VariantType::Snps,
        ..Default::default()
    };
    let preview = vcf::query(
        &app,
        &f.id,
        vcf::QueryRequest {
            options: opts.clone(),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(preview.rows.len(), 1);
    assert_eq!(preview.rows[0].id, "rs1");
    assert_eq!(preview.rows[0].info_depth, Some(20));
    assert!(!preview.has_more);
    let found = vcf::query(
        &app,
        &f.id,
        vcf::QueryRequest {
            options: VcfOptions {
                variant_id: "rs3".into(),
                ..Default::default()
            },
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(found.rows[0].position, 30);
    assert_eq!(found.rows[0].info_depth, None);
    let err = vcf::query(
        &app,
        &f.id,
        vcf::QueryRequest {
            options: VcfOptions {
                variant_id: "@/etc/passwd".into(),
                ..Default::default()
            },
            ..Default::default()
        },
    )
    .await
    .unwrap_err();
    assert_eq!(err.code, ErrorCode::InvalidInput);
    let stats = wait(
        &app,
        jobs::create(
            &app,
            CreateJobRequest {
                kind: JobKind::VcfStats,
                file_id: Some(f.id.clone()),
                ..Default::default()
            },
        )
        .await
        .unwrap(),
    )
    .await;
    assert_eq!(stats.state, JobState::Completed, "{:?}", stats.error_message);
    assert_eq!(stats.result.as_ref().unwrap()["missing_fraction"], 0.0);
    assert_eq!(stats.result.unwrap()["counts"]["number of records"], 3);
    assert!(files::get(&app, &f.id)
        .await
        .unwrap()
        .stats_json
        .unwrap()
        .get("vcf")
        .is_some());
    let req = CreateJobRequest {
        kind: JobKind::VcfFilter,
        file_id: Some(f.id.clone()),
        output_name: Some("filtered.vcf.gz".into()),
        vcf_options: Some(opts),
        ..Default::default()
    };
    let exported = wait(&app, jobs::create(&app, req.clone()).await.unwrap()).await;
    assert_eq!(exported.state, JobState::Completed, "{:?}", exported.error_message);
    assert!(data.join("filtered.vcf.gz.csi").exists());
    let output_id = exported.result.unwrap()["file_id"].as_str().unwrap().to_string();
    let output = files::get(&app, &output_id).await.unwrap();
    assert!(output.bgzf);
    assert!(output.index_path.is_some());
    let rows = vcf::query(&app, &output_id, Default::default()).await.unwrap();
    assert_eq!(rows.rows.len(), 1);
    assert_eq!(rows.rows[0].id, "rs1");
    assert_eq!(jobs::create(&app, req).await.unwrap_err().code, ErrorCode::OutputExists);
    // Preserve sample columns: stats on the output must still see one sample.
    let stats = wait(
        &app,
        jobs::create(
            &app,
            CreateJobRequest {
                kind: JobKind::VcfStats,
                file_id: Some(output_id),
                ..Default::default()
            },
        )
        .await
        .unwrap(),
    )
    .await;
    assert_eq!(stats.result.unwrap()["counts"]["number of samples"], 1);
    // An unsorted input cannot be indexed: publish neither output nor index.
    let unsorted = data.join("unsorted.vcf");
    let mut lines: Vec<_> = VCF.lines().collect();
    let n = lines.len();
    lines.swap(n - 1, n - 2);
    std::fs::write(&unsorted, lines.join("\n") + "\n").unwrap();
    let u = files::register(&app, &unsorted.to_string_lossy(), false).await.unwrap();
    let failed = wait(
        &app,
        jobs::create(
            &app,
            CreateJobRequest {
                kind: JobKind::VcfFilter,
                file_id: Some(u.id),
                output_name: Some("unsorted.filtered.vcf.gz".into()),
                ..Default::default()
            },
        )
        .await
        .unwrap(),
    )
    .await;
    assert_eq!(failed.state, JobState::Failed);
    assert!(!data.join("unsorted.filtered.vcf.gz").exists());
    assert!(!data.join("unsorted.filtered.vcf.gz.csi").exists());
    assert!(std::fs::read_dir(&data)
        .unwrap()
        .all(|e| !e.unwrap().file_name().to_string_lossy().contains(".part")));
    assert_eq!(std::fs::read_to_string(&path).unwrap(), VCF);
    app.stop().await;
}
