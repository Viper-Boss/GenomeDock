// SPDX-License-Identifier: AGPL-3.0-only
use genome_core::model::{Job, JobKind, JobState};
use genome_core::ErrorCode;
use genome_service::{
    clinvar,
    config::{AppConfig, Mode},
    files,
    jobs::{self, CreateJobRequest},
    App,
};
use sha2::{Digest, Sha256};
use std::{fs, io::Write, sync::Arc, time::Duration};

const DB:&str="##fileformat=VCFv4.1\n##fileDate=20260101\n##source=ClinVar\n##reference=GRCh37\n#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\n1\t42\t123\tA\tG\t.\t.\tALLELEID=1;CLNSIG=Conflicting_classifications_of_pathogenicity;CLNREVSTAT=criteria_provided;CLNSIGCONF=one,two;CLNDN=Example\n1\t43\t124\tA\tG\t.\t.\tALLELEID=2\n";
const PERSONAL:&str="##fileformat=VCFv4.2\n##reference=GRCh37\n##contig=<ID=chr1,length=249250621>\n##INFO=<ID=DP,Number=1,Type=Integer,Description=\"Depth\">\n##FORMAT=<ID=GT,Number=1,Type=String,Description=\"Genotype\">\n#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO\tFORMAT\tSYNTHETIC_ONLY\nchr1\t42\t.\tA\tT,G\t60\tPASS\tDP=11\tGT\t0/1\nchr1\t43\t.\tA\tG\t60\tPASS\t.\tGT\t./.\nchr1\t44\t.\tA\t<DEL>\t60\tPASS\t.\tGT\t0/1\n";
async fn wait(app: &Arc<App>, job: Job) -> Job {
    for _ in 0..500 {
        let current = jobs::get(app, &job.id).await.unwrap();
        if current.state.is_terminal() {
            return current;
        }
        tokio::time::sleep(Duration::from_millis(40)).await;
    }
    panic!("job timeout")
}
#[tokio::test]
async fn offline_batch() {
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
    let update = CreateJobRequest {
        kind: JobKind::ClinvarUpdate,
        clinvar_assembly: Some("GRCh38".into()),
        ..Default::default()
    };
    assert_eq!(jobs::create(&app, update).await.unwrap_err().code, ErrorCode::Forbidden);
    let public = dir.join("db.vcf");
    let sha = hex::encode(Sha256::digest(DB));
    fs::write(&public, DB).unwrap();
    let import = CreateJobRequest {
        kind: JobKind::ClinvarImport,
        clinvar_path: Some(public.to_string_lossy().into_owned()),
        clinvar_checksum: Some(sha.clone()),
        ..Default::default()
    };
    let job = jobs::create(&app, import.clone()).await.unwrap();
    assert_eq!(wait(&app, job).await.state, JobState::Completed);
    let broken = jobs::create(
        &app,
        CreateJobRequest {
            clinvar_checksum: Some("0".repeat(64)),
            ..import
        },
    )
    .await
    .unwrap();
    assert_eq!(wait(&app, broken).await.error_code.as_deref(), Some("CHECKSUM_FAILED"));
    assert_eq!(clinvar::list(&app).await.unwrap().len(), 1);
    let source = dir.join("case.vcf.gz");
    let mut gzip = flate2::write::GzEncoder::new(vec![], flate2::Compression::default());
    gzip.write_all(PERSONAL.as_bytes()).unwrap();
    let bytes = gzip.finish().unwrap();
    fs::write(&source, &bytes).unwrap();
    let f = files::register(&app, &source.to_string_lossy(), true).await.unwrap();
    let req = CreateJobRequest {
        kind: JobKind::ClinvarAnnotate,
        file_id: Some(f.id),
        clinvar_sha256: Some(sha),
        clinvar_assembly: Some("GRCh37".into()),
        output_name: Some("result.vcf".into()),
        ..Default::default()
    };
    let mut invalid = req.clone();
    invalid.clinvar_assembly = Some("GRCh38".into());
    assert_eq!(
        jobs::create(&app, invalid).await.unwrap_err().code,
        ErrorCode::ReferenceMismatch
    );
    let mut escape = req.clone();
    escape.output_name = Some("../escape.vcf".into());
    assert!(jobs::create(&app, escape).await.is_err());
    let job = jobs::create(&app, req.clone()).await.unwrap();
    let completed = wait(&app, job).await;
    assert_eq!(completed.state, JobState::Completed, "{:?}", completed.error_message);
    let stats = completed.result.unwrap();
    assert_eq!(
        stats["counts"],
        serde_json::json!({"records":3,"alleles":4,"matched":2,"unmatched":1,"conflicts":1,"unsupported":1})
    );
    assert!(!stats.to_string().contains("SYNTHETIC_ONLY"));
    let dest = dir.join("result.vcf");
    let text = fs::read_to_string(&dest).unwrap();
    assert!(text.contains("DP=11;GD_CV_STATUS=NO_MATCH,CONFLICT;GD_CV_ID=.,123"));
    assert!(text.contains("GD_CV_CONF=.,one%2Ctwo"));
    assert!(text.contains("GD_CV_STATUS=MATCH;GD_CV_ID=124;GD_CV_SIG=."));
    assert!(text.contains("GD_CV_STATUS=UNSUPPORTED"));
    assert!(text.contains("\tGT\t0/1\n"));
    assert_eq!(fs::read(&source).unwrap(), bytes);
    assert_eq!(
        jobs::create(&app, req.clone()).await.unwrap_err().code,
        ErrorCode::OutputExists
    );
    if let Some((exe, _)) = genome_tools::engine::locate("bcftools", &[]) {
        let check = std::process::Command::new(exe)
            .args(["query", "-f", "%POS [%GT] %INFO/GD_CV_STATUS\n"])
            .arg(&dest)
            .output()
            .unwrap();
        assert!(check.status.success());
        assert_eq!(
            String::from_utf8(check.stdout).unwrap().replace("\r\n", "\n"),
            "42 0/1 NO_MATCH,CONFLICT\n43 ./. MATCH\n44 0/1 UNSUPPORTED\n"
        );
    }
    for (idx, vcf) in [
        PERSONAL.replace("GRCh37", "GRCh38"),
        PERSONAL.replace("249250621", "248956422"),
        text,
        format!("{PERSONAL}bad\n"),
    ]
    .iter()
    .enumerate()
    {
        let src = dir.join(format!("wrong{idx}.vcf"));
        fs::write(&src, vcf).unwrap();
        let f = files::register(&app, &src.to_string_lossy(), true).await.unwrap();
        let job = jobs::create(
            &app,
            CreateJobRequest {
                file_id: Some(f.id),
                output_name: Some("unpublished.vcf".into()),
                ..req.clone()
            },
        )
        .await
        .unwrap();
        assert_eq!(wait(&app, job).await.state, JobState::Failed);
        assert!(!dir.join("unpublished.vcf").exists());
    }
    assert!(!fs::read_dir(&dir)
        .unwrap()
        .flatten()
        .any(|x| x.path().extension().is_some_and(|s| s == "part")));
    app.shutdown.cancel();
}
