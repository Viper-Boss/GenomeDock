// SPDX-License-Identifier: AGPL-3.0-only
//! Real BCFtools regression coverage on synthetic, non-personal variants.
use genome_core::model::{Job, JobKind, JobState};
use genome_core::ErrorCode;
use genome_service::config::{AppConfig, Mode};
use genome_service::jobs::{self, CreateJobRequest};
use genome_service::{files, references, App};
use std::sync::Arc;
use std::time::Duration;
use std::{fs, io::Read, path::Path};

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

async fn reference(app: &Arc<App>, path: &Path, data: &str) -> String {
    fs::write(path, data).unwrap();
    let (r, j) = references::import(
        app,
        references::ImportSource {
            path: path.to_owned(),
            check_policy: true,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let job = wait(app, j).await;
    assert_eq!(job.state, JobState::Completed, "{:?}", job.error_message);
    r.id
}
fn text(path: &Path) -> String {
    let mut s = String::new();
    flate2::read::MultiGzDecoder::new(fs::File::open(path).unwrap())
        .read_to_string(&mut s)
        .unwrap();
    s
}
async fn run(app: &Arc<App>, req: &CreateJobRequest) -> Job {
    let job = wait(app, jobs::create(app, req.clone()).await.unwrap()).await;
    eprintln!("stage {:?}, code {:?}", job.stage, job.error_code);
    job
}
const HEADER:&str="##fileformat=VCFv4.2\n##contig=<ID=old,length=20>\n##FORMAT=<ID=GT,Number=1,Type=String,Description=\"Genotype\">\n#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\tFORMAT\tDEMO\n";
const CHAIN: &str = "chain 100 old 20 + 0 10 new 24 + 2 12 1\n10\n\nchain 100 old 20 + 15 20 new 24 - 0 5 2\n5\n\n";
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn transform_local() {
    if genome_tools::engine::locate("bcftools", &[]).is_none() {
        assert!(std::env::var_os("CI").is_none(), "BCFtools required in CI");
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("public");
    let jar = std::env::var_os("GD_TEST_PICARD");
    assert!(
        jar.is_some() || std::env::var_os("CI").is_none(),
        "CI must provide verified Picard"
    );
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
    let fasta = dir.join("src.fa");
    let source = ">old\nCAAAAAGCTACGTACACGTA\n";
    let id = reference(&app, &fasta, source).await;
    let path = dir.join("demo.vcf");
    let rows="old\t4\t.\tAA\tA\t60\tPASS\t.\tGT\t0/1\nold\t7\t.\tGC\tTA\t60\tPASS\t.\tGT\t0/1\nold\t10\t.\tA\tC,G\t60\tPASS\t.\tGT\t1|2\n";
    let original = format!("{HEADER}{rows}");
    fs::write(&path, &original).unwrap();
    let f = files::register(&app, &path.to_string_lossy(), false).await.unwrap();
    let req = CreateJobRequest {
        kind: JobKind::VcfNormalize,
        file_id: Some(f.id.clone()),
        reference_id: Some(id.clone()),
        split_alt: true,
        atomize: true,
        ..Default::default()
    };
    let job = run(&app, &req).await;
    assert_eq!(job.state, JobState::Completed);
    let result = job.result.unwrap();
    let v = text(&dir.join("demo.norm.vcf.gz"));

    assert!(dir.join("demo.norm.vcf.gz.csi").is_file());
    assert_eq!(result["input_records"], 3);
    assert_eq!(result["output_records"], 5);
    assert!(v.contains("old\t1\t.\tCA\tC\t"));
    assert!(v.contains("old\t7\t.\tG\tT\t") && v.contains("old\t8\t.\tC\tA\t"));
    assert!(v.contains("1|.") && v.contains(".|1"));
    assert!(!v.contains(&dir.to_string_lossy().to_string()));
    assert_eq!(
        jobs::create(&app, req.clone()).await.unwrap_err().code,
        ErrorCode::OutputExists
    );
    let plain = CreateJobRequest {
        split_alt: false,
        atomize: false,
        output_name: Some("check.vcf.gz".into()),
        ..req.clone()
    };
    for bad in [
        original.replace("AA\tA\t60", "TT\tA\t60"),
        original.replace("length=20", "length=19"),
        original.replace("length=20", "length=20,md5=bad"),
        original.replace("C,G", "<DEL>"),
        original.replace("\tPASS\t.", "\tPASS\tGD_CV_STATUS=MATCH"),
    ] {
        fs::write(&path, bad).unwrap();
        assert_eq!(run(&app, &plain).await.state, JobState::Failed);
        assert!(!dir.join("check.vcf.gz").exists());
    }
    fs::write(&path, &original).unwrap();
    fs::write(&fasta, source.replace("CAAAA", "GAAAA")).unwrap();
    assert_eq!(
        run(&app, &plain).await.error_code.as_deref(),
        Some("REFERENCE_MISMATCH")
    );
    fs::write(&fasta, source).unwrap();
    let success = run(&app, &plain).await;
    assert_eq!(success.state, JobState::Completed);
    assert!(text(&dir.join("check.vcf.gz")).contains("1|2"));
    assert_eq!(fs::read_to_string(&path).unwrap(), original);
    if let Some(jar) = jar {
        let root = app.cfg.managed_engines_dir().join("picard");
        let dest = root.join("3.5.0/picard.jar");
        fs::create_dir_all(dest.parent().unwrap()).unwrap();
        fs::write(root.join("current"), "3.5.0").unwrap();
        fs::write(&dest, "corrupted").unwrap();
        let target = reference(&app, &dir.join("dst.fa"), ">new\nGGCAAAAAGCTTCGTACGTTACGT\n").await;
        let chain = dir.join("map.chain");
        fs::write(&chain, CHAIN).unwrap();
        let vcf = dir.join("before.vcf");
        let data=format!("{HEADER}old\t1\t.\tC\tT\t60\tPASS\t.\tGT\t0/1\nold\t10\t.\tA\tT\t60\tPASS\t.\tGT\t0/1\nold\t12\t.\tG\tC\t60\tPASS\t.\tGT\t0/1\nold\t16\t.\tA\tG\t60\tPASS\t.\tGT\t0/1\n");
        fs::write(&vcf, &data).unwrap();
        let lift = CreateJobRequest {
            kind: JobKind::VcfLiftover,
            reference_id: Some(id),
            target_reference_id: Some(target),
            file_id: Some(files::register(&app, &vcf.to_string_lossy(), false).await.unwrap().id),
            chain_path: Some(chain.to_string_lossy().into_owned()),
            ..Default::default()
        };
        let mut wrong = lift.clone();
        std::mem::swap(&mut wrong.reference_id, &mut wrong.target_reference_id);
        assert_eq!(run(&app, &wrong).await.state, JobState::Failed);
        assert_eq!(run(&app, &lift).await.error_code.as_deref(), Some("CHECKSUM_FAILED"));
        fs::copy(jar, &dest).unwrap();
        fs::write(&chain, CHAIN.replace("old 20", "old 21")).unwrap();
        assert_eq!(run(&app, &lift).await.state, JobState::Failed);
        fs::write(&chain, CHAIN.replace("\n10\n", "\n8\n")).unwrap();
        assert_eq!(run(&app, &lift).await.state, JobState::Failed);
        fs::write(&chain, CHAIN).unwrap();
        let mut outside = lift.clone();
        let outside_path = tmp.path().join("forbidden.chain");
        fs::write(&outside_path, CHAIN).unwrap();
        outside.chain_path = Some(outside_path.to_string_lossy().into_owned());
        assert_eq!(
            jobs::create(&app, outside).await.unwrap_err().code,
            ErrorCode::PathForbidden
        );
        let collision = dir.join("before.lifted.rejected.vcf");
        fs::write(&collision, "keep").unwrap();
        assert_eq!(
            jobs::create(&app, lift.clone()).await.unwrap_err().code,
            ErrorCode::OutputExists
        );
        assert_eq!(fs::read_to_string(&collision).unwrap(), "keep");
        fs::remove_file(collision).unwrap();
        let job = run(&app, &lift).await;
        assert_eq!(job.state, JobState::Completed);
        let res = job.result.unwrap();
        let after = text(&dir.join("before.lifted.vcf.gz"));
        let rejects = fs::read_to_string(dir.join("before.lifted.rejected.vcf")).unwrap();

        assert_eq!(res["output_records"], 2);
        assert_eq!(res["rejected_records"], 2);
        assert!(after.contains("new\t3\t.\tC\tT") && after.contains("new\t24\t.\tT\tC"));
        assert!(!after.contains("##contig=<ID=old"));
        assert!(after.contains("OriginalStart=16"));
        assert!(rejects.contains("old\t10\t.\tA\tT") && rejects.contains("old\t12\t.\tG\tC"));
        assert!(rejects.contains("MismatchedRefAllele") && rejects.contains("NoTarget"));
        assert_eq!(fs::read_to_string(&vcf).unwrap(), data);
        let mut gz = flate2::write::GzEncoder::new(vec![], flate2::Compression::default());
        std::io::Write::write_all(&mut gz, CHAIN.as_bytes()).unwrap();
        let compressed = dir.join("map.chain.gz");
        fs::write(&compressed, gz.finish().unwrap()).unwrap();
        fs::write(&vcf, format!("{HEADER}old\t12\t.\tG\tC\t60\tPASS\t.\tGT\t0/1\n")).unwrap();
        let only_bad = CreateJobRequest {
            chain_path: Some(compressed.to_string_lossy().into_owned()),
            output_name: Some("empty.vcf.gz".into()),
            ..lift.clone()
        };
        let rejected = run(&app, &only_bad).await;
        assert_eq!(rejected.state, JobState::Completed);
        assert_eq!(rejected.result.as_ref().unwrap()["output_records"], 0);
        assert_eq!(rejected.result.unwrap()["rejected_records"], 1);
        assert!(fs::read_to_string(dir.join("empty.rejected.vcf"))
            .unwrap()
            .contains("NoTarget"));
        fs::write(&vcf, data).unwrap();
        assert!(dir.join("before.lifted.vcf.gz.csi").exists());
    }
    assert!(!fs::read_dir(&dir)
        .unwrap()
        .flatten()
        .any(|x| x.file_name().to_string_lossy().starts_with(".vcf-part-")));
    app.stop().await;
}
